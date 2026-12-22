package space.vynz.app

import java.security.MessageDigest
import java.util.Locale
import space.vynz.ffi.Track

/** İndirilmiş şarkı kaydı (`index.json`). */
data class DownloadedTrack(
    val track: Track,
    val addedAt: Long,
    val bytes: Long,
)

/** İndirme hatası türü (kalıcı / geçici ayrımı ve yerelleştirilmiş metin için). */
enum class DownloadErrorKind {
    AGE_RESTRICTED,
    UNAVAILABLE,
    LOW_STORAGE,
    NETWORK,
    INCOMPLETE,
    OTHER,
}

/** Hatalı indirme kaydı. */
data class FailedDownload(
    val track: Track,
    val kind: DownloadErrorKind,
    val detail: String = "",
)

/** Kuyruğun bekleme nedeni. */
enum class WaitingReason {
    OFFLINE,
    WIFI_ONLY,
}

/** Aktif indirme ilerlemesi. */
data class ActiveDownload(
    val track: Track,
    val progress: Float,
    val downloadedBytes: Long,
    val totalBytes: Long,
)

/** Bir şarkının satırda gösterilen indirme durumu. */
sealed interface DownloadMark {
    data object None : DownloadMark
    data object Queued : DownloadMark
    data class Running(val percent: Int) : DownloadMark
    data object Failed : DownloadMark
    data object Done : DownloadMark
}

/** Kuyruk boşalınca bir kez bildirilen sonuç. */
data class DownloadSummary(val done: List<Track>, val failed: List<Track>)

/**
 * Listenin toplam ilerlemesi (0..1): yalnız listeden süren/sıradaki şarkı varken döner, yoksa `null`.
 */
fun listProgress(ids: Collection<String>, done: Set<String>, queued: Set<String>, activeId: String?, activeProgress: Float): Float? {
    if (ids.none { it in queued }) return null
    val sum = ids.sumOf { id ->
        when (id) {
            in done -> 1.0
            activeId -> activeProgress.coerceIn(0f, 1f).toDouble()
            else -> 0.0
        }
    }
    return (sum / ids.size).toFloat()
}

/** Ayrıştırılmış HTTP `Content-Range` başlığı (`bytes start-end/total`). */
data class ContentRange(
    val start: Long,
    val end: Long,
    val total: Long,
)

/**
 * YouTube kimliğinden dosya sistemi için güvenli ve çakışmasız ad üretir.
 *
 * Kimlik büyük/küçük harfe duyarlıdır; küçük harfli önek + UTF-8 SHA-256 özeti (16 onaltılık hane)
 * sayesinde büyük/küçük harf duyarsız dosya sistemlerinde ve özel karakterlerde bile farklı
 * kimlikler çakışmaz, yol geçişi (`..`, `/`) oluşmaz.
 */
fun safeDownloadId(id: String): String {
    val prefix = buildString {
        for (ch in id) {
            if (length >= 20) break
            val low = ch.lowercaseChar()
            if (low in 'a'..'z' || low in '0'..'9' || low == '-' || low == '_') {
                append(low)
            } else {
                append('_')
            }
        }
    }.ifEmpty { "t" }
    val hash = MessageDigest.getInstance("SHA-256")
        .digest(id.toByteArray(Charsets.UTF_8))
    val hex = buildString(16) {
        for (i in 0 until 8) {
            val b = hash[i].toInt() and 0xFF
            append(HEX[b ushr 4])
            append(HEX[b and 0x0F])
        }
    }
    return "${prefix}_$hex"
}

private const val HEX = "0123456789abcdef"

/**
 * `Content-Range: bytes <start>-<end>/<total>` başlığını ayrıştırır.
 * Toplam bilinmiyorsa (`*`) veya biçim bozuksa `null` döner.
 */
fun parseContentRange(header: String?): ContentRange? {
    if (header.isNullOrBlank()) return null
    val trimmed = header.trim()
    if (!trimmed.startsWith("bytes ", ignoreCase = true)) return null
    val body = trimmed.substring(6).trim()
    val slash = body.indexOf('/')
    if (slash <= 0 || slash == body.lastIndex) return null
    val rangePart = body.substring(0, slash).trim()
    val totalPart = body.substring(slash + 1).trim()
    if (totalPart == "*") return null
    val dash = rangePart.indexOf('-')
    if (dash <= 0 || dash == rangePart.lastIndex) return null
    val start = rangePart.substring(0, dash).trim().toLongOrNull() ?: return null
    val end = rangePart.substring(dash + 1).trim().toLongOrNull() ?: return null
    val total = totalPart.toLongOrNull() ?: return null
    if (start < 0 || end < start || total <= 0 || end >= total) return null
    return ContentRange(start, end, total)
}

