package space.vynz.app

import android.content.Context
import android.util.Log
import java.io.File
import java.time.DayOfWeek
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.temporal.TemporalAdjusters
import java.util.concurrent.Executors
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject
import space.vynz.ffi.Track

/** Bir dinleme: en az 30 sn çalınan parça ve başladığı an (epoch ms). */
data class Play(val track: Track, val at: Long)

/**
 * Yerel dinleme geçmişi (filesDir/history.json): dinlemeler ve gün gün dinleme süresi.
 * Geçmiş sayfası ve profil istatistikleri buradan okur; buluta gitmez.
 */
object History {
    private const val MAX_PLAYS = 3000
    private const val MAX_DAYS = 400
    private const val SAVE_EVERY_S = 30

    private var file: File? = null
    private val writer = Executors.newSingleThreadExecutor()
    private val _plays = MutableStateFlow<List<Play>>(emptyList())
    /** En yeni önce. */
    val plays: StateFlow<List<Play>> = _plays.asStateFlow()
    private val _seconds = MutableStateFlow<Map<String, Int>>(emptyMap())
    /** Gün ("2026-12-07") → dinlenen saniye. */
    val seconds: StateFlow<Map<String, Int>> = _seconds.asStateFlow()
    private var unsaved = 0

    @Synchronized
    fun init(context: Context) {
        if (file != null) return
        val f = File(context.applicationContext.filesDir, "history.json")
        file = f
        if (!f.exists()) return
        try {
            val o = JSONObject(f.readText())
            val a = o.optJSONArray("plays") ?: JSONArray()
            _plays.value = (0 until a.length()).mapNotNull { i ->
                val p = a.optJSONObject(i) ?: return@mapNotNull null
                val t = p.optJSONObject("track") ?: return@mapNotNull null
                Play(JSONArray().put(t).tracks().firstOrNull() ?: return@mapNotNull null, p.optLong("at"))
            }
            val d = o.optJSONObject("seconds") ?: JSONObject()
            _seconds.value = d.keys().asSequence().associateWith { d.optInt(it) }
        } catch (e: Exception) {
            Log.w("VynzHistory", "geçmiş okunamadı", e)
        }
    }

    /** Parça dinlenmiş sayılınca (30 sn) çağrılır. Dinleme yazıldıysa true. */
    @Synchronized
    fun add(t: Track, at: Long = System.currentTimeMillis()): Boolean {
        if (t.id.isEmpty()) return false
        // Aynı parça kendi süresi dolmadan yeniden sayılmaz: uygulama kapanıp şarkı kaldığı
        // yerden sürünce ikinci bir dinleme yazılıyordu.
        val last = _plays.value.firstOrNull()
        val span = (t.duration * 1000).toLong().coerceAtLeast(60_000L)
        if (last != null && last.track.id == t.id && at - last.at < span) return false
        _plays.value = (listOf(Play(t, at)) + _plays.value).take(MAX_PLAYS)
        save()
        return true
    }

    /** Çalarken saniyede bir çağrılır: bugünün dinleme süresi artar. */
    @Synchronized
    fun tick() {
        val day = LocalDate.now().toString()
        val m = _seconds.value.toMutableMap()
        m[day] = (m[day] ?: 0) + 1
        if (m.size > MAX_DAYS) m.keys.sorted().take(m.size - MAX_DAYS).forEach { m.remove(it) }
        _seconds.value = m
        if (++unsaved >= SAVE_EVERY_S) save()
    }

    @Synchronized
    fun flush() {
        if (unsaved > 0) save()
    }

    private fun save() {
        unsaved = 0
        val f = file ?: return
        val o = JSONObject()
            .put("plays", JSONArray().also { a -> _plays.value.forEach { a.put(JSONObject().put("track", listOf(it.track).json().getJSONObject(0)).put("at", it.at)) } })
            .put("seconds", JSONObject(_seconds.value as Map<*, *>))
        val text = o.toString()
        writer.execute { writeAtomic(f, text) }
    }
}

/** Profil istatistikleri (masaüstü stats.rs'in sade hâli). */
data class Stats(
    val weekSeconds: Int,
    val topTracks: List<Pair<Track, Int>>,
    val topArtists: List<Pair<String, Int>>,
    /** Bugüne (ya da dünden geriye) kesintisiz dinlenen gün sayısı. */
    val streak: Int,
)

fun stats(plays: List<Play>, seconds: Map<String, Int>, today: LocalDate = LocalDate.now()): Stats {
    val monday = today.with(TemporalAdjusters.previousOrSame(DayOfWeek.MONDAY))
    val week = seconds.filter { (d, _) -> runCatching { !LocalDate.parse(d).isBefore(monday) }.getOrDefault(false) }.values.sum()
    // Son 30 günün dinlemeleri.
    val zone = ZoneId.systemDefault()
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
    return Stats(week, tracks, artists, streak)
}
