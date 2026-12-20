package space.vynz.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import space.vynz.ffi.Track

class DownloadLogicTest {
    private fun track(id: String, title: String = "Song $id") = Track(
        id = id,
        title = title,
        artist = "Artist $id",
        album = "Album $id",
        duration = 185.5f,
        thumb = "https://img.example/$id.jpg",
    )

    @Test
    fun safeDownloadIdPreventsCaseAndCharCollisions() {
        val a = safeDownloadId("AbCdEf12345")
        val b = safeDownloadId("abcdef12345")
        val c = safeDownloadId("AbCdEf12345")
        assertNotEquals(a, b)
        assertNotEquals(a.lowercase(), b.lowercase())
        assertEquals(a, c)

        val traversal = safeDownloadId("../evil/path?x=1")
        assertFalse(traversal.contains('/'))
        assertFalse(traversal.contains(".."))
        assertTrue(traversal.matches(Regex("[a-z0-9_-]+")))
    }

    @Test
    fun indexAndQueueJsonRoundTripAndCorruptHandling() {
        val special = Track(
            id = "id_1",
            title = "Şarkı \"Adı\" \\ Yeni\nSatır",
            artist = "Sanatçı & Arkadaşları",
            album = "Albüm\t1",
            duration = 213.25f,
            thumb = "https://example.com/a.jpg?x=1&y=2",
        )
        val entries = listOf(
            DownloadedTrack(special, addedAt = 1_700_000_000_000L, bytes = 4_567_890L),
            DownloadedTrack(track("id_2"), addedAt = 1_700_000_001_000L, bytes = 3_210_000L),
        )
        val encoded = DownloadJson.encodeIndex(entries)
        val decoded = DownloadJson.decodeIndex(encoded)
        assertEquals(2, decoded.size)
        assertEquals(special.id, decoded[0].track.id)
        assertEquals(special.title, decoded[0].track.title)
        assertEquals(special.artist, decoded[0].track.artist)
        assertEquals(special.album, decoded[0].track.album)
        assertEquals(special.thumb, decoded[0].track.thumb)
        assertEquals(4_567_890L, decoded[0].bytes)
        assertEquals(1_700_000_000_000L, decoded[0].addedAt)

        // Bozuk veya yarım JSON çökmeden boş döner.
        assertEquals(emptyList<DownloadedTrack>(), DownloadJson.decodeIndex(""))
        assertEquals(emptyList<DownloadedTrack>(), DownloadJson.decodeIndex("{not an array}"))
        assertEquals(emptyList<DownloadedTrack>(), DownloadJson.decodeIndex("[{\"id\":\"x\""))
        // bytes <= 0 veya id boş olan kayıtlar elenir.
        val filtered = DownloadJson.decodeIndex(
            """[{"id":"","title":"a","bytes":100},{"id":"ok","title":"b","bytes":0},{"id":"good","title":"c","bytes":512}]""",
        )
        assertEquals(1, filtered.size)
        assertEquals("good", filtered[0].track.id)

        // Kuyruk JSON gidiş-dönüş ve bozuk veri.
        val qEncoded = DownloadJson.encodeQueue(listOf(special, track("q2")))
        val qDecoded = DownloadJson.decodeQueue(qEncoded)
        assertEquals(listOf("id_1", "q2"), qDecoded.map { it.id })
        assertEquals(emptyList<Track>(), DownloadJson.decodeQueue("bozuk"))
    }

    @Test
    fun contentRangeParsingAndCompletionCriteria() {
        assertEquals(ContentRange(0L, 1048575L, 5242880L), parseContentRange("bytes 0-1048575/5242880"))
        assertEquals(ContentRange(100L, 199L, 200L), parseContentRange("  BYTES 100-199/200 "))

        // Toplam bilinmiyorsa (*) ya da bozuksa null.
        assertNull(parseContentRange(null))
        assertNull(parseContentRange(""))
        assertNull(parseContentRange("bytes 0-100/*"))
        assertNull(parseContentRange("items 0-10/20"))
        assertNull(parseContentRange("bytes 200-100/500"))
        assertNull(parseContentRange("bytes 0-500/500"))
        assertNull(parseContentRange("bytes -1-10/100"))

        assertTrue(isDownloadComplete(5_000_000L, 5_000_000L))
        assertFalse(isDownloadComplete(4_999_999L, 5_000_000L))
        assertFalse(isDownloadComplete(5_000_000L, null))
        assertFalse(isDownloadComplete(0L, 0L))
    }

    @Test
    fun queueDeduplicationAndRestore() {
        val c = DownloadCoordinator()
        val t1 = track("t1")
        val t2 = track("t2")
        val t3 = track("t3")

        val (added1, snap1) = c.enqueue(listOf(t1, t2, t1))
        assertEquals(2, added1)
        assertEquals(listOf("t1", "t2"), snap1.queue.map { it.id })

        // Zaten kuyrukta olan tekrar eklenmez.
        val (added2, snap2) = c.enqueue(listOf(t2, t3))
        assertEquals(1, added2)
        assertEquals(listOf("t1", "t2", "t3"), snap2.queue.map { it.id })

        // Tamamlanan şarkı yeniden kuyruğa girmez.
        val lease = c.claimNext()!!
        val (ok, _) = c.complete(lease, addedAt = 100L, bytes = 2048L)
        assertTrue(ok)
        val (added3, _) = c.enqueue(listOf(t1))
        assertEquals(0, added3)
    }