/**
 * Tamamlanma ölçütü: `Content-Range` toplamı bilinmeli (> 0) ve yazılan bayt bu toplama eşit olmalı.
 */
fun isDownloadComplete(writtenBytes: Long, expectedTotal: Long?): Boolean =
    expectedTotal != null && expectedTotal > 0L && writtenBytes == expectedTotal

/** Yarım dosya sürdürülebiliyorsa beklenen toplam boyu; kayıt yok/bozuk ya da dosya taşmışsa `null`. */
fun resumableTotal(partBytes: Long, savedTotal: String?): Long? =
    savedTotal?.trim()?.toLongOrNull()?.takeIf { partBytes in 1L..it }

/** 403/410 yanıtında akış adresini bir kez yeniden çözme kararı. */
fun shouldReResolveStream(httpCode: Int, alreadyReResolved: Boolean): Boolean =
    (httpCode == 403 || httpCode == 410) && !alreadyReResolved

/** Geçici HTTP hatası mı (bekleyip yeniden denenebilir). */
fun isTransientHttpError(httpCode: Int): Boolean =
    httpCode == 429 || httpCode in 500..599

/** İndirme başlamadan veya toplam boyut öğrenilince yeterli boş alan var mı (200 MB pay). */
const val DOWNLOAD_FREE_SPACE_MARGIN_BYTES: Long = 200L * 1024L * 1024L

fun hasEnoughSpace(availableBytes: Long, remainingFileBytes: Long = 0L): Boolean =
    availableBytes - remainingFileBytes.coerceAtLeast(0L) >= DOWNLOAD_FREE_SPACE_MARGIN_BYTES

/**
 * İndirme kuyruğu ve tamamlananlar için yarışa dayanıklı saf durum makinesi.
 *
 * Her etkin indirme bir `(token, epoch)` çifti alır; işlem sırasında şarkı iptal edilir, silinir
 * ya da hepsi silinirse `complete()` kaydı reddeder, böylece silinen şarkı geri gelmez.
 */
class DownloadCoordinator {
    private val downloadedList = ArrayList<DownloadedTrack>()
    private val queueList = ArrayList<Track>()
    private val failedList = ArrayList<FailedDownload>()

    private var activeId: String? = null
    private var activeToken: Long = 0L
    private var activeCancelled: Boolean = false
    private var nextToken: Long = 1L
    private var epoch: Long = 1L

    data class ActiveLease(val track: Track, val token: Long, val epoch: Long)

    data class Snapshot(
        val downloaded: List<DownloadedTrack>,
        val queue: List<Track>,
        val failed: List<FailedDownload>,
    )

    @Synchronized
    fun restore(downloaded: List<DownloadedTrack>, queue: List<Track>): Snapshot {
        downloadedList.clear()
        val seenDone = HashSet<String>()
        for (d in downloaded) {
            if (d.track.id.isNotEmpty() && seenDone.add(d.track.id)) {
                downloadedList.add(d)
            }
        }
        queueList.clear()
        val seenQueue = HashSet<String>()
        for (t in queue) {
            if (t.id.isNotEmpty() && t.id !in seenDone && seenQueue.add(t.id)) {
                queueList.add(t)
            }
        }
        failedList.clear()
        return snapshot()
    }

    /** Kuyruğa ekler; zaten inmiş ya da kuyrukta olanları atlar. Eklenen sayısını döner. */
    @Synchronized
    fun enqueue(tracks: List<Track>): Pair<Int, Snapshot> {
        val haveDone = downloadedList.mapTo(HashSet()) { it.track.id }
        val haveQueue = queueList.mapTo(HashSet()) { it.id }
        var added = 0
        for (t in tracks) {
            if (t.id.isEmpty()) continue
            if (t.id in haveDone || !haveQueue.add(t.id)) continue
            failedList.removeAll { it.track.id == t.id }
            queueList.add(t)
            added++
        }
        return added to snapshot()
    }

    /** Sıradaki işi etkin olarak teslim alır. */
    @Synchronized
    fun claimNext(): ActiveLease? {
        val next = queueList.firstOrNull() ?: return null
        val token = nextToken++
        activeId = next.id
        activeToken = token
        activeCancelled = false
        return ActiveLease(next, token, epoch)
    }

