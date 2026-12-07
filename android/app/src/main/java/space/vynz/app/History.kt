package space.vynz.app

import android.content.Context
import android.util.Log
import java.io.File
import java.time.DayOfWeek
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.temporal.TemporalAdjusters
import java.util.TimeZone
import java.util.UUID
import java.util.concurrent.Executors
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject
import space.vynz.ffi.Track

/** Bir dinleme: parça, başladığı an (epoch ms), dinlenen saniye ve bu cihazda mı dinlendiği. */
data class Play(val track: Track, val at: Long, val played: Float = 30f, val mine: Boolean = true)

/**
 * Dinleme geçmişi, masaüstü history.jsonl biçiminde (filesDir/history.jsonl): her satır
 * `{"ts","track","played"}`; telefonun yazdığı satırlarda ayrıca `device`. Satırlar Vynz Hesap
 * üzerinden masaüstüyle iki yönlü birleştirilir (core `listens::merge_history`). Masaüstünden
 * gelen satırlar ham metin olarak saklanır: yeniden yazılmadıkları için eşitlemede değişmiş
 * görünmezler. Gün gün dinleme süresi (yalnız bu cihaz) ayrı dosyadadır.
 */
object History {
    /** Yerelde tutulan en fazla satır. */
    const val MAX_LINES = 3000
    private const val MAX_DAYS = 400
    private const val SAVE_EVERY_S = 30

    /** Satır: ham metin ve okunmuş alanlar. `track` yalnız YouTube Music satırlarında dolu. */
    private class Entry(var raw: String, val ts: Long, val track: Track?, var played: Float, val device: String?)

    private var dir: File? = null
    private val writer = Executors.newSingleThreadExecutor()
    private val entries = ArrayList<Entry>()
    /** Bu oturumda yazılan, hâlâ çalan dinleme: süresi saniye saniye artar. */
    private var live: Entry? = null
    var deviceId: String = ""
        private set

    private val _plays = MutableStateFlow<List<Play>>(emptyList())
    /** Sayılan dinlemeler (30 sn ve üstü, bütün cihazlar), en yeni önce. */
    val plays: StateFlow<List<Play>> = _plays.asStateFlow()
    private val _seconds = MutableStateFlow<Map<String, Int>>(emptyMap())
    /** Gün ("2026-12-07") → bu cihazda dinlenen saniye. */
    val seconds: StateFlow<Map<String, Int>> = _seconds.asStateFlow()
    private val _monthly = MutableStateFlow("{}")
    /** Bütün cihazların aylık özetleri (core `StatsMonthly`, JSON), son eşitlemeden. */
    val monthly: StateFlow<String> = _monthly.asStateFlow()
    private var unsaved = 0
    private var dirtyLines = false

    @Synchronized
    fun init(context: Context) {
        if (dir != null) return
        val d = context.applicationContext.filesDir
        dir = d
        deviceId = File(d, "history-device").let { f ->
            f.takeIf { it.exists() }?.readText()?.trim()?.takeIf { it.isNotEmpty() }
                ?: ("android-" + UUID.randomUUID().toString().take(8)).also { writeAtomic(f, it) }
        }
        try {
            val lines = File(d, "history.jsonl")
            if (lines.exists()) {
                lines.readLines().filter { it.isNotBlank() }.mapNotNullTo(entries) { parse(it) }
            } else {
                migrate(File(d, "history.json"))
            }
            File(d, "history-seconds.json").takeIf { it.exists() }?.let { f ->
                val o = JSONObject(f.readText())
                _seconds.value = o.keys().asSequence().associateWith { o.optInt(it) }
            }
            File(d, "stats-monthly.json").takeIf { it.exists() }?.let { _monthly.value = it.readText() }
        } catch (e: Exception) {
            Log.w("VynzHistory", "geçmiş okunamadı", e)
        }
        publish()
    }

