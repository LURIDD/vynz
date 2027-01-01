package space.vynz.app

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.IntentCompat
import androidx.core.content.pm.PackageInfoCompat
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** Yeni sürümün uygulama içindeki durumu. */
sealed interface UpdateStage {
    /** İndirilmedi: mobil veri, eksik özet ya da ilk deneme başarısız. */
    data object Available : UpdateStage
    data class Downloading(val percent: Int) : UpdateStage
    /** Doğrulandı, kullanıcının "Kur" demesini bekliyor. */
    data object Ready : UpdateStage
    data object Installing : UpdateStage
    /** Kurulamadı: dokununca sürüm sayfası açılır. */
    data object Failed : UpdateStage
}

/**
 * Güncellemeyi arka planda indirir, doğrular ve kullanıcı isteyince kurar.
 *
 * İndirme çalmayı etkilemez. Kurulumda Android uygulamayı kapatır (bundan kaçış yok), bu yüzden
 * kurulum hiçbir zaman kendiliğinden başlamaz. Wi-Fi'de indirme kendiliğinden, mobil veride
 * dokununca başlar.
 */
object UpdateInstaller {
    private const val TAG = "VynzUpdate"
    private const val MAX_BYTES = 200L * 1024 * 1024
    const val ACTION_STATUS = "space.vynz.app.UPDATE_STATUS"
    const val PREFS = "update_install"
    const val KEY_INSTALLING = "installing_version"

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    private val _stage = MutableStateFlow<UpdateStage>(UpdateStage.Available)
    val stage: StateFlow<UpdateStage> = _stage.asStateFlow()

    private fun dir(context: Context) = File(context.cacheDir, "update")

    private fun apkFile(context: Context, info: UpdateInfo) =
        File(dir(context), "vynz-${info.version}.apk")

    /** Güncel sürümdeyiz: önceki kurulumdan kalan paketi sil. */
    fun cleanUp(context: Context) {
        scope.launch { dir(context).deleteRecursively() }
    }

    /** İndirilmişse hazır say, değilse ölçülmeyen ağda (Wi-Fi) indir. */
    fun prepare(context: Context, info: UpdateInfo) {
        if (info.apk == null) return
        start(context.applicationContext, info, onlyUnmetered = true)
    }

    /** Bildirime dokunuldu: duruma göre indir, kur ya da sürüm sayfasını aç. */
    fun act(context: Context, info: UpdateInfo) {
        when (_stage.value) {
            UpdateStage.Available ->
                if (info.apk == null) UpdateChecker.openReleasePage(context, info.url)
                else start(context.applicationContext, info, onlyUnmetered = false)
            UpdateStage.Ready -> install(context.applicationContext, info)
            UpdateStage.Failed -> UpdateChecker.openReleasePage(context, info.url)
            is UpdateStage.Downloading, UpdateStage.Installing -> Unit
        }
    }

    private fun start(app: Context, info: UpdateInfo, onlyUnmetered: Boolean) {
        val apk = info.apk ?: return
        if (!_stage.compareAndSet(UpdateStage.Available, UpdateStage.Downloading(0))) return
        scope.launch {
            val file = apkFile(app, info)
            _stage.value = try {
                when {
                    file.exists() && sha256(file) == apk.sha256 -> UpdateStage.Ready
                    onlyUnmetered && !unmetered(app) -> UpdateStage.Available
                    else -> {
                        download(app, apk, file)
                        UpdateStage.Ready
                    }
                }
            } catch (e: Exception) {
                Log.w(TAG, "güncelleme indirilemedi: ${e.message}")
                // Kendiliğinden denemede sessizce bekle; kullanıcı istediyse sürüm sayfasına yönlendir.
                if (onlyUnmetered) UpdateStage.Available else UpdateStage.Failed
            }
        }
    }

    private fun unmetered(context: Context): Boolean {
        val cm = context.getSystemService(ConnectivityManager::class.java) ?: return false
        val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return false
        return caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
    }

