package space.vynz.app

import android.content.Context
import java.util.Locale
import space.vynz.ffi.Ytm

/** Rust çekirdeğine tek giriş noktası; arayüz ve çalma hizmeti aynı örneği paylaşır. */
object Core {
    @Volatile private var ytm: Ytm? = null
    /** Çekirdeğin YouTube Music'ten istediği içerik dili (hl); raf adları bu dilde gelir. */
    @Volatile var contentLanguage: String = ""
        private set

    /** İçerik metinleri (raf adları vb.) için büyük/küçük harf dönüşümünde kullanılacak yerel ayar. */
    fun contentLocale(): Locale = Locale.forLanguageTag(contentLanguage.ifEmpty { "en" })

    fun ytm(context: Context): Ytm =
        ytm ?: synchronized(this) {
            ytm ?: run {
                val loc = AppLocale.effectiveLocale(context)
                val sysCountry = AppLocale.systemLocale().country
                AppPrefs.init(context)
                val hl = AppPrefs.contentLang.ifEmpty { loc.language.ifEmpty { "en" } }
                contentLanguage = hl
                Ytm(
                    hl = hl,
                    gl = loc.country.ifEmpty { sysCountry.ifEmpty { "US" } },
                    stateDir = context.applicationContext.filesDir.absolutePath,
                ).also { ytm = it }
            }
        }
}