    /** Eski biçim (history.json: plays + seconds) bir kez yeni dosyalara taşınır. */
    private fun migrate(old: File) {
        if (!old.exists()) return
        val o = JSONObject(old.readText())
        val a = o.optJSONArray("plays") ?: JSONArray()
        val list = (0 until a.length()).mapNotNull { i ->
            val p = a.optJSONObject(i) ?: return@mapNotNull null
            val t = JSONArray().put(p.optJSONObject("track") ?: return@mapNotNull null).tracks().firstOrNull() ?: return@mapNotNull null
            line(t, p.optLong("at") / 1000, 30f)
        }
        // Eski kayıt en yeni önce; satırlar eskiden yeniye.
        list.asReversed().mapNotNullTo(entries) { parse(it.toString()) }
        o.optJSONObject("seconds")?.let { s -> _seconds.value = s.keys().asSequence().associateWith { s.optInt(it) } }
        dirtyLines = true
        unsaved = 1
        save()
        old.delete()
    }

    private fun parse(raw: String): Entry? = try {
        val o = JSONObject(raw)
        val t = o.optJSONObject("track")
        val track = if (t != null && t.optString("source") == "Ytm") JSONArray().put(t).tracks().firstOrNull() else null
        Entry(raw, o.optLong("ts"), track, o.optDouble("played", 0.0).toFloat(), o.optString("device").takeIf { it.isNotEmpty() })
    } catch (e: Exception) {
        null
    }

    private fun line(t: Track, ts: Long, played: Float): JSONObject = JSONObject()
        .put("ts", ts)
        .put(
            "track",
            JSONObject()
                .put("source", "Ytm").put("id", t.id).put("title", t.title).put("artist", t.artist)
                .put("album", t.album).put("duration", t.duration.toDouble()).put("thumb", t.thumb).put("url", JSONObject.NULL),
        )
        .put("played", played.toDouble())
        .put("device", deviceId)

    private fun publish() {
        _plays.value = entries.asReversed().mapNotNull { e ->
            val t = e.track ?: return@mapNotNull null
            if (e.played < COUNT_AFTER_S) null else Play(t, e.ts * 1000, e.played, e.device == deviceId)
        }
    }

    /**
     * Parça dinlenmiş sayılınca (30 sn) çağrılır; `startedAt`: dinlemenin başladığı an (ms).
     * Dinleme yazıldıysa true.
     */
    @Synchronized
    fun add(t: Track, startedAt: Long = System.currentTimeMillis()): Boolean {
        if (t.id.isEmpty()) return false
        // Aynı parça kendi süresi dolmadan yeniden sayılmaz: uygulama kapanıp şarkı kaldığı
        // yerden sürünce ikinci bir dinleme yazılıyordu.
        val last = entries.lastOrNull { it.device == deviceId }
        val span = (t.duration * 1000).toLong().coerceAtLeast(60_000L)
        if (last != null && last.track?.id == t.id && startedAt - last.ts * 1000 < span) {
            live = last
            return false
        }
        val e = parse(line(t, startedAt / 1000, COUNT_AFTER_S).toString()) ?: return false
        entries.add(e)
        while (entries.size > MAX_LINES) entries.removeAt(0)
        live = e
        dirtyLines = true
        publish()
        save()
        return true
    }

    /** Çalarken saniyede bir çağrılır: bugünün süresi ve çalan dinlemenin `played` değeri artar. */
    @Synchronized
    fun tick(id: String?) {
        val day = LocalDate.now().toString()
        val m = _seconds.value.toMutableMap()
        m[day] = (m[day] ?: 0) + 1
        if (m.size > MAX_DAYS) m.keys.sorted().take(m.size - MAX_DAYS).forEach { m.remove(it) }
        _seconds.value = m
        live?.let { e ->
            if (e.track?.id == id) {
                e.played += 1f
                dirtyLines = true
            } else {
                live = null
            }
        }
        if (++unsaved >= SAVE_EVERY_S) save()
    }

    @Synchronized
    fun flush() {
        if (unsaved > 0 || dirtyLines) save()
    }

    /** Eşitlemeye giden satırlar (eskiden yeniye). */
    @Synchronized
    fun lines(): List<String> {
        refreshLive()
        return entries.map { it.raw }
    }

    /** Bulutla birleşmiş geçmiş ve aylık özetler. Çalan dinleme yerel hâliyle kalır. */
    @Synchronized
    fun replaceFromSync(lines: List<String>, monthly: String) {
        refreshLive()
        val cur = live
        val merged = lines.takeLast(MAX_LINES).mapNotNull { raw ->
            val e = parse(raw) ?: return@mapNotNull null
            if (cur != null && e.ts == cur.ts && e.device == cur.device && e.track?.id == cur.track?.id) cur else e
        }
        entries.clear()
        entries.addAll(merged)
        _monthly.value = monthly
        dirtyLines = true
        publish()
        save()
    }

