package space.vynz.app

import android.content.Context
import androidx.core.content.edit
import android.content.SharedPreferences
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import androidx.browser.customtabs.CustomTabsIntent
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import java.util.Locale
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONArray
import org.json.JSONObject
import space.vynz.ffi.CloudReconcileInput
import space.vynz.ffi.CloudSyncInput
import space.vynz.ffi.cloudDelete
import space.vynz.ffi.cloudLoginUrl
import space.vynz.ffi.cloudLogout
import space.vynz.ffi.cloudReconcile
import space.vynz.ffi.cloudSetApiBase
import space.vynz.ffi.cloudSync

/**
 * Sırlar: Android Keystore'daki AES-GCM anahtarıyla şifrelenip SharedPreferences'ta durur.
 * Anahtar cihazdan çıkarılamaz; uygulama silinince sır da gider.
 */
object Secrets {
    private const val ALIAS = "vynz-secrets"
    private const val PREFS = "secrets"
    private var context: Context? = null

    fun init(c: Context) {
        context = c.applicationContext
    }

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return gen.generateKey()
    }

    private fun prefs() = context!!.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun put(name: String, value: String?) {
        if (value == null) {
            prefs().edit().remove(name).apply()
            return
        }
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.ENCRYPT_MODE, key())
        val blob = c.iv + c.doFinal(value.toByteArray())
        prefs().edit().putString(name, Base64.encodeToString(blob, Base64.NO_WRAP)).apply()
    }

    fun get(name: String): String? {
        val raw = prefs().getString(name, null) ?: return null
        return try {
            val blob = Base64.decode(raw, Base64.NO_WRAP)
            val c = Cipher.getInstance("AES/GCM/NoPadding")
            c.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, blob, 0, 12))
            String(c.doFinal(blob, 12, blob.size - 12))
        } catch (e: Exception) {
            // Anahtar kaybolduysa (ör. yedekten geri yükleme) sır okunamaz: yeniden giriş gerekir.
            Log.w("VynzSecrets", "sır okunamadı: $name", e)
            null
        }
    }
}

data class CloudAccount(val provider: String, val name: String) {
    val label: String
        get() {
            val p = if (provider == "discord") "Discord" else "Google"
            return if (name.isEmpty()) p else "$name · $p"
        }
}

/**
 * Vynz Hesap: masaüstüyle aynı bulut yedeği (vynz.space). Giriş tarayıcıda yapılır, sunucu
 * `vynz://auth?token=…` ile döner. Beğeniler ve kayıtlı listeler iki yönlü eşitlenir
 * (ayarlar, kapaklar ve geçmiş buluttaki gibi kalır).
 */
object Cloud {
    private const val TOKEN = "cloud-token"
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lock = Mutex()
    private var file: File? = null
    private var base: List<String> = emptyList()
    private var dislikesBaseTracks: List<String> = emptyList()
    private var dislikesBaseArtists: List<String> = emptyList()
    /** Listelerin ortak tabanı (JSON nesne: ad → şarkı anahtarları). */
    private var libBase: String = "{}"
    /** Söz kaymalarının ortak tabanı (`TrackInfo::key` → saniye). */
    private var lyricOffsetsBase: Map<String, Float> = emptyMap()
    private var retryJob: Job? = null
    /** Eşitlemenin kendi yazdığı beğeni listesi: bunu değişiklik sayıp yeniden eşitleme. */
    @Volatile private var applied: List<space.vynz.ffi.Track>? = null

    private val _account = MutableStateFlow<CloudAccount?>(null)
    private val _busy = MutableStateFlow(false)
    private val _status = MutableStateFlow<String?>(null)
    private val _lastSync = MutableStateFlow(0L)
    val account: StateFlow<CloudAccount?> = _account.asStateFlow()
    val busy: StateFlow<Boolean> = _busy.asStateFlow()
    /** Son eşitlemenin sorunu (yoksa null). */
    val status: StateFlow<String?> = _status.asStateFlow()
    val lastSync: StateFlow<Long> = _lastSync.asStateFlow()

