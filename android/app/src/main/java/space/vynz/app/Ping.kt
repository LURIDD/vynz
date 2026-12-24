package space.vynz.app

import android.content.Context
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Locale
import kotlin.concurrent.thread

/**
 * Anonim günlük kurulum sayacı (masaüstüyle aynı uç nokta ve biçim): günde en fazla bir kez (sürüm değişince hemen)
 * karması alınmış rastgele kurulum kimliği, sürüm ve "android" gönderilir. Dinleme, hesap ya da
 * cihaz bilgisi gitmez. Ayarlar'dan kapatılır; geliştirme derlemeleri hiç göndermez.
 */
object Ping {
    private const val URL_PING = "https://vynz.space/api/ping"
    private const val MIN_GAP_MS = 20L * 3600 * 1000

    fun onceDaily(context: Context) {
        if (BuildConfig.DEBUG || !AppPrefs.anonPing) return
        val p = context.applicationContext.getSharedPreferences("ping", Context.MODE_PRIVATE)
        val now = System.currentTimeMillis()
        // sürüm değiştiyse beklemeden gönder: güncelleme sayaca hemen yansısın
        val sameVersion = p.getString("last_version", null) == BuildConfig.VERSION_NAME
        if (sameVersion && now - p.getLong("last", 0L) < MIN_GAP_MS) return
        thread(name = "vynz-ping", isDaemon = true) {
            runCatching {
                val raw = p.getString("install_id", null) ?: ByteArray(32).also { SecureRandom().nextBytes(it) }
                    .joinToString("") { String.format(Locale.ROOT, "%02x", it) }
                    .also { p.edit().putString("install_id", it).apply() }
                val hash = MessageDigest.getInstance("SHA-256").digest(raw.toByteArray()).joinToString("") { String.format(Locale.ROOT, "%02x", it) }
                val body = """{"id":"$hash","version":"${BuildConfig.VERSION_NAME}","os":"android"}"""
                val c = URL(URL_PING).openConnection() as HttpURLConnection
                c.requestMethod = "POST"
                c.connectTimeout = 10_000
                c.readTimeout = 10_000
                c.doOutput = true
                c.setRequestProperty("Content-Type", "application/json")
                c.outputStream.use { it.write(body.toByteArray()) }
                if (c.responseCode == 200) p.edit().putLong("last", now).putString("last_version", BuildConfig.VERSION_NAME).apply()
                c.disconnect()
            }
        }
    }
}
