package space.vynz.app

import android.content.Context
import android.content.Intent

/** Masaüstündeki paylaşım bağlantılarıyla aynı biçim (src/share.rs). */
object ShareLinks {
    private const val BASE = "https://vynz.space"

    fun track(id: String) = "$BASE/t/$id"

    /** Albüm ya da liste; sanatçının paylaşım sayfası yok. */
    fun collection(kind: String, key: String): String? = when (kind) {
        "album" -> "$BASE/a/$key"
        "playlist" -> "$BASE/p/$key"
        else -> null
    }
}

fun Context.shareText(text: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    startActivity(Intent.createChooser(send, null))
}