    @Synchronized
    fun init(context: Context) {
        if (file != null) return
        Secrets.init(context)
        // Test amaçlı bulut adresi (yalnız debug derlemesinde etkin; yayında kapalı).
        if (BuildConfig.DEBUG) {
            val overrideFile = File(context.applicationContext.filesDir, "debug-api-base.txt")
            if (overrideFile.exists()) {
                runCatching { overrideFile.readText().trim() }
                    .getOrNull()
                    ?.takeIf { it.isNotEmpty() }
                    ?.let { cloudSetApiBase(it) }
            }
        }
        val f = File(context.applicationContext.filesDir, "cloud.json")
        file = f
        if (f.exists()) {
            try {
                val o = JSONObject(f.readText())
                o.optJSONObject("account")?.let { _account.value = CloudAccount(it.optString("provider"), it.optString("name")) }
                base = o.optJSONArray("base").strings()
                dislikesBaseTracks = o.optJSONArray("dislikes_base_tracks").strings()
                dislikesBaseArtists = o.optJSONArray("dislikes_base_artists").strings()
                _lastSync.value = o.optLong("last_sync")
                libBase = o.optString("library_base", "{}")
                lyricOffsetsBase = o.optJSONObject("lyric_offsets_base").floatMap()
            } catch (e: Exception) {
                Log.w("VynzCloud", "bulut kaydı okunamadı", e)
            }
        }
        if (_account.value != null && Secrets.get(TOKEN) == null) _account.value = null
        // Beğeni değişince kısa bir beklemeden sonra eşitle (art arda dokunuşlar tek yükleme olur).
        scope.launch {
            Library.likes.drop(1).collect {
                if (it !== applied && _account.value != null) schedule(8_000)
            }
        }
        scope.launch {
            Dislikes.edits.drop(1).collect { if (_account.value != null) schedule(8_000) }
        }
        scope.launch {
            Playlists.edits.drop(1).collect { if (_account.value != null) schedule(8_000) }
        }
        scope.launch {
            LyricOffsets.edits.drop(1).collect { if (_account.value != null) schedule(8_000) }
        }
        // Yeni dinleme: geçmiş ve aylık özet bir dakika içinde buluta gider (art arda dinlemeler
        // tek yükleme olur; sunucunun yükleme sınırı da gözetilir).
        scope.launch {
            History.plays.drop(1).collect { if (_account.value != null && retryJob?.isActive != true) schedule(60_000) }
        }
        if (_account.value != null) sync()
    }

    /** Giriş sayfasını uygulama içi tarayıcı sekmesinde açar. */
    fun login(context: Context, provider: String) {
        loginPrefs = context.applicationContext.getSharedPreferences("login", Context.MODE_PRIVATE)
        val nonce = ByteArray(16).also { SecureRandom().nextBytes(it) }.joinToString("") { "%02x".format(Locale.ROOT, it) }
        loginPrefs?.edit(commit = true) {
            putLong("started", System.currentTimeMillis())
            putString("nonce", nonce)
        }
        CustomTabsIntent.Builder().setShowTitle(true).build().launchUrl(context, Uri.parse(cloudLoginUrl(provider, nonce)))
    }

    private var loginPrefs: SharedPreferences? = null