    /** Etkin işin hâlâ geçerli olup olmadığını kontrol eder. */
    @Synchronized
    fun isLeaseValid(lease: ActiveLease): Boolean =
        lease.epoch == epoch && lease.token == activeToken && !activeCancelled

    /**
     * Etkin işi hata veya tamamlanma olmadan bırakır (ör. ağ kesildi, Wi-Fi bekleniyor);
     * şarkı kuyruğun başında kalır ve koşul sağlanınca yeniden alınır.
     */
    @Synchronized
    fun releaseLease(lease: ActiveLease) {
        if (lease.epoch == epoch && lease.token == activeToken) {
            activeId = null
            activeToken = 0L
            activeCancelled = false
        }
    }

    /**
     * Etkin indirmeyi başarıyla kapatır. İptal/silme yarışı olduysa `false` döner ve listeye eklemez.
     */
    @Synchronized
    fun complete(lease: ActiveLease, addedAt: Long, bytes: Long): Pair<Boolean, Snapshot> {
        if (!isLeaseValid(lease)) return false to snapshot()
        queueList.removeAll { it.id == lease.track.id }
        failedList.removeAll { it.track.id == lease.track.id }
        if (downloadedList.none { it.track.id == lease.track.id }) {
            downloadedList.add(0, DownloadedTrack(lease.track, addedAt, bytes))
        }
        activeId = null
        activeToken = 0L
        activeCancelled = false
        return true to snapshot()
    }

    /** Etkin indirmeyi hata ile kapatır. İptal/silme olduysa hatalılara eklemez. */
    @Synchronized
    fun fail(lease: ActiveLease, kind: DownloadErrorKind, detail: String = ""): Pair<Boolean, Snapshot> {
        if (!isLeaseValid(lease)) return false to snapshot()
        queueList.removeAll { it.id == lease.track.id }
        failedList.removeAll { it.track.id == lease.track.id }
        failedList.add(0, FailedDownload(lease.track, kind, detail))
        activeId = null
        activeToken = 0L
        activeCancelled = false
        return true to snapshot()
    }

    /** Kuyruktan veya etkin indirmeden iptal eder. Etkin iş iptal edildiyse `true` döner. */
    @Synchronized
    fun cancel(id: String): Pair<Boolean, Snapshot> {
        val wasActive = activeId == id
        if (wasActive) {
            activeCancelled = true
            activeId = null
            activeToken = 0L
        }
        queueList.removeAll { it.id == id }
        failedList.removeAll { it.track.id == id }
        return wasActive to snapshot()
    }

    /** Tüm kuyruğu iptal eder (bildirimdeki "İptal" düğmesi). */
    @Synchronized
    fun cancelAll(): Pair<Boolean, Snapshot> {
        val wasActive = activeId != null
        if (wasActive) {
            activeCancelled = true
            activeId = null
            activeToken = 0L
        }
        queueList.clear()
        return wasActive to snapshot()
    }

    /** İndirilmiş kaydı ve varsa kuyruktaki/etkin işi siler. */
    @Synchronized
    fun remove(id: String): Pair<Boolean, Snapshot> {
        val wasActive = activeId == id
        if (wasActive) {
            activeCancelled = true
            activeId = null
            activeToken = 0L
        }
        downloadedList.removeAll { it.track.id == id }
        queueList.removeAll { it.id == id }
        failedList.removeAll { it.track.id == id }
        return wasActive to snapshot()
    }

    /** Geri al: silinen kaydı eklenme zamanına göre yerine koyar (dosyası geri taşınmış olmalı). */
    @Synchronized
    fun reinsert(entry: DownloadedTrack): Snapshot {
        if (downloadedList.none { it.track.id == entry.track.id }) {
            val at = downloadedList.indexOfFirst { it.addedAt < entry.addedAt }.let { if (it < 0) downloadedList.size else it }
            downloadedList.add(at, entry)
        }
        queueList.removeAll { it.id == entry.track.id }
        return snapshot()
    }

    /** Hatalı kaydı listeden kaldırır. */
    @Synchronized
    fun dismissFailed(id: String): Snapshot {
        failedList.removeAll { it.track.id == id }
        return snapshot()
    }

    /** Tüm indirmeleri, kuyruğu ve hataları temizler. */
    @Synchronized
    fun removeAll(): Pair<Boolean, Snapshot> {
        val wasActive = activeId != null
        epoch++
        activeCancelled = true
        activeId = null
        activeToken = 0L
        downloadedList.clear()
        queueList.clear()
        failedList.clear()
        return wasActive to snapshot()
    }