    /** Çalan dinlemenin artan süresini satırına yazar. */
    private fun refreshLive() {
        val e = live ?: return
        val o = JSONObject(e.raw)
        if (o.optDouble("played", 0.0).toFloat() != e.played) {
            e.raw = o.put("played", e.played.toDouble()).toString()
        }
    }

    private fun save() {
        unsaved = 0
        val d = dir ?: return
        val seconds = JSONObject(_seconds.value as Map<*, *>).toString()
        val monthly = _monthly.value
        val lines = if (dirtyLines) {
            refreshLive()
            dirtyLines = false
            entries.joinToString("\n", postfix = "\n") { it.raw }
        } else {
            null
        }
        if (lines != null) publish()
        writer.execute {
            writeAtomic(File(d, "history-seconds.json"), seconds)
            writeAtomic(File(d, "stats-monthly.json"), monthly)
            if (lines != null) writeAtomic(File(d, "history.jsonl"), lines)
        }
    }

    /** Yerel saat farkı (saniye): aylık özet ayları yerel saate göre bölünür. */
    fun utcOffset(): Long = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000L

    /** İstatistiğe giren en kısa dinleme (masaüstü kısa atlamaları da yazar). */
    const val COUNT_AFTER_S = 30f
}

/** Profil istatistikleri (masaüstü stats.rs'in sade hâli). */
data class Stats(
    /** Bu hafta dinlenen saniye: bu cihazın sayacı + öteki cihazların dinlemeleri. */
    val weekSeconds: Int,
    val topTracks: List<Pair<Track, Int>>,
    val topArtists: List<Pair<String, Int>>,
    /** Bugüne (ya da dünden geriye) kesintisiz dinlenen gün sayısı. */
    val streak: Int,
    /** Bütün cihazlarda, eşitlenmiş aylık özetlerden toplam saniye (yoksa null). */
    val allTimeSeconds: Long?,
)

fun stats(plays: List<Play>, seconds: Map<String, Int>, monthly: String = "{}", today: LocalDate = LocalDate.now()): Stats {
    val zone = ZoneId.systemDefault()
    val monday = today.with(TemporalAdjusters.previousOrSame(DayOfWeek.MONDAY))
    val weekStart = monday.atStartOfDay(zone).toInstant().toEpochMilli()
    val own = seconds.filter { (d, _) -> runCatching { !LocalDate.parse(d).isBefore(monday) }.getOrDefault(false) }.values.sum()
    val others = plays.filter { !it.mine && it.at >= weekStart }.sumOf { it.played.toDouble() }.toInt()
    // Son 30 günün dinlemeleri (bütün cihazlar).
    val since = today.minusDays(29).atStartOfDay(zone).toInstant().toEpochMilli()
    val recent = plays.filter { it.at >= since }
    val tracks = recent.groupBy { it.track.id }.map { (_, ps) -> ps.first().track to ps.size }.sortedByDescending { it.second }.take(5)
    val artists = recent
        .flatMap { p -> p.track.artist.split(",", " & ", " ve ").map(String::trim).filter(String::isNotEmpty).take(1) }
        .groupingBy { it }.eachCount().entries.sortedByDescending { it.value }.take(5).map { it.key to it.value }
    val days = plays.map { Instant.ofEpochMilli(it.at).atZone(zone).toLocalDate() }.toHashSet() +
        seconds.filterValues { it >= 30 }.keys.mapNotNull { runCatching { LocalDate.parse(it) }.getOrNull() }
    var d = if (today in days) today else today.minusDays(1)
    var streak = 0
    while (d in days) {
        streak++
        d = d.minusDays(1)
    }
    val all = runCatching {
        val o = JSONObject(monthly)
        var sum = 0L
        o.keys().forEach { dev -> o.getJSONObject(dev).let { ms -> ms.keys().forEach { m -> sum += ms.getJSONObject(m).optLong("secs") } } }
        // Tek cihazın özeti "tüm cihazlar" değildir (masaüstü özet yazmaya başlayınca görünür).
        sum.takeIf { o.length() > 1 }
    }.getOrNull()
    return Stats(own + others, tracks, artists, streak, all)
}