    private fun download(app: Context, apk: ApkAsset, target: File) {
        dir(app).deleteRecursively()
        dir(app).mkdirs()
        val part = File(target.path + ".part")
        val conn = (URL(apk.url).openConnection() as HttpURLConnection).apply {
            connectTimeout = 15_000
            readTimeout = 30_000
            setRequestProperty("User-Agent", "Vynz/${BuildConfig.VERSION_NAME} Android")
        }
        try {
            if (conn.responseCode !in 200..299) throw IOException("HTTP ${conn.responseCode}")
            val total = conn.contentLengthLong
            val md = MessageDigest.getInstance("SHA-256")
            var got = 0L
            conn.inputStream.use { input ->
                part.outputStream().use { out ->
                    val buf = ByteArray(64 * 1024)
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        out.write(buf, 0, n)
                        md.update(buf, 0, n)
                        got += n
                        if (got > MAX_BYTES) throw IOException("paket çok büyük")
                        if (total > 0) _stage.value = UpdateStage.Downloading((got * 100 / total).toInt().coerceIn(0, 100))
                    }
                }
            }
            if (md.digest().hex() != apk.sha256) throw IOException("SHA-256 tutmuyor")
            requireNewerSelf(app, part)
            if (!part.renameTo(target)) throw IOException("dosya taşınamadı")
        } finally {
            conn.disconnect()
            part.delete()
        }
    }

    /** Paket gerçekten Vynz'in daha yeni bir sürümü mü (imzayı kurulumda Android denetler). */
    private fun requireNewerSelf(app: Context, file: File) {
        val pm = app.packageManager
        val got = pm.getPackageArchiveInfo(file.path, 0) ?: throw IOException("paket okunamadı")
        val mine = pm.getPackageInfo(app.packageName, 0)
        if (got.packageName != app.packageName ||
            PackageInfoCompat.getLongVersionCode(got) <= PackageInfoCompat.getLongVersionCode(mine)
        ) throw IOException("beklenmeyen paket: ${got.packageName} ${got.versionName}")
    }

    private fun install(app: Context, info: UpdateInfo) {
        if (!_stage.compareAndSet(UpdateStage.Ready, UpdateStage.Installing)) return
        scope.launch {
            val file = apkFile(app, info)
            val installer = app.packageManager.packageInstaller
            var id = -1
            try {
                // Sistem önbelleği temizlemiş olabilir: yeniden indirilsin.
                if (!file.exists()) {
                    _stage.value = UpdateStage.Available
                    start(app, info, onlyUnmetered = false)
                    return@launch
                }
                val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
                    setAppPackageName(app.packageName)
                    setSize(file.length())
                    // Android 12+: kendini güncelleyen uygulama için sistem izin verirse ek onay sorulmaz.
                    if (Build.VERSION.SDK_INT >= 31) {
                        setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
                    }
                }
                id = installer.createSession(params)
                installer.openSession(id).use { s ->
                    s.openWrite("vynz", 0, file.length()).use { out ->
                        file.inputStream().use { it.copyTo(out) }
                        s.fsync(out)
                    }
                    app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                        .edit().putString(KEY_INSTALLING, info.version).commit()
                    val status = Intent(app, UpdateReceiver::class.java).setAction(ACTION_STATUS)
                    // Sistem sonucu ekleyebilsin diye değiştirilebilir; hedef açıkça bizim alıcımız.
                    val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                        (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
                    s.commit(PendingIntent.getBroadcast(app, id, status, flags).intentSender)
                }
            } catch (e: Exception) {
                Log.w(TAG, "güncelleme kurulamadı", e)
                if (id >= 0) runCatching { installer.abandonSession(id) }
                finish(app, UpdateStage.Failed)
            }
        }
    }

    /** Kurulum başarıyla bitmedi (vazgeçildi ya da hata). */
    fun finish(context: Context, stage: UpdateStage) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().remove(KEY_INSTALLING).apply()
        _stage.value = stage
    }

    private fun sha256(file: File): String {
        val md = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buf = ByteArray(64 * 1024)
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                md.update(buf, 0, n)
            }
        }
        return md.digest().hex()
    }

    private fun ByteArray.hex(): String =
        joinToString("") { ((it.toInt() and 0xff) + 0x100).toString(16).substring(1) }
}

