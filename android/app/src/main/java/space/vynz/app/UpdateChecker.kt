package space.vynz.app

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Log
import java.net.HttpURLConnection
import java.net.URL
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import org.json.JSONArray

/** Karşılaştırılabilir sürüm numarası; ön sürüm aynı sayılı kararlı sürümden küçüktür. */
data class SemVer(
    val major: Int,
    val minor: Int,
    val patch: Int,
    /** "beta.2" → ["beta", "2"]; kararlı sürümde boş. */
    val pre: List<String>,
) : Comparable<SemVer> {
    val preRelease: Boolean get() = pre.isNotEmpty()

    override fun compareTo(other: SemVer): Int {
        if (major != other.major) return major.compareTo(other.major)
        if (minor != other.minor) return minor.compareTo(other.minor)
        if (patch != other.patch) return patch.compareTo(other.patch)
        if (preRelease != other.preRelease) return if (preRelease) -1 else 1
        // SemVer 11.4: sayılar sayı olarak, sayı < yazı, kısa olan küçük.
        for ((a, b) in pre.zip(other.pre)) {
            val x = a.toIntOrNull()
            val y = b.toIntOrNull()
            val c = when {
                x != null && y != null -> x.compareTo(y)
                x != null -> -1
                y != null -> 1
                else -> a.compareTo(b)
            }
            if (c != 0) return c
        }
        return pre.size.compareTo(other.pre.size)
    }
}

/** GitHub Releases yanıtındaki tek bir sürüm kaydı (saf veri). */
data class ReleaseEntry(
    val tagName: String,
    val htmlUrl: String,
    val draft: Boolean,
    val prerelease: Boolean,
)

/** Kullanıcıya bildirilecek yeni Android sürümü. */
data class UpdateInfo(
    val version: String,
    val url: String,
)

internal const val ANDROID_TAG_PREFIX = "android-v"
private const val REPO_RELEASES_BASE = "https://github.com/LURIDD/vynz/releases/"

/** "0.2.0", "v0.2.1", "0.3.0-beta.1" → SemVer; geçersizse null. */
fun parseVersion(raw: String): SemVer? {
    val trimmed = raw.trim().removePrefix("v")
    if (trimmed.isEmpty()) return null
    val dash = trimmed.indexOf('-')
    val core = if (dash >= 0) trimmed.substring(0, dash) else trimmed
    val pre = if (dash >= 0) trimmed.substring(dash + 1).split('.') else emptyList()
    if (pre.any { it.isEmpty() }) return null
    val parts = core.split('.')
    if (parts.isEmpty() || parts.size > 3) return null
    val major = parts[0].toIntOrNull()?.takeIf { it >= 0 } ?: return null
    val minor = if (parts.size > 1) parts[1].toIntOrNull()?.takeIf { it >= 0 } ?: return null else 0
    val patch = if (parts.size > 2) parts[2].toIntOrNull()?.takeIf { it >= 0 } ?: return null else 0
    return SemVer(major, minor, patch, pre)
}

/** Yalnız `android-v` önekli etiketleri kabul eder; masaüstü `v0.5.x` etiketlerini eler. */
fun parseAndroidTag(tag: String): String? {
    val t = tag.trim()
    if (!t.startsWith(ANDROID_TAG_PREFIX)) return null
    val ver = t.removePrefix(ANDROID_TAG_PREFIX)
    return if (parseVersion(ver) != null) ver else null
}

/** `candidate` sürümü `current` sürümünden yeniyse true (saf işlev). */
fun isNewerVersion(candidate: String, current: String): Boolean {
    val a = parseVersion(candidate) ?: return false
    val b = parseVersion(current) ?: return false
    return a > b
}

/**
 * Sürüm listesinden `android-v` önekli, taslak olmayan en yeni sürümü seçer.
 * Ön sürümler yalnız kendisi de ön sürüm kullananlara bildirilir.
 */
fun findLatestAndroidUpdate(releases: List<ReleaseEntry>, currentVersion: String): UpdateInfo? {
    val allowPre = parseVersion(currentVersion)?.preRelease == true
    var bestVer: SemVer? = null
    var bestInfo: UpdateInfo? = null
    for (r in releases) {
        if (r.draft || (r.prerelease && !allowPre)) continue
        val verStr = parseAndroidTag(r.tagName) ?: continue
        val ver = parseVersion(verStr) ?: continue
        if (ver.preRelease && !allowPre) continue
        if (!isNewerVersion(verStr, currentVersion)) continue
        if (bestVer == null || ver > bestVer) {
            bestVer = ver
            val safeUrl = r.htmlUrl.takeIf { it.startsWith(REPO_RELEASES_BASE) }
                ?: "${REPO_RELEASES_BASE}tag/${r.tagName.trim()}"
            bestInfo = UpdateInfo(verStr, safeUrl)
        }
    }
    return bestInfo
}

