package space.vynz.app

import android.app.Activity
import android.app.LocaleManager
import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import android.os.Build
import android.os.LocaleList
import java.util.Locale
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Uygulama dili yönetimi:
 * - Android 13+ (API 33+): sistem `LocaleManager` ile senkronize çalışır (`localeConfig`).
 * - Android 8–12 (API 26–32): `SharedPreferences` + `createConfigurationContext` ile uygulanır.
 * Dil değişince `PlaybackService` kesilmez; servis metinleri `localizedContext` ile güncel dilde okunur.
 */
object AppLocale {
    private const val PREFS = "app"
    private const val KEY = "app_lang"

    /** Desteklenen uygulama dilleri: BCP-47 etiketi → kendi dilindeki adı (Sistem ayrı eklenir). */
    val SUPPORTED: List<Pair<String, String>> = listOf(
        "tr" to "Türkçe",
        "en" to "English",
        "pt-BR" to "Português (Brasil)",
        "de" to "Deutsch",
        "es" to "Español",
        "fr" to "Français",
    )

    private val _tag = MutableStateFlow("")
    /** Seçili dil etiketi ("" sistem). */
    val tag: StateFlow<String> = _tag.asStateFlow()

    /** Kayıtlı ya da sistem ayarındaki uygulama dilini okur ve akışı günceller. */
    fun init(context: Context) {
        _tag.value = readTag(context)
    }

    /** Android 13+ sistem ayarından yapılan dil değişikliğini yansıtır. */
    fun syncFromSystem(context: Context) {
        val current = readTag(context)
        if (_tag.value != current) _tag.value = current
    }

    fun readTag(context: Context): String {
        if (Build.VERSION.SDK_INT >= 33) {
            val lm = context.getSystemService(LocaleManager::class.java)
            val locales = lm?.applicationLocales
            if (locales != null && !locales.isEmpty) {
                return normalizeTag(locales[0].toLanguageTag())
            }
            return ""
        }
        val raw = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY, "").orEmpty()
        return normalizeTag(raw)
    }

    /** Uygulama dilini değiştirir; anında uygular ve kalıcı kılar. */
    fun set(context: Context, rawTag: String) {
        val tag = normalizeTag(rawTag)
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit().putString(KEY, tag).apply()
        _tag.value = tag
        if (Build.VERSION.SDK_INT >= 33) {
            val lm = context.getSystemService(LocaleManager::class.java)
            lm?.applicationLocales = if (tag.isEmpty()) LocaleList.getEmptyLocaleList() else LocaleList.forLanguageTags(tag)
        } else {
            val locale = if (tag.isEmpty()) systemLocale() else Locale.forLanguageTag(tag)
            Locale.setDefault(locale)
            (context as? Activity)?.recreate()
        }
    }

    /** `attachBaseContext` içinde çağrılır (API 26–32 için konfigürasyon sarmalayıcısı). */
    fun wrap(base: Context): Context {
        if (Build.VERSION.SDK_INT >= 33) return base
        val tag = readTag(base)
        val locale = if (tag.isEmpty()) systemLocale() else Locale.forLanguageTag(tag)
        Locale.setDefault(locale)
        val cfg = Configuration(base.resources.configuration)
        cfg.setLocale(locale)
        cfg.setLayoutDirection(locale)
        return base.createConfigurationContext(cfg)
    }

    /** Servis ve Compose dışı bağlamlar için güncel dilde kaynak okuyan Context. */
    fun localizedContext(context: Context): Context {
        if (Build.VERSION.SDK_INT >= 33) return context
        val tag = readTag(context)
        val locale = if (tag.isEmpty()) systemLocale() else Locale.forLanguageTag(tag)
        val cfg = Configuration(context.resources.configuration)
        cfg.setLocale(locale)
        cfg.setLayoutDirection(locale)
        return context.createConfigurationContext(cfg)
    }

    /** Etkin Locale: uygulama dili seçiliyse o, değilse sistem dili. */
    fun effectiveLocale(context: Context): Locale {
        val tag = readTag(context)
        return if (tag.isEmpty()) systemLocale() else Locale.forLanguageTag(tag)
    }

    /** Sistem dili (uygulama override'ından etkilenmez). */
    fun systemLocale(): Locale = Resources.getSystem().configuration.locales[0] ?: Locale.getDefault()

    internal fun normalizeTag(raw: String): String {
        val t = raw.trim().replace('_', '-')
        if (t.isEmpty()) return ""
        val lower = t.lowercase(Locale.ROOT)
        return when {
            lower == "tr" || lower.startsWith("tr-") -> "tr"
            lower == "en" || lower.startsWith("en-") -> "en"
            lower == "pt" || lower.startsWith("pt-") -> "pt-BR"
            lower == "de" || lower.startsWith("de-") -> "de"
            lower == "es" || lower.startsWith("es-") -> "es"
            lower == "fr" || lower.startsWith("fr-") -> "fr"
            else -> ""
        }
    }
}

/**
 * `core/src/recommend.rs` sabit Türkçe raf başlıklarını arayüz diline çevirir.
 * Ham başlık kod içi eşleştirmelerde korunur; yalnız ekranda gösterilirken çevrilir.
 */
fun localizeShelfTitle(context: Context, raw: String): String = when {
    raw == "Senin için karışım" -> context.getString(R.string.shelf_your_mix)
    raw == "Bugün için karışım" -> context.getString(R.string.shelf_todays_mix)
    raw == "Kaldığın yerden" -> context.getString(R.string.shelf_pick_up)
    raw == "Yeni keşifler" -> context.getString(R.string.shelf_new_discoveries)
    raw == "En çok dinlediklerin" -> context.getString(R.string.shelf_most_played)
    raw == "Beğendiklerin" -> context.getString(R.string.shelf_your_likes)
    raw.endsWith(" ve benzerleri") -> {
        val artist = raw.removeSuffix(" ve benzerleri")
        context.getString(R.string.shelf_artist_similar, artist)
    }
    else -> raw
}
