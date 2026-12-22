package space.vynz.app

import android.content.Context
import android.content.SharedPreferences
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject
import space.vynz.ffi.Card

/** Takip edilen sanatçılar (masaüstündeki follows.json ile aynı alanlar: kind, key, title, thumb). */
object Follows {
    private var prefs: SharedPreferences? = null
    private val _list = MutableStateFlow<List<Card>>(emptyList())
    val list: StateFlow<List<Card>> = _list.asStateFlow()

    fun init(context: Context) {
        if (prefs != null) return
        val p = context.applicationContext.getSharedPreferences("follows", Context.MODE_PRIVATE)
        prefs = p
        _list.value = runCatching {
            val a = JSONArray(p.getString("list", "[]"))
            (0 until a.length()).mapNotNull { i ->
                a.optJSONObject(i)?.let { o -> Card("artist", o.optString("key"), o.optString("title"), "", o.optString("thumb")) }
            }.filter { it.key.isNotEmpty() }
        }.getOrDefault(emptyList())
    }

    fun isFollowed(key: String) = _list.value.any { it.key == key }

    /** Ekler ya da çıkarır; dönüş: artık takip ediliyor mu. */
    fun toggle(card: Card): Boolean {
        val on = !isFollowed(card.key)
        _list.value = if (on) listOf(Card("artist", card.key, card.title, "", card.thumb)) + _list.value
        else _list.value.filterNot { it.key == card.key }
        save()
        return on
    }

    private fun save() {
        val a = JSONArray()
        _list.value.forEach { a.put(JSONObject().put("kind", "artist").put("key", it.key).put("title", it.title).put("thumb", it.thumb)) }
        prefs?.edit()?.putString("list", a.toString())?.apply()
    }
}
