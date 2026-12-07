package space.vynz.app

import android.content.Context
import android.util.Log
import java.io.File
import java.util.Locale
import java.util.concurrent.Executors
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject
import space.vynz.ffi.Card
import space.vynz.ffi.Shelf
import space.vynz.ffi.Track

/**
 * Önerilmeyen şarkılar ve sanatçılar: masaüstü `dislikes.json` ile aynı veri, Vynz Hesap ile
 * iki yönlü eşitlenir. Ana sayfa rafları, raf Tümü sayfası ve radyo/otomatik sıra bunu süzer.
 */
object Dislikes {
    private var file: File? = null
    private val writer = Executors.newSingleThreadExecutor()

    private val _tracks = MutableStateFlow<List<Track>>(emptyList())
    private val _artists = MutableStateFlow<List<String>>(emptyList())
    private val _edits = MutableStateFlow(0)

    val tracks: StateFlow<List<Track>> = _tracks.asStateFlow()
    val artists: StateFlow<List<String>> = _artists.asStateFlow()
    /** Yerel değişiklik olunca artar: bulut eşitlemesi tetiklenir. */
    val edits: StateFlow<Int> = _edits.asStateFlow()

    @Synchronized
    fun init(context: Context) {
        if (file != null) return
        val f = File(context.applicationContext.filesDir, "dislikes.json")
        file = f
        if (!f.exists()) return
        try {
            val o = JSONObject(f.readText())
            _tracks.value = o.optJSONArray("tracks").tracks()
            val arr = o.optJSONArray("artists")
            _artists.value = if (arr == null) emptyList() else (0 until arr.length()).mapNotNull { i ->
                arr.optString(i).takeIf { normArtist(it).isNotEmpty() }
            }
        } catch (e: Exception) {
            Log.w("VynzDislikes", "önerilmeyenler okunamadı", e)
        }
    }

    /** Asıl sanatçı (virgülden öncesi). */
    fun primaryArtist(artist: String): String = artist.split(',').firstOrNull()?.trim().orEmpty()

    /** Masaüstü ve core `norm_artist` ile birebir aynı normalleştirme. */
    fun normArtist(name: String): String {
        val primary = name.split(',').firstOrNull().orEmpty()
        val lower = primary.lowercase(Locale.ROOT).map(::foldChar).joinToString("")
        val sb = StringBuilder(lower.length)
        var depth = 0
        for (c in lower) {
            when (c) {
                '(', '[' -> depth++
                ')', ']' -> if (depth > 0) depth--
                else -> if (depth == 0) sb.append(c)
            }
        }
        val cut = sb.toString().substringBefore(" - ")
        val alnum = buildString(cut.length) {
            for (c in cut) append(if (c.isLetterOrDigit()) c else ' ')
        }
        return alnum.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }.joinToString(" ")
    }

    private fun foldChar(c: Char): Char = when (c) {
        'ç' -> 'c'
        'ğ' -> 'g'
        'ı', 'î', 'í', 'ì' -> 'i'
        'ö', 'ó', 'ò', 'ô' -> 'o'
        'ş' -> 's'
        'ü', 'ú', 'ù', 'û' -> 'u'
        'â', 'á', 'à', 'ä', 'ã' -> 'a'
        'é', 'è', 'ê', 'ë' -> 'e'
        'ñ' -> 'n'
        else -> c
    }

    @Synchronized
    fun dislikeTrack(t: Track) {
        if (t.id.isEmpty()) return
        if (_tracks.value.none { it.id == t.id }) {
            _tracks.value = listOf(t) + _tracks.value
            save(edited = true)
        }
        Library.unlike(t.id)
    }

    @Synchronized
    fun undislikeTrack(id: String) {
        val next = _tracks.value.filterNot { it.id == id }
        if (next.size != _tracks.value.size) {
            _tracks.value = next
            save(edited = true)
        }
    }

    @Synchronized
    fun dislikeArtist(artist: String) {
        val primary = primaryArtist(artist)
        val nid = normArtist(primary)
        if (nid.isEmpty()) return
        if (_artists.value.none { normArtist(it) == nid }) {
            _artists.value = listOf(primary) + _artists.value
            save(edited = true)
        }
    }

    @Synchronized
    fun undislikeArtist(artist: String) {
        val nid = normArtist(artist)
        val next = _artists.value.filterNot { normArtist(it) == nid }
        if (next.size != _artists.value.size) {
            _artists.value = next
            save(edited = true)
        }
    }

    /** Bulut eşitlemesinden gelen birleşik beğenmemeler. */
    @Synchronized
    fun replaceFromCloud(tracks: List<Track>, artists: List<String>) {
        val sameTracks = tracks.map { it.id } == _tracks.value.map { it.id }
        val sameArtists = artists.map(::normArtist) == _artists.value.map(::normArtist)
        if (sameTracks && sameArtists) return
        _tracks.value = tracks
        _artists.value = artists
        save(edited = false)
    }

    fun isDisliked(t: Track, tracks: List<Track> = _tracks.value, artists: List<String> = _artists.value): Boolean {
        if (tracks.any { it.id == t.id }) return true
        val aid = normArtist(t.artist)
        return aid.isNotEmpty() && artists.any { normArtist(it) == aid }
    }

    fun isArtistDisliked(name: String, artists: List<String> = _artists.value): Boolean {
        val aid = normArtist(name)
        return aid.isNotEmpty() && artists.any { normArtist(it) == aid }
    }

    fun isCardDisliked(c: Card, artists: List<String> = _artists.value): Boolean =
        c.kind == "artist" && isArtistDisliked(c.title, artists)

    fun filterShelf(s: Shelf, tracks: List<Track> = _tracks.value, artists: List<String> = _artists.value): Shelf {
        if (tracks.isEmpty() && artists.isEmpty()) return s
        val fTracks = s.tracks.filterNot { isDisliked(it, tracks, artists) }
        val fCards = s.cards.filterNot { isCardDisliked(it, artists) }
        return if (fTracks.size == s.tracks.size && fCards.size == s.cards.size) s else s.copy(tracks = fTracks, cards = fCards)
    }

    private fun save(edited: Boolean) {
        val f = file ?: return
        val text = JSONObject()
            .put("tracks", _tracks.value.json())
            .put("artists", JSONArray(_artists.value))
            .toString()
        writer.execute { writeAtomic(f, text) }
        if (edited) _edits.value++
    }
}
