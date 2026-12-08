package space.vynz.app

import android.content.Context
import android.util.Log
import java.io.File
import java.util.concurrent.Executors
import kotlin.math.abs
import kotlin.math.round
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONObject

/**
 * Şarkı başına söz zamanlama kayması (`lyric-offsets.json`): masaüstüyle birebir aynı biçim
 * (`{"0-<videoId>": saniye}`). Vynz Hesap üzerinden iki yönlü eşitlenir.
 */
object LyricOffsets {
    private var file: File? = null
    private val writer = Executors.newSingleThreadExecutor()

    private val _offsets = MutableStateFlow<Map<String, Float>>(emptyMap())
    private val _edits = MutableStateFlow(0)

    val offsets: StateFlow<Map<String, Float>> = _offsets.asStateFlow()
    /** Yerel değişiklik olunca artar: bulut eşitlemesi tetiklenir. */
    val edits: StateFlow<Int> = _edits.asStateFlow()

    /** Masaüstü `TrackInfo::key()` biçimi (`Source::Ytm` = 0). */
    fun keyOf(trackId: String): String = "0-$trackId"

    @Synchronized
    fun init(context: Context) {
        if (file != null) return
        val f = File(context.applicationContext.filesDir, "lyric-offsets.json")
        file = f
        if (!f.exists()) return
        try {
            val o = JSONObject(f.readText())
            val map = LinkedHashMap<String, Float>()
            o.keys().forEach { k ->
                val v = norm(o.optDouble(k, Double.NaN).toFloat())
                if (v != null) map[k] = v
            }
            _offsets.value = map
        } catch (e: Exception) {
            Log.w("VynzOffsets", "söz kaymaları okunamadı", e)
        }
    }

    fun get(trackId: String): Float = _offsets.value[keyOf(trackId)] ?: 0f

    /** Kaymayı `delta` saniye değiştirir (±0,5 sn gibi); sıfıra inerse kaydı siler. */
    @Synchronized
    fun shift(trackId: String, delta: Float): Float {
        if (trackId.isEmpty()) return 0f
        val k = keyOf(trackId)
        val cur = _offsets.value[k] ?: 0f
        val next = norm(cur + delta)
        val map = _offsets.value.toMutableMap()
        if (next == null) map.remove(k) else map[k] = next
        _offsets.value = map
        save(edited = true)
        return next ?: 0f
    }

    /** Şarkının söz kaymasını sıfırlar (haritadan siler). */
    @Synchronized
    fun reset(trackId: String) {
        if (trackId.isEmpty()) return
        val k = keyOf(trackId)
        if (k !in _offsets.value) return
        val map = _offsets.value.toMutableMap()
        map.remove(k)
        _offsets.value = map
        save(edited = true)
    }

    /** Bulut eşitlemesinden gelen birleşik kaymalar (YTM-dışı anahtarlar da korunur). */
    @Synchronized
    fun replaceFromCloud(merged: Map<String, Float>) {
        val clean = LinkedHashMap<String, Float>()
        merged.forEach { (k, v) -> norm(v)?.let { clean[k] = it } }
        if (mapsEqual(clean, _offsets.value)) return
        _offsets.value = clean
        save(edited = false)
    }

    private fun norm(v: Float): Float? {
        if (!v.isFinite()) return null
        val r = round(v * 10f) / 10f
        return if (abs(r) > 0.01f) r else null
    }

    private fun mapsEqual(a: Map<String, Float>, b: Map<String, Float>): Boolean {
        if (a.size != b.size) return false
        return a.all { (k, v) -> b[k]?.let { abs(it - v) < 0.005f } == true }
    }

    private fun save(edited: Boolean) {
        val f = file ?: return
        val o = JSONObject()
        _offsets.value.forEach { (k, v) -> o.put(k, v.toDouble()) }
        val text = o.toString()
        writer.execute { writeAtomic(f, text) }
        if (edited) _edits.value++
    }
}
