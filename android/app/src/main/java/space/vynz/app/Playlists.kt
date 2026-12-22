package space.vynz.app

import android.content.Context
import android.util.Base64
import android.util.Log
import java.io.File
import java.util.concurrent.Executors
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject
import space.vynz.ffi.Track

/** Kayıtlı liste. `tracks` yalnız telefonda çalınabilenler (YouTube Music); `raw` masaüstü biçimi. */
data class SavedList(
    val name: String,
    val origin: String,
    val image: String,
    val hidden: Boolean,
    val tracks: List<Track>,
    /** Telefonda çalınamayan (SoundCloud vb.) şarkı sayısı. */
    val skipped: Int,
    val raw: JSONObject,
) {
    /** Kaynak etiketi (masaüstündeki rozet). */
    val source: String
        get() {
            val o = origin.lowercase()
            return when {
                "spotify" in o -> "Spotify"
                "youtube" in o || o.startsWith("ytm:") -> "YouTube Music"
                "soundcloud" in o -> "SoundCloud"
                else -> "Vynz"
            }
        }
}

/**
 * Kayıtlı listeler: masaüstü library.json biçiminde (filesDir/playlists.json), Vynz Hesap ile
 * iki yönlü eşitlenir. Sabitleme ve sıra yalnız bu telefona aittir (buluta gitmez).
 */
object Playlists {
    private var file: File? = null
    private var coverDir: File? = null
    private var prefs: android.content.SharedPreferences? = null
    private val writer = Executors.newSingleThreadExecutor()
    private var raw = JSONArray()

    private val _lists = MutableStateFlow<List<SavedList>>(emptyList())
    val lists: StateFlow<List<SavedList>> = _lists.asStateFlow()
    private val _pinned = MutableStateFlow<Set<String>>(emptySet())
    val pinned: StateFlow<Set<String>> = _pinned.asStateFlow()
    private val _order = MutableStateFlow<List<String>>(emptyList())
    /** Kullanıcının taşıdığı listelerin sırası (adlar). */
    val order: StateFlow<List<String>> = _order.asStateFlow()
    /** Yerel değişiklik olunca artar: bulut eşitlemesi tetiklenir. */
    private val _edits = MutableStateFlow(0)
    val edits: StateFlow<Int> = _edits.asStateFlow()

    @Synchronized
    fun init(context: Context) {
        if (file != null) return
        val dir = context.applicationContext.filesDir
        file = File(dir, "playlists.json")
        coverDir = File(dir, "playlist-covers").apply { mkdirs() }
        prefs = context.getSharedPreferences("playlists", Context.MODE_PRIVATE)
        _pinned.value = prefs!!.getStringSet("pinned", emptySet())!!.toSet()
        _order.value = runCatching {
            prefs!!.getString("order", null)?.let { s ->
                JSONArray(s).let { a -> (0 until a.length()).map { a.getString(it) } }
            }.orEmpty()
        }.getOrDefault(emptyList())
        try {
            if (file!!.exists()) raw = JSONArray(file!!.readText())
        } catch (e: Exception) {
            Log.w("VynzLists", "listeler okunamadı", e)
        }
        publish()
    }

    fun json(): String = synchronized(this) { raw.toString() }

    fun cover(image: String): File? = image.takeIf { it.isNotEmpty() }?.let { File(coverDir, it) }?.takeIf { it.exists() }

    /** Eşitlemenin birleştirdiği listeler ve kapakları. */
    @Synchronized
    fun replaceFromCloud(json: String, covers: Map<String, String>) {
        raw = JSONArray(json)
        covers.forEach { (name, b64) ->
            if (name.contains('/') || name.contains('\\') || name.contains("..")) return@forEach
            runCatching {
                val bytes = Base64.decode(b64, Base64.DEFAULT)
                val f = File(coverDir, name)
                if (!f.exists() || !f.readBytes().contentEquals(bytes)) {
                    writeAtomicBytes(f, bytes)
                }
            }
        }
        save(edited = false)
    }

    fun exists(name: String) = _lists.value.any { it.name.equals(name.trim(), ignoreCase = true) }