/** Kurulum oturumunun sonucu ve güncelleme sonrası "açmak için dokun" bildirimi. */
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            UpdateInstaller.ACTION_STATUS -> onStatus(context, intent)
            Intent.ACTION_MY_PACKAGE_REPLACED -> onReplaced(context)
        }
    }

    private fun onStatus(context: Context, intent: Intent) {
        when (val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_SUCCESS -> Unit
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val confirm = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java)
                val opened = confirm != null &&
                    runCatching { context.startActivity(confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.isSuccess
                if (!opened) UpdateInstaller.finish(context, UpdateStage.Failed)
            }
            PackageInstaller.STATUS_FAILURE_ABORTED -> UpdateInstaller.finish(context, UpdateStage.Ready)
            else -> {
                Log.w("VynzUpdate", "kurulum sonucu $status: ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
                UpdateInstaller.finish(context, UpdateStage.Failed)
            }
        }
    }

    /** Kurulum uygulamayı kapattı; geri dönmek için bildirim (yalnız uygulama içinden kurulduysa). */
    private fun onReplaced(context: Context) {
        val prefs = context.getSharedPreferences(UpdateInstaller.PREFS, Context.MODE_PRIVATE)
        if (prefs.getString(UpdateInstaller.KEY_INSTALLING, null) == null) return
        prefs.edit().remove(UpdateInstaller.KEY_INSTALLING).apply()
        AppLocale.init(context)
        val ctx = AppLocale.localizedContext(context)
        val nm = context.getSystemService(NotificationManager::class.java) ?: return
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL, ctx.getString(R.string.update_notif_channel), NotificationManager.IMPORTANCE_DEFAULT)
                .apply { setShowBadge(false) },
        )
        val open = PendingIntent.getActivity(
            context,
            0,
            Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val n = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_downloaded)
            .setContentTitle(ctx.getString(R.string.update_done_title, BuildConfig.VERSION_NAME))
            .setContentText(ctx.getString(R.string.update_done_text))
            .setSilent(true)
            .setAutoCancel(true)
            .setContentIntent(open)
            .build()
        // Bildirim izni yoksa sessizce atlanır.
        runCatching { nm.notify(NOTIF_ID, n) }
    }

    private companion object {
        const val CHANNEL = "vynz_updates"
        const val NOTIF_ID = 4203
    }
}

/** Sürüm satırının metni: ana sayfadaki şerit ve Ayarlar aynı durumu gösterir. */
fun updateTitle(context: Context, info: UpdateInfo, stage: UpdateStage): String = when (stage) {
    UpdateStage.Available -> context.getString(R.string.update_banner_title, info.version)
    is UpdateStage.Downloading -> context.getString(R.string.update_downloading, info.version, stage.percent)
    UpdateStage.Ready -> context.getString(R.string.update_ready, info.version)
    UpdateStage.Installing -> context.getString(R.string.update_installing, info.version)
    UpdateStage.Failed -> context.getString(R.string.update_failed)
}

fun updateNote(context: Context, info: UpdateInfo, stage: UpdateStage): String? = when (stage) {
    UpdateStage.Ready -> context.getString(R.string.update_ready_note)
    UpdateStage.Failed -> context.getString(R.string.update_settings_subtitle)
    UpdateStage.Available -> context.getString(if (info.apk == null) R.string.update_settings_subtitle else R.string.update_download_note)
    is UpdateStage.Downloading, UpdateStage.Installing -> null
}

/** Şeridin sağındaki eylem; süren işte yok. */
fun updateAction(context: Context, info: UpdateInfo, stage: UpdateStage): String? = when (stage) {
    UpdateStage.Available -> context.getString(if (info.apk == null) R.string.update_banner_action else R.string.update_action_download)
    UpdateStage.Ready -> context.getString(R.string.update_action_install)
    UpdateStage.Failed -> context.getString(R.string.update_banner_action)
    is UpdateStage.Downloading, UpdateStage.Installing -> null
}