    @Test
    fun cancelAndRemoveRacePreventsResurrection() {
        val c = DownloadCoordinator()
        val t1 = track("t1")
        val t2 = track("t2")
        c.enqueue(listOf(t1, t2))

        // İptal yarışı: indirme sürerken iptal edilirse complete() reddeder.
        val lease1 = c.claimNext()!!
        val (wasActive1, _) = c.cancel("t1")
        assertTrue(wasActive1)
        assertFalse(c.isLeaseValid(lease1))
        val (committed1, snap1) = c.complete(lease1, addedAt = 1L, bytes = 1000L)
        assertFalse(committed1)
        assertFalse(c.isDownloaded("t1"))
        assertEquals(listOf("t2"), snap1.queue.map { it.id })

        // Silme yarışı: t2 inerken removeAll() yapılırsa complete() reddeder.
        val lease2 = c.claimNext()!!
        val (wasActive2, _) = c.removeAll()
        assertTrue(wasActive2)
        val (committed2, snap2) = c.complete(lease2, addedAt = 2L, bytes = 2000L)
        assertFalse(committed2)
        assertTrue(snap2.downloaded.isEmpty())
        assertTrue(snap2.queue.isEmpty())

        // Ağ kesintisinde releaseLease() kuyruğu korur ve sonra yeniden alınabilir.
        c.enqueue(listOf(t1))
        val lease3 = c.claimNext()!!
        c.releaseLease(lease3)
        val lease4 = c.claimNext()
        assertNotNull(lease4)
        assertEquals("t1", lease4!!.track.id)
        assertTrue(c.complete(lease4, addedAt = 3L, bytes = 3000L).first)
        assertTrue(c.isDownloaded("t1"))
    }

    @Test
    fun reResolveAndTransientAndStorageDecisions() {
        assertTrue(shouldReResolveStream(403, alreadyReResolved = false))
        assertTrue(shouldReResolveStream(410, alreadyReResolved = false))
        assertFalse(shouldReResolveStream(403, alreadyReResolved = true))
        assertFalse(shouldReResolveStream(410, alreadyReResolved = true))
        assertFalse(shouldReResolveStream(404, alreadyReResolved = false))
        assertFalse(shouldReResolveStream(500, alreadyReResolved = false))

        assertTrue(isTransientHttpError(429))
        assertTrue(isTransientHttpError(500))
        assertTrue(isTransientHttpError(503))
        assertFalse(isTransientHttpError(403))
        assertFalse(isTransientHttpError(404))

        val margin = DOWNLOAD_FREE_SPACE_MARGIN_BYTES
        assertTrue(hasEnoughSpace(margin, 0L))
        assertFalse(hasEnoughSpace(margin - 1L, 0L))
        assertTrue(hasEnoughSpace(margin + 10_000_000L, 10_000_000L))
        assertFalse(hasEnoughSpace(margin + 5_000_000L, 10_000_000L))
    }

    @Test
    fun resumeOnlyWhenSavedTotalMatches() {
        assertEquals(500L, resumableTotal(200L, "500"))
        assertEquals(500L, resumableTotal(500L, "500\n"))
        assertNull(resumableTotal(200L, null))
        assertNull(resumableTotal(200L, "bozuk"))
        assertNull(resumableTotal(0L, "500"))
        assertNull(resumableTotal(600L, "500"))
    }

    @Test
    fun listProgressCountsDoneAndActive() {
        val ids = listOf("a", "b", "c", "d")
        assertNull(listProgress(ids, setOf("a"), emptySet(), null, 0f))
        assertNull("başka listenin indirmesi", listProgress(ids, setOf("a"), setOf("x"), "x", 0.5f))
        assertEquals(0.375f, listProgress(ids, setOf("a"), setOf("b", "c"), "b", 0.5f)!!, 0.001f)
        assertEquals(0f, listProgress(ids, emptySet(), setOf("b"), null, 0f)!!, 0.001f)
    }

    @Test
    fun loginOnlyWhenStartedHere() {
        assertFalse(loginExpected(0L, "a", "a", 5_000L))
        assertTrue(loginExpected(1_000L, "a", "a", 5_000L))
        assertFalse(loginExpected(1_000L, "a", "b", 5_000L))
        assertFalse(loginExpected(1_000L, "a", null, 5_000L))
        assertFalse(loginExpected(1_000L, null, null, 5_000L))
        assertFalse(loginExpected(1_000L, "", "", 5_000L))
        assertFalse(loginExpected(1_000L, "a", "a", 1_001L + 30L * 60L * 1000L))
        assertFalse(loginExpected(9_000L, "a", "a", 5_000L))
    }

    @Test
    fun indirmeTamponlanmaBasinaBirKezYolVerir() {
        assertFalse(shouldYieldToPlayback(0L, 100_000L, 15_000L))
        assertTrue(shouldYieldToPlayback(100_000L, 114_999L, 15_000L))
        assertFalse(shouldYieldToPlayback(100_000L, 115_000L, 15_000L))
    }
}