    @Synchronized
    fun isDownloaded(id: String): Boolean = downloadedList.any { it.track.id == id }

    @Synchronized
    fun downloadedEntry(id: String): DownloadedTrack? = downloadedList.firstOrNull { it.track.id == id }

    @Synchronized
    fun isQueued(id: String): Boolean = queueList.any { it.id == id }

    @Synchronized
    fun snapshot(): Snapshot = Snapshot(
        downloaded = downloadedList.toList(),
        queue = queueList.toList(),
        failed = failedList.toList(),
    )
}

// ---------------------------------------------------------------- saf JSON okuma/yazma (JVM testlerinde de çalışır)

internal object DownloadJson {
    fun encodeIndex(items: List<DownloadedTrack>): String = buildString {
        append('[')
        items.forEachIndexed { idx, d ->
            if (idx > 0) append(',')
            append('{')
            appendField("id", d.track.id, first = true)
            appendField("title", d.track.title)
            appendField("artist", d.track.artist)
            appendField("album", d.track.album)
            appendNumber("duration", d.track.duration.toDouble())
            appendField("thumb", d.track.thumb)
            appendLong("addedAt", d.addedAt)
            appendLong("bytes", d.bytes)
            append('}')
        }
        append(']')
    }

    fun decodeIndex(text: String): List<DownloadedTrack> {
        val arr = parseJsonArray(text) ?: return emptyList()
        return arr.mapNotNull { o ->
            val id = o.str("id").takeIf { it.isNotEmpty() } ?: return@mapNotNull null
            val bytes = o.long("bytes")
            if (bytes <= 0L) return@mapNotNull null
            DownloadedTrack(
                track = Track(
                    id = id,
                    title = o.str("title"),
                    artist = o.str("artist"),
                    album = o.str("album"),
                    duration = o.double("duration").toFloat(),
                    thumb = o.str("thumb"),
                ),
                addedAt = o.long("addedAt"),
                bytes = bytes,
            )
        }
    }

    fun encodeQueue(items: List<Track>): String = buildString {
        append('[')
        items.forEachIndexed { idx, t ->
            if (idx > 0) append(',')
            append('{')
            appendField("id", t.id, first = true)
            appendField("title", t.title)
            appendField("artist", t.artist)
            appendField("album", t.album)
            appendNumber("duration", t.duration.toDouble())
            appendField("thumb", t.thumb)
            append('}')
        }
        append(']')
    }

    fun decodeQueue(text: String): List<Track> {
        val arr = parseJsonArray(text) ?: return emptyList()
        return arr.mapNotNull { o ->
            val id = o.str("id").takeIf { it.isNotEmpty() } ?: return@mapNotNull null
            Track(
                id = id,
                title = o.str("title"),
                artist = o.str("artist"),
                album = o.str("album"),
                duration = o.double("duration").toFloat(),
                thumb = o.str("thumb"),
            )
        }
    }

    private fun StringBuilder.appendField(name: String, value: String, first: Boolean = false) {
        if (!first) append(',')
        appendQuoted(name)
        append(':')
        appendQuoted(value)
    }

    private fun StringBuilder.appendNumber(name: String, value: Double) {
        append(',')
        appendQuoted(name)
        append(':')
        val safe = if (value.isFinite()) value else 0.0
        append(String.format(Locale.ROOT, "%.3f", safe))
    }

    private fun StringBuilder.appendLong(name: String, value: Long) {
        append(',')
        appendQuoted(name)
        append(':')
        append(value)
    }

    private fun StringBuilder.appendQuoted(s: String) {
        append('"')
        for (ch in s) {
            when (ch) {
                '"' -> append("\\\"")
                '\\' -> append("\\\\")
                '\b' -> append("\\b")
                '\u000C' -> append("\\f")
                '\n' -> append("\\n")
                '\r' -> append("\\r")
                '\t' -> append("\\t")
                else -> if (ch.code < 0x20) {
                    append(String.format(Locale.ROOT, "\\u%04x", ch.code))
                } else {
                    append(ch)
                }
            }
        }
        append('"')
    }

    private fun Map<String, Any?>.str(key: String): String = this[key] as? String ?: ""

    private fun Map<String, Any?>.long(key: String): Long = when (val v = this[key]) {
        is Long -> v
        is Double -> v.toLong()
        else -> 0L
    }