    /**
     * Beğendiklerim'in her dildeki adı: kullanıcı listesine verilirse Kitaplık'ta iki aynı adlı
     * kart oluşuyordu. Karşılaştırma büyük/küçük harf ve baş/son boşluk duyarsız.
     */
    private val RESERVED = listOf("Liked Songs", "Beğendiklerim", "Lieblingstitel", "Tus Me gusta", "Titres aimés", "Curtidas")

    fun isReserved(name: String): Boolean {
        val n = name.trim()
        return RESERVED.any { it.equals(n, ignoreCase = true) }
    }

    @Synchronized
    fun create(name: String, first: Track? = null): Boolean {
        val n = name.trim()
        if (n.isEmpty() || exists(n) || isReserved(n)) return false
        val o = JSONObject().put("name", n).put("origin", "").put("tracks", JSONArray().also { a -> first?.let { a.put(it.desktopJson()) } })
        raw.put(o)
        save()
        return true
    }

    /** Kaynak anahtarı: masaüstü `library::origin_key` ile aynı (ytm:/yt: öneki fark etmez). */
    private fun originKey(o: String) = o.trim().removePrefix("ytm:").removePrefix("yt:")

    fun savedName(origin: String): String? {
        val k = originKey(origin)
        if (k.isEmpty()) return null
        return _lists.value.firstOrNull { originKey(it.origin) == k }?.name
    }

    /**
     * YouTube Music albümünü ya da listesini Kitaplık'a kaydeder (masaüstündeki "Kitaplık'a kaydet").
     * Aynı kaynaktan kayıt varsa şarkıları güncellenir. Dönüş: true yeni, false güncellendi.
     */
    @Synchronized
    fun saveCollection(name: String, origin: String, tracks: List<Track>): Boolean {
        val k = originKey(origin)
        val arr = JSONArray().also { a -> tracks.forEach { a.put(it.desktopJson()) } }
        for (i in 0 until raw.length()) {
            val o = raw.optJSONObject(i) ?: continue
            if (k.isNotEmpty() && originKey(o.optString("origin")) == k) {
                o.put("tracks", arr)
                save()
                return false
            }
        }
        var n = name.trim().ifEmpty { "YouTube Music" }
        if (exists(n) || isReserved(n)) {
            var i = 2
            while (exists("$n ($i)")) i++
            n = "$n ($i)"
        }
        raw.put(JSONObject().put("name", n).put("origin", "ytm:$k").put("tracks", arr))
        save()
        return true
    }

    @Synchronized
    fun delete(name: String) {
        val a = JSONArray()
        for (i in 0 until raw.length()) raw.optJSONObject(i)?.let { if (it.optString("name") != name) a.put(it) }
        raw = a
        setPinned(name, false)
        _order.value = _order.value - name
        saveOrder()
        save()
    }

    /** Liste adını değiştirir. Aynı ad (büyük/küçük harf duyarsız) başka listede varsa false. */
    @Synchronized
    fun rename(oldName: String, newName: String): Boolean {
        val n = newName.trim()
        if (n.isEmpty() || isReserved(n)) return false
        if (_lists.value.any { it.name != oldName && it.name.equals(n, ignoreCase = true) }) return false
        val o = find(oldName) ?: return false
        if (oldName == n) return true
        o.put("name", n)
        if (oldName in _pinned.value) {
            _pinned.value = _pinned.value - oldName + n
            prefs?.edit()?.putStringSet("pinned", _pinned.value)?.apply()
        }
        if (oldName in _order.value) {
            _order.value = _order.value.map { if (it == oldName) n else it }
            saveOrder()
        }
        save()
        return true
    }

    fun contains(name: String, id: String) = _lists.value.firstOrNull { it.name == name }?.tracks?.any { it.id == id } == true

    /** Listeye ekler; zaten varsa false. */
    @Synchronized
    fun add(name: String, t: Track): Boolean {
        val o = find(name) ?: return false
        val tracks = o.optJSONArray("tracks") ?: JSONArray().also { o.put("tracks", it) }
        for (i in 0 until tracks.length()) if (tracks.optJSONObject(i)?.isYtm(t.id) == true) return false
        tracks.put(t.desktopJson())
        save()
        return true
    }

