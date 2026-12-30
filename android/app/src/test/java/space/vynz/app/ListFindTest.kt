package space.vynz.app

import org.junit.Assert.assertEquals
import org.junit.Test
import space.vynz.ffi.Track

/** Örnekler `core/src/listfind.rs` ile aynı. */
class ListFindTest {
    private fun t(title: String, artist: String, album: String = "") = Track(title, title, artist, album, 0f, "")

    @Test
    fun findsRegardlessOfAccentsCaseAndOrder() {
        listOf(
            listOf("sarki", "Şarkı Söyle", "Biri", true),
            listOf("ŞARKI", "sarki", "Biri", true),
            listOf("istanbul", "İstanbul", "Biri", true),
            listOf("İSTANBUL", "istanbul", "Biri", true),
            listOf("isik", "Işık", "Biri", true),
            listOf("im with you", "I'm With You", "Avril Lavigne", true),
            listOf("i’m", "I'm With You", "Avril Lavigne", true),
            listOf("avril with", "I'm With You", "Avril Lavigne", true),
            listOf("peep star", "Star Shopping", "Lil Peep", true),
            listOf("beyonce", "Halo", "Beyoncé", true),
            listOf("jay z", "99 Problems", "JAY-Z", true),
            listOf("remix", "Pain (Remix)", "Biri", true),
            listOf("فيروز", "نسم علينا الهوى", "فيروز", true),
            listOf("夜", "夜に駆ける", "YOASOBI", true),
            listOf("peep pain", "Star Shopping", "Lil Peep", false),
            listOf("zzz", "Star Shopping", "Lil Peep", false),
        ).forEach { (q, title, artist, want) ->
            assertEquals("$q / $title", want, findInList(listOf(t(title as String, artist as String)), q as String).isNotEmpty())
        }
    }

    @Test
    fun blankOrPunctuationOnlyShowsEverything() {
        val list = listOf(t("a", "b"), t("c", "d"))
        listOf("", "   ", "'", "-").forEach { q -> assertEquals(q, listOf(0, 1), findInList(list, q).map { it.index }) }
    }

    @Test
    fun keepsRealPositionsAndSearchesAlbums() {
        val list = listOf(t("a", "x", "Gece"), t("b", "x", "Gündüz"), t("c", "x", "Gece"))
        assertEquals(listOf(0, 2), findInList(list, "gece").map { it.index })
        assertEquals(listOf(1), findInList(list, "gunduz").map { it.index })
    }
}