    private fun Map<String, Any?>.double(key: String): Double = when (val v = this[key]) {
        is Double -> v
        is Long -> v.toDouble()
        else -> 0.0
    }

    @Suppress("UNCHECKED_CAST")
    private fun parseJsonArray(text: String): List<Map<String, Any?>>? {
        val p = Parser(text)
        p.skipWs()
        if (p.peek() != '[') return null
        val list = p.readArray() ?: return null
        return list.mapNotNull { it as? Map<String, Any?> }
    }

    private class Parser(private val s: String) {
        private var i = 0

        fun skipWs() {
            while (i < s.length && s[i] in " \t\r\n") i++
        }

        fun peek(): Char? = if (i < s.length) s[i] else null

        fun readValue(): Any? {
            skipWs()
            return when (peek()) {
                '{' -> readObject()
                '[' -> readArray()
                '"' -> readString()
                't' -> if (s.startsWith("true", i)) { i += 4; true } else null
                'f' -> if (s.startsWith("false", i)) { i += 5; false } else null
                'n' -> if (s.startsWith("null", i)) { i += 4; NULL_SENTINEL } else null
                '-', in '0'..'9' -> readNumber()
                else -> null
            }
        }

        fun readArray(): List<Any?>? {
            if (peek() != '[') return null
            i++
            val out = ArrayList<Any?>()
            skipWs()
            if (peek() == ']') {
                i++
                return out
            }
            while (true) {
                val v = readValue() ?: return null
                out.add(if (v === NULL_SENTINEL) null else v)
                skipWs()
                when (peek()) {
                    ',' -> i++
                    ']' -> {
                        i++
                        return out
                    }
                    else -> return null
                }
            }
        }

        private fun readObject(): Map<String, Any?>? {
            if (peek() != '{') return null
            i++
            val out = LinkedHashMap<String, Any?>()
            skipWs()
            if (peek() == '}') {
                i++
                return out
            }
            while (true) {
                skipWs()
                val key = readString() ?: return null
                skipWs()
                if (peek() != ':') return null
                i++
                val v = readValue() ?: return null
                out[key] = if (v === NULL_SENTINEL) null else v
                skipWs()
                when (peek()) {
                    ',' -> i++
                    '}' -> {
                        i++
                        return out
                    }
                    else -> return null
                }
            }
        }

        private fun readString(): String? {
            if (peek() != '"') return null
            i++
            val sb = StringBuilder()
            while (i < s.length) {
                val ch = s[i++]
                when (ch) {
                    '"' -> return sb.toString()
                    '\\' -> {
                        if (i >= s.length) return null
                        when (val esc = s[i++]) {
                            '"', '\\', '/' -> sb.append(esc)
                            'b' -> sb.append('\b')
                            'f' -> sb.append('\u000C')
                            'n' -> sb.append('\n')
                            'r' -> sb.append('\r')
                            't' -> sb.append('\t')
                            'u' -> {
                                if (i + 4 > s.length) return null
                                val code = s.substring(i, i + 4).toIntOrNull(16) ?: return null
                                i += 4
                                sb.append(code.toChar())
                            }
                            else -> return null
                        }
                    }
                    else -> sb.append(ch)
                }
            }
            return null
        }

        private fun readNumber(): Any? {
            val start = i
            if (peek() == '-') i++
            if (i >= s.length || s[i] !in '0'..'9') return null
            while (i < s.length && s[i] in '0'..'9') i++
            var isFloat = false
            if (i < s.length && s[i] == '.') {
                isFloat = true
                i++
                if (i >= s.length || s[i] !in '0'..'9') return null
                while (i < s.length && s[i] in '0'..'9') i++
            }
            if (i < s.length && (s[i] == 'e' || s[i] == 'E')) {
                isFloat = true
                i++
                if (i < s.length && (s[i] == '+' || s[i] == '-')) i++
                if (i >= s.length || s[i] !in '0'..'9') return null
                while (i < s.length && s[i] in '0'..'9') i++
            }
            val raw = s.substring(start, i)
            return if (isFloat) raw.toDoubleOrNull() else raw.toLongOrNull() ?: raw.toDoubleOrNull()
        }

        companion object {
            private val NULL_SENTINEL = Any()
        }
    }
}

/** Çalma tamponlanıyor ([sinceMs] > 0) ve indirme ona henüz [maxMs] kadar yol vermedi. */
internal fun shouldYieldToPlayback(sinceMs: Long, nowMs: Long, maxMs: Long): Boolean =
    sinceMs > 0L && nowMs - sinceMs < maxMs