    /** Şarkının listedeki sırası; yoksa -1 (geri alma için). */
    @Synchronized
    fun indexOf(name: String, id: String): Int {
        val tracks = find(name)?.optJSONArray("tracks") ?: return -1
        for (i in 0 until tracks.length()) if (tracks.optJSONObject(i)?.isYtm(id) == true) return i
        return -1
    }

    /** Geri al: çıkarılan şarkıyı eski sırasına koyar. */
    @Synchronized
    fun insert(name: String, t: Track, index: Int): Boolean {
        val o = find(name) ?: return false
        val old = o.optJSONArray("tracks") ?: JSONArray()
        for (i in 0 until old.length()) if (old.optJSONObject(i)?.isYtm(t.id) == true) return false
        val at = index.coerceIn(0, old.length())
        val a = JSONArray()
        for (i in 0 until old.length()) {
            if (i == at) a.put(t.desktopJson())
            a.put(old.opt(i))
        }
        if (at == old.length()) a.put(t.desktopJson())
        o.put("tracks", a)
        save()
        return true
    }

    @Synchronized
    fun remove(name: String, id: String) {
        val o = find(name) ?: return
        val old = o.optJSONArray("tracks") ?: return
        val a = JSONArray()
        for (i in 0 until old.length()) old.optJSONObject(i)?.let { if (!it.isYtm(id)) a.put(it) }
        o.put("tracks", a)
        save()
    }

    fun setPinned(name: String, on: Boolean) {
        _pinned.value = if (on) _pinned.value + name else _pinned.value - name
        prefs?.edit()?.putStringSet("pinned", _pinned.value)?.apply()
    }

    /** Listeyi görünen sırada `delta` kadar kaydırır (sabitler kendi aralarında). */
    fun move(name: String, delta: Int, visible: List<String>) {
        val list = visible.toMutableList()
        val i = list.indexOf(name).takeIf { it >= 0 } ?: return
        val j = (i + delta).coerceIn(0, list.lastIndex)
        list.removeAt(i)
        list.add(j, name)
        _order.value = list
        saveOrder()
    }

    /** Görünen sıra: sabitlenenler önce; sonra kullanıcının sırası; yeni gelenler sonda. */
    fun arranged(lists: List<SavedList>, pinned: Set<String>, order: List<String>): List<SavedList> {
        val rank = order.withIndex().associate { (i, n) -> n to i }
        val base = lists.withIndex().sortedBy { (i, l) -> rank[l.name] ?: (order.size + i) }.map { it.value }
        return base.filter { it.name in pinned } + base.filter { it.name !in pinned }
    }

    private fun saveOrder() {
        prefs?.edit()?.putString("order", JSONArray(_order.value).toString())?.apply()
    }

    private fun find(name: String): JSONObject? {
        for (i in 0 until raw.length()) raw.optJSONObject(i)?.let { if (it.optString("name") == name) return it }
        return null
    }

    private fun JSONObject.isYtm(id: String) = optString("source", "Ytm") == "Ytm" && optString("id") == id

    private fun save(edited: Boolean = true) {
        publish()
        val f = file ?: return
        val text = raw.toString()
        writer.execute { writeAtomic(f, text) }
        if (edited) _edits.value++
    }

    private fun publish() {
        _lists.value = (0 until raw.length()).mapNotNull { i ->
            val o = raw.optJSONObject(i) ?: return@mapNotNull null
            val all = o.optJSONArray("tracks") ?: JSONArray()
            val ytm = JSONArray()
            for (k in 0 until all.length()) all.optJSONObject(k)?.let { if (it.optString("source", "Ytm") == "Ytm") ytm.put(it) }
            SavedList(
                name = o.optString("name"),
                origin = o.optString("origin"),
                image = o.optString("image"),
                hidden = o.optBoolean("hidden"),
                tracks = ytm.tracks(),
                skipped = all.length() - ytm.length(),
                raw = o,
            )
        }
    }
}

/** Masaüstü TrackInfo biçimi (library.json, likes.json). */
fun Track.desktopJson(): JSONObject = JSONObject()
    .put("source", "Ytm").put("id", id).put("title", title).put("artist", artist)
    .put("album", album).put("duration", duration.toDouble()).put("thumb", thumb).put("url", JSONObject.NULL)