/**
 * Yeni sürüm bildirimi: günde en çok bir kez GitHub Releases listesini denetler,
 * yalnız `android-v` etiketlerini süzer; hata olursa sessiz kalır.
 * `BuildConfig.UPDATE_CHECK == false` (F-Droid derlemesi) iken tamamen kapalıdır.
 */
object UpdateChecker {
    private const val TAG = "VynzUpdate"
    private const val PREFS = "update_check"
    private const val KEY_LAST_CHECK = "last_check_ms"
    private const val KEY_VERSION = "cached_version"
    private const val KEY_URL = "cached_url"
    private const val KEY_DISMISSED = "dismissed_version"
    private const val API_URL = "https://api.github.com/repos/LURIDD/vynz/releases?per_page=30"
    private const val CHECK_INTERVAL_MS = 24L * 60 * 60 * 1000
    private const val STARTUP_DELAY_MS = 3_000L

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var started = false

    private val _available = MutableStateFlow<UpdateInfo?>(null)
    val available: StateFlow<UpdateInfo?> = _available.asStateFlow()

    private val _dismissed = MutableStateFlow("")
    val dismissed: StateFlow<String> = _dismissed.asStateFlow()

    @Synchronized
    fun init(context: Context) {
        if (!BuildConfig.UPDATE_CHECK || started) return
        started = true
        val app = context.applicationContext
        val prefs = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        _dismissed.value = prefs.getString(KEY_DISMISSED, "").orEmpty()
        val cachedVer = prefs.getString(KEY_VERSION, "").orEmpty()
        val cachedUrl = prefs.getString(KEY_URL, "").orEmpty()
        if (cachedVer.isNotEmpty() && cachedUrl.isNotEmpty() && isNewerVersion(cachedVer, BuildConfig.VERSION_NAME)) {
            _available.value = UpdateInfo(cachedVer, cachedUrl)
        }
        val last = prefs.getLong(KEY_LAST_CHECK, 0L)
        if (System.currentTimeMillis() - last < CHECK_INTERVAL_MS) return
        scope.launch {
            // Açılış çizimini geciktirmemek için kısa bekleme.
            delay(STARTUP_DELAY_MS)
            fetchAndStore(prefs)
        }
    }

    fun dismissBanner(context: Context, version: String) {
        _dismissed.value = version
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit().putString(KEY_DISMISSED, version).apply()
    }

    fun openReleasePage(context: Context, url: String) {
        runCatching {
            val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            context.startActivity(intent)
        }
    }

    private fun fetchAndStore(prefs: android.content.SharedPreferences) {
        runCatching {
            val conn = (URL(API_URL).openConnection() as HttpURLConnection).apply {
                connectTimeout = 10_000
                readTimeout = 10_000
                setRequestProperty("User-Agent", "Vynz/${BuildConfig.VERSION_NAME} Android")
                setRequestProperty("Accept", "application/vnd.github+json")
            }
            try {
                if (conn.responseCode !in 200..299) return
                val body = conn.inputStream.bufferedReader().use { it.readText() }
                val arr = JSONArray(body)
                val entries = ArrayList<ReleaseEntry>(arr.length())
                for (i in 0 until arr.length()) {
                    val o = arr.optJSONObject(i) ?: continue
                    entries.add(
                        ReleaseEntry(
                            tagName = o.optString("tag_name"),
                            htmlUrl = o.optString("html_url"),
                            draft = o.optBoolean("draft", false),
                            prerelease = o.optBoolean("prerelease", false),
                        ),
                    )
                }
                val found = findLatestAndroidUpdate(entries, BuildConfig.VERSION_NAME)
                _available.value = found
                prefs.edit()
                    .putLong(KEY_LAST_CHECK, System.currentTimeMillis())
                    .putString(KEY_VERSION, found?.version.orEmpty())
                    .putString(KEY_URL, found?.url.orEmpty())
                    .apply()
            } finally {
                conn.disconnect()
            }
        }.onFailure { e ->
            if (BuildConfig.DEBUG) Log.d(TAG, "sürüm denetimi sessizce atlandı: ${e.message}")
        }
    }
}
