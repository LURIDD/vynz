package space.vynz.app

import java.text.Normalizer
import java.util.Locale
import space.vynz.ffi.Track

private val MARKS = Regex("[\\u0300-\\u036f'’‘`]")
private val BREAKS = Regex("[\\p{P}\\p{S}\\s]+")

/**
 * Liste içi arama: aksan, büyük-küçük harf ve kelime sırası fark etmez.
 * Masaüstündeki eşi `core/src/listfind.rs`; ikisi aynı örneklerle sınanır.
 */
internal fun foldForFind(s: String): String =
    Normalizer.normalize(s.lowercase(Locale.ROOT), Normalizer.Form.NFD)
        .replace(MARKS, "")
        .replace('ı', 'i')
        .replace(BREAKS, " ")

/** Aramanın kelimeleri; boşsa bütün liste görünür. */
internal fun findWords(query: String): List<String> = foldForFind(query).split(' ').filter { it.isNotEmpty() }

/** Eşleşen şarkılar, listedeki gerçek sıralarıyla. */
internal fun findInList(tracks: List<Track>, query: String): List<IndexedValue<Track>> {
    val words = findWords(query)
    val all = tracks.withIndex().toList()
    if (words.isEmpty()) return all
    return all.filter { (_, t) ->
        val hay = foldForFind(t.title + "\n" + t.artist + "\n" + t.album)
        words.all { it in hay }
    }
}