    /**
     * `vynz://auth?token=…&provider=…&name=…&state=…` dönüşü; gösterilecek metni döndürür, giriş bağlantısı
     * değilse null. Yalnız bu cihazda başlatılan girişin tek kullanımlık kodunu taşıyan dönüş kabul
     * edilir: yoksa başkasının gönderdiği bağlantı kullanıcıyı o kişinin hesabına bağlayıp verisini
     * oraya eşitlerdi. Uymayan bağlantı bekleyen gerçek girişi bozmaz.
     */
    fun handle(context: Context, uri: Uri?): Int? {
        if (uri == null || uri.scheme != "vynz" || uri.host != "auth") return null
        val prefs = loginPrefs ?: context.applicationContext.getSharedPreferences("login", Context.MODE_PRIVATE)
        val started = prefs.getLong("started", 0L)
        val nonce = prefs.getString("nonce", null)
        if (!loginExpected(started, nonce, uri.getQueryParameter("state"), System.currentTimeMillis())) {
            return R.string.cloud_login_unexpected
        }
        prefs.edit(commit = true) { clear() }
        val token = uri.getQueryParameter("token")?.takeIf { it.isNotBlank() } ?: return R.string.cloud_login_unexpected
        Secrets.put(TOKEN, token)
        _account.value = CloudAccount(uri.getQueryParameter("provider").orEmpty(), uri.getQueryParameter("name").orEmpty())
        // Yeni hesap: ortak taban yok, ilk eşitleme iki tarafın birleşimi olur.
        base = emptyList()
        dislikesBaseTracks = emptyList()
        dislikesBaseArtists = emptyList()
        libBase = "{}"
        lyricOffsetsBase = emptyMap()
        save()
        sync()
        return R.string.cloud_connected_toast
    }

    private fun schedule(ms: Long) {
        retryJob?.cancel()
        retryJob = scope.launch {
            delay(ms)
            run()
        }
    }

    fun sync() {
        retryJob?.cancel()
        scope.launch { run() }
    }

    private suspend fun run() = lock.withLock {
        val token = Secrets.get(TOKEN) ?: return@withLock
        _busy.value = true
        try {
            // YTM bağlıysa beğenileri önce Beğendiklerim'e katılır, sonra buluta gider.
            YtmAccount.mergeLikes()
            // Ağ isteği başlamadan anlık kopya al: istek sürerken yapılan yerel değişiklikler
            // yanıt gelince ikinci 3 yönlü birleştirmeyle korunur (masaüstü apply_synced kuralı).
            val snapLikes = Library.likes.value
            val snapDislikesTracks = Dislikes.tracks.value
            val snapDislikesArtists = Dislikes.artists.value
            val snapLibrary = Playlists.json()
            val snapLyricOffsets = LyricOffsets.offsets.value
            val snapHistory = History.lines()
            val r = cloudSync(
                CloudSyncInput(
                    token = token,
                    likesBase = base,
                    likes = snapLikes,
                    dislikesBaseTracks = dislikesBaseTracks,
                    dislikesBaseArtists = dislikesBaseArtists,
                    dislikesTracks = snapDislikesTracks,
                    dislikesArtists = snapDislikesArtists,
                    library = snapLibrary,
                    libraryBase = libBase,
                    lyricOffsetsBase = lyricOffsetsBase,
                    lyricOffsets = snapLyricOffsets,
                    history = snapHistory,
                    device = History.deviceId,
                    utcOffset = History.utcOffset(),
                    historyMax = History.MAX_LINES.toUInt(),
                )
            )
            val m = cloudReconcile(
                CloudReconcileInput(
                    snapLikes = snapLikes,
                    snapDislikesTracks = snapDislikesTracks,
                    snapDislikesArtists = snapDislikesArtists,
                    snapLibrary = snapLibrary,
                    snapLyricOffsets = snapLyricOffsets,
                    curLikes = Library.likes.value,
                    curDislikesTracks = Dislikes.tracks.value,
                    curDislikesArtists = Dislikes.artists.value,
                    curLibrary = Playlists.json(),
                    curLyricOffsets = LyricOffsets.offsets.value,
                    curHistory = History.lines(),
                    syncedLikes = r.likes,
                    syncedDislikesTracks = r.dislikesTracks,
                    syncedDislikesArtists = r.dislikesArtists,
                    syncedLibrary = r.library,
                    syncedLyricOffsets = r.lyricOffsets,
                    syncedHistory = r.history,
                    historyMax = History.MAX_LINES.toUInt(),
                )
            )
            History.replaceFromSync(m.history, r.stats)
            applied = m.likes
            Library.replaceLikes(m.likes)
            Dislikes.replaceFromCloud(m.dislikesTracks, m.dislikesArtists)
            Playlists.replaceFromCloud(m.library, r.covers)
            LyricOffsets.replaceFromCloud(m.lyricOffsets)
            base = r.likesBase
            dislikesBaseTracks = r.dislikesBaseTracks
            dislikesBaseArtists = r.dislikesBaseArtists
            libBase = r.libraryBase
            lyricOffsetsBase = r.lyricOffsetsBase
            _status.value = null
            val wait = r.retryAfter
            if (wait != null) {
                // Sunucu yüklemeyi bir süre sınırlıyor: süre dolunca yeniden dene.
                schedule(wait.toLong() * 1000 + 2_000)
            } else {
                _lastSync.value = System.currentTimeMillis()
                if (m.localChanged) {
                    // Eşitleme sürerken yapılan yerel değişiklikleri buluta gönder.
                    schedule(8_000)
                }
            }
            save()
        } catch (e: Exception) {
            val msg = e.message ?: e.toString()
            _status.value = msg
            Log.w("VynzCloud", "eşitleme olmadı: $msg")
            if ("oturum" in msg) signOutLocal()
        } finally {
            _busy.value = false
        }
    }

