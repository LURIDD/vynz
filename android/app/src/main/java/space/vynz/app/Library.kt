package space.vynz.app

import android.content.Context
import android.util.Log
import java.io.File
import java.util.concurrent.Executors
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject
import space.vynz.ffi.Track

/**
 * Cihazdaki kitaplık: beğeniler ve son dinlenenler. Tek bir JSON dosyasında durur
 * (filesDir/library.json); arayüz ve çalma hizmeti aynı süreçte, aynı nesneyi kullanır.
 */
object Library {
    private const val RECENT_MAX = 100

    private var file: File? = null
    private val writer = Executors.newSingleThreadExecutor()

    private val _likes = MutableStateFlow<List<Track>>(emptyList())
    private val _recents = MutableStateFlow<List<Track>>(emptyList())
    val likes: StateFlow<List<Track>> = _likes.asStateFlow()
    val recents: StateFlow<List<Track>> = _recents.asStateFlow()

    @Synchronized
    fun init(context: Context) {
        if (file != null) return
        val f = File(context.applicationContext.filesDir, "library.json")
        file = f
        if (!f.exists()) return
        try {
            val o = JSONObject(f.readText())
            _likes.value = o.optJSONArray("likes").tracks()
            _recents.value = o.optJSONArray("recents").tracks()
        } catch (e: Exception) {
            Log.w("VynzLibrary", "kitaplık okunamadı", e)
        }
    }

    fun isLiked(id: String): Boolean = _likes.value.any { it.id == id }

    @Synchronized
    fun toggleLike(t: Track) {
        val liked = !isLiked(t.id)
        _likes.value = if (!liked) _likes.value.filter { it.id != t.id } else listOf(t) + _likes.value
        save()
        YtmAccount.rate(t.id, liked)
    }

    /** Geri al: kaldırılan beğeniyi eski sırasına koyar. */
    @Synchronized
    fun restoreLike(t: Track, index: Int) {
        if (isLiked(t.id)) return
        val l = _likes.value.toMutableList()
        l.add(index.coerceIn(0, l.size), t)
        _likes.value = l
        save()
        YtmAccount.rate(t.id, true)
    }

    /** Beğendiklerim sayfası açıkken kalple kaldırılan şarkı satırdan kaybolur: o zaman "Geri al" çıkar. */
    @Volatile var likedPageOpen = false
    /** Geri al çubuğu (MainActivity bağlar): ileti, geri alma. */
    @Volatile var undoBar: ((String, () -> Unit) -> Unit)? = null

    /** Kalp düğmesi: aç/kapa; Beğendiklerim açıkken kaldırma geri alınabilir. */
    fun heartTap(t: Track, removedMsg: String) {
        val at = _likes.value.indexOfFirst { it.id == t.id }
        toggleLike(t)
        val bar = undoBar
        if (at >= 0 && likedPageOpen && bar != null) bar(removedMsg) { restoreLike(t, at) }
    }

    /** Beğenilmişse kaldırır (ör. "Bunu önerme" seçildiğinde). */
    @Synchronized
    fun unlike(id: String) {
        if (!isLiked(id)) return
        _likes.value = _likes.value.filter { it.id != id }
        save()
        YtmAccount.rate(id, false)
    }

    /** Listede olmayanları sona ekler (YouTube Music beğenileri); eklenen sayısı. */
    @Synchronized
    fun addLikes(list: List<Track>): Int {
        val have = _likes.value.mapTo(HashSet()) { it.id }
        val fresh = list.filter { it.id.isNotEmpty() && have.add(it.id) }
        if (fresh.isEmpty()) return 0
        _likes.value = _likes.value + fresh
        save()
        return fresh.size
    }

    /** Bulut eşitlemesinin birleştirdiği beğenilerle değiştirir. */
    @Synchronized
    fun replaceLikes(list: List<Track>) {
        if (list.map { it.id } == _likes.value.map { it.id }) return
        _likes.value = list
        save()
    }

    @Synchronized
    fun addRecent(t: Track) {
        if (t.id.isEmpty() || _recents.value.firstOrNull()?.id == t.id) return
        _recents.value = (listOf(t) + _recents.value.filter { it.id != t.id }).take(RECENT_MAX)
        save()
    }

    private fun save() {
        val f = file ?: return
        val text = JSONObject()
            .put("likes", _likes.value.json())
            .put("recents", _recents.value.json())
            .toString()
        writer.execute { writeAtomic(f, text) }
    }

}

fun List<Track>.json(): JSONArray = JSONArray().also { a ->
    forEach {
        a.put(
            JSONObject()
                .put("id", it.id).put("title", it.title).put("artist", it.artist)
                .put("album", it.album).put("duration", it.duration.toDouble()).put("thumb", it.thumb),
        )
    }
}

fun JSONArray?.tracks(): List<Track> {
    if (this == null) return emptyList()
    return (0 until length()).mapNotNull { i ->
        val o = optJSONObject(i) ?: return@mapNotNull null
        Track(
            id = o.optString("id").takeIf { it.isNotEmpty() } ?: return@mapNotNull null,
            title = o.optString("title"),
            artist = o.optString("artist"),
            album = o.optString("album"),
            duration = o.optDouble("duration", 0.0).toFloat(),
            thumb = o.optString("thumb"),
        )
    }
}

/** Dosyayı yarım bırakmadan yazar: önce geçici dosyaya, sonra yerine taşır. */
fun writeAtomic(f: File, text: String) {
    val tmp = File(f.parentFile, f.name + ".tmp")
    tmp.writeText(text)
    if (!tmp.renameTo(f)) Log.w("Vynz", "yazılamadı: ${f.name}")
}

/** İkili dosyayı (kapak vb.) yarım bırakmadan yazar: önce geçici dosyaya, sonra yerine taşır. */
fun writeAtomicBytes(f: File, bytes: ByteArray) {
    val tmp = File(f.parentFile, f.name + ".tmp")
    tmp.writeBytes(bytes)
    if (!tmp.renameTo(f)) Log.w("Vynz", "yazılamadı: ${f.name}")
}
