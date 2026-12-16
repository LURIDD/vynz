package space.vynz.app

import android.content.Context
import java.util.Locale
import space.vynz.ffi.Ytm

/** Rust çekirdeğine tek giriş noktası; arayüz ve çalma hizmeti aynı örneği paylaşır. */
object Core {
    @Volatile private var ytm: Ytm? = null

    fun ytm(context: Context): Ytm =
        ytm ?: synchronized(this) {
            ytm ?: run {
                val loc = AppLocale.effectiveLocale(context)
                val sysCountry = AppLocale.systemLocale().country
                AppPrefs.init(context)
                Ytm(
                    hl = AppPrefs.contentLang.ifEmpty { loc.language.ifEmpty { "en" } },
                    gl = loc.country.ifEmpty { sysCountry.ifEmpty { "US" } },
                    stateDir = context.applicationContext.filesDir.absolutePath,
                ).also { ytm = it }
            }
        }
}