    fun logout() {
        val token = Secrets.get(TOKEN)
        signOutLocal()
        if (token != null) scope.launch { cloudLogout(token) }
    }

    /** Bulut hesabını ve yedeğini siler; telefondaki veriler kalır. */
    fun deleteAccount(onDone: (String?) -> Unit) {
        val token = Secrets.get(TOKEN) ?: return onDone(null)
        scope.launch {
            val err = try {
                cloudDelete(token)
                signOutLocal()
                null
            } catch (e: Exception) {
                e.message ?: e.toString()
            }
            kotlinx.coroutines.withContext(Dispatchers.Main) { onDone(err) }
        }
    }

    private fun signOutLocal() {
        retryJob?.cancel()
        Secrets.put(TOKEN, null)
        _account.value = null
        _status.value = null
        base = emptyList()
        dislikesBaseTracks = emptyList()
        dislikesBaseArtists = emptyList()
        libBase = "{}"
        lyricOffsetsBase = emptyMap()
        save()
    }

    private fun save() {
        val f = file ?: return
        val a = _account.value
        val offBaseObj = JSONObject()
        lyricOffsetsBase.forEach { (k, v) -> offBaseObj.put(k, v.toDouble()) }
        val o = JSONObject()
            .put("account", a?.let { JSONObject().put("provider", it.provider).put("name", it.name) })
            .put("base", JSONArray(base))
            .put("dislikes_base_tracks", JSONArray(dislikesBaseTracks))
            .put("dislikes_base_artists", JSONArray(dislikesBaseArtists))
            .put("last_sync", _lastSync.value)
            .put("library_base", libBase)
            .put("lyric_offsets_base", offBaseObj)
        writeAtomic(f, o.toString())
    }

    private fun JSONArray?.strings(): List<String> =
        if (this == null) emptyList() else (0 until length()).map { optString(it) }

    private fun JSONObject?.floatMap(): Map<String, Float> {
        if (this == null) return emptyMap()
        val m = LinkedHashMap<String, Float>()
        keys().forEach { k ->
            val v = optDouble(k, Double.NaN).toFloat()
            if (v.isFinite()) m[k] = v
        }
        return m
    }
}

/** Dönen kod, uygulamanın son 30 dakikada başlattığı girişinki mi? */
internal fun loginExpected(startedMs: Long, nonce: String?, state: String?, nowMs: Long): Boolean =
    !nonce.isNullOrEmpty() && nonce == state && startedMs > 0L && nowMs - startedMs in 0L..30L * 60L * 1000L
