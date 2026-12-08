package space.vynz.app

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.SingletonImageLoader
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import space.vynz.ffi.Card
import space.vynz.ffi.Track
import space.vynz.ffi.setDataSaver

/** Uygulama ayarları (profil sayfası). */
object AppPrefs {
    private var prefs: SharedPreferences? = null
    /** Veri tasarrufu: düşük bit hızlı ses. */
    var dataSaver by mutableStateOf(false)
        private set
    /** YouTube Music içerik dili ("" sistem). Çekirdek açılırken uygulanır. */
    var contentLang by mutableStateOf("")
        private set
    /** Söz çevirisi hedef dili ("" sistem). */
    var translateTo by mutableStateOf("")
        private set
    /** Söz ekranında ±0,5 sn kaydırma düğmelerini her zaman göster (varsayılan kapalı). */
    var lyricOffsetButtons by mutableStateOf(false)
        private set

    @Synchronized
    fun init(context: Context) {
        if (prefs != null) return
        val p = context.applicationContext.getSharedPreferences("app", Context.MODE_PRIVATE)
        prefs = p
        dataSaver = p.getBoolean("data_saver", false)
        contentLang = p.getString("content_lang", "").orEmpty()
        translateTo = p.getString("translate_to", "").orEmpty()
        lyricOffsetButtons = p.getBoolean("lyric_offset_buttons", false)
        setDataSaver(dataSaver)
    }

    fun updateDataSaver(on: Boolean) {
        dataSaver = on
        setDataSaver(on)
        prefs?.edit()?.putBoolean("data_saver", on)?.apply()
    }

    fun updateContentLang(lang: String) {
        contentLang = lang
        prefs?.edit()?.putString("content_lang", lang)?.apply()
    }

    fun updateTranslateTo(lang: String) {
        translateTo = lang
        prefs?.edit()?.putString("translate_to", lang)?.apply()
    }

    fun updateLyricOffsetButtons(on: Boolean) {
        lyricOffsetButtons = on
        prefs?.edit()?.putBoolean("lyric_offset_buttons", on)?.apply()
    }

    /** Çeviri hedefi: ayar ya da sistem dili. */
    fun translationTarget(): String = translateTo.ifEmpty { Locale.getDefault().language.ifEmpty { "tr" } }
}

/** Seçilebilir diller: kod → ad. */
private val LANGS = listOf("" to "Sistem", "tr" to "Türkçe", "en" to "English", "de" to "Deutsch", "fr" to "Français", "es" to "Español", "ja" to "日本語", "ko" to "한국어")

/** Profil adı: Vynz Hesap adı, yoksa YouTube Music hesap adı. */
@Composable
fun profileName(): String? {
    val cloud by Cloud.account.collectAsState()
    val ytm by YtmAccount.name.collectAsState()
    return cloud?.name?.takeIf { it.isNotBlank() } ?: ytm?.takeIf { it.isNotBlank() }
}

/** Yuvarlak profil resmi: adın baş harfi, vurgu renginde geçiş; ad yoksa kişi simgesi. */
@Composable
fun Avatar(name: String?, size: Dp, modifier: Modifier = Modifier) {
    val accent = LocalAccent.current
    Box(
        modifier
            .size(size)
            .clip(CircleShape)
            .background(Brush.linearGradient(listOf(accent.color, accent.dark)))
            .border(1.dp, Color(0x29FFFFFF), CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        val initial = name?.trim()?.firstOrNull()?.uppercase(Locale.forLanguageTag("tr"))
        if (initial != null) {
            Text(initial, fontFamily = VynzFonts.Display, fontWeight = FontWeight.Bold, fontSize = (size.value * 0.42f).sp, color = Color.White)
        } else {
            Icon(painterResource(R.drawable.ic_user), contentDescription = null, tint = Color.White, modifier = Modifier.size(size * 0.5f))
        }
    }
}

/** Ana sayfa üst çubuğu: logo; sağda Geçmiş ve profil. */
@Composable
fun HomeTopBar(actions: Actions) {
    val name = profileName()
    Row(Modifier.fillMaxWidth().padding(start = 18.dp, end = 12.dp, top = 6.dp, bottom = 2.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(painterResource(R.drawable.ic_logo), contentDescription = null, tint = VynzColors.Text, modifier = Modifier.size(22.dp))
        Spacer(Modifier.width(8.dp))
        Text("vynz", fontFamily = VynzFonts.Display, fontWeight = FontWeight.Bold, fontSize = 20.sp, letterSpacing = (-0.6).sp)
        Spacer(Modifier.weight(1f))
        CircleIcon(R.drawable.ic_history, "Geçmiş", size = 40.dp, iconSize = 19.dp, tint = VynzColors.Text) {
            actions.open(Card("history", "", "Geçmiş", "", ""))
        }
        Spacer(Modifier.width(8.dp))
        Box(Modifier.size(44.dp).clip(CircleShape).clickable(role = Role.Button, onClickLabel = "Profil") { actions.open(Card("profile", "", "Profil", "", "")) }, contentAlignment = Alignment.Center) {
            Avatar(name, 36.dp)
        }
    }
}

@Composable
private fun PageHeader(title: String, pad: PaddingValues, onBack: () -> Unit, action: (@Composable () -> Unit)? = null) {
    Row(Modifier.fillMaxWidth().padding(top = pad.calculateTopPadding()).padding(start = 6.dp, end = 8.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        CircleIcon(R.drawable.ic_back, "Geri", size = 40.dp, tint = VynzColors.Text, onClick = onBack)
        Spacer(Modifier.width(6.dp))
        Text(title, style = MaterialTheme.typography.headlineSmall, modifier = Modifier.weight(1f))
        action?.invoke()
    }
}

/** Gün başlığı: Bugün, Dün, ya da "7 Aralık Pazartesi". */
private fun dayLabel(d: LocalDate, today: LocalDate): String = when (d) {
    today -> "Bugün"
    today.minusDays(1) -> "Dün"
    else -> d.format(DateTimeFormatter.ofPattern(if (d.year == today.year) "d MMMM EEEE" else "d MMMM yyyy", Locale.forLanguageTag("tr")))
}

/** Geçmiş: son dinlenenler, günlere göre. */
@Composable
fun HistoryScreen(list: LazyListState, actions: Actions, pad: PaddingValues, onBack: () -> Unit) {
    val plays by History.plays.collectAsState()
    val zone = ZoneId.systemDefault()
    val today = LocalDate.now()
    val days = remember(plays) { plays.groupBy { Instant.ofEpochMilli(it.at).atZone(zone).toLocalDate() }.toList() }
    val time = remember { DateTimeFormatter.ofPattern("HH:mm") }
    LazyColumn(state = list, contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()), modifier = Modifier.fillMaxSize()) {
        item { PageHeader("Geçmiş", pad, onBack) }
        if (plays.isEmpty()) item { Hint("Henüz bir şey dinlemedin. En az 30 saniye çalınan şarkılar burada görünür.") }
        days.forEach { (day, ps) ->
            item(key = "d$day") { SectionTitle(dayLabel(day, today)) }
            val tracks = ps.map { it.track }
            itemsIndexed(ps, key = { i, p -> "p${p.at}-$i" }) { i, p ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) {
                        TrackRow(p.track.copy(duration = 0f), playing = p.track.id == actions.currentId(), onLongClick = { actions.menu(p.track, null) }) {
                            actions.play(tracks, i, false)
                        }
                    }
                    Text(Instant.ofEpochMilli(p.at).atZone(zone).format(time), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = VynzColors.TextMuted, modifier = Modifier.padding(end = 18.dp))
                }
            }
        }
    }
}

private fun duration(s: Int): String {
    val h = s / 3600
    val m = (s % 3600) / 60
    return when {
        h > 0 -> "$h sa $m dk"
        else -> "$m dk"
    }
}

/** Profil: istatistik, bağlantılar, ayarlar, hakkında. */
@Composable
fun ProfileScreen(list: LazyListState, actions: Actions, pad: PaddingValues, onYtmLogin: () -> Unit, onBack: () -> Unit) {
    val name = profileName()
    val plays by History.plays.collectAsState()
    val seconds by History.seconds.collectAsState()
    val monthly by History.monthly.collectAsState()
    val st = remember(plays, seconds, monthly) { stats(plays, seconds, monthly) }
        LazyColumn(state = list, contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()), modifier = Modifier.fillMaxSize()) {
        item {
            PageHeader("Profil", pad, onBack) {
                CircleIcon(R.drawable.ic_settings, "Ayarlar", size = 40.dp, tint = VynzColors.Text) { actions.open(Card("settings", "", "Ayarlar", "", "")) }
            }
        }
        item {
            Column(Modifier.fillMaxWidth().padding(vertical = 12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Avatar(name, 88.dp)
                Spacer(Modifier.height(12.dp))
                Text(name ?: "Vynz", style = MaterialTheme.typography.headlineSmall)
                if (name == null) Text("Giriş yapınca adın burada görünür", fontSize = 13.sp, color = VynzColors.TextMuted)
            }
        }
        item { SectionTitle("Dinleme") }
        item {
            Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                StatTile("Bu hafta", duration(st.weekSeconds), Modifier.weight(1f))
                StatTile("Dinleme serisi", "${st.streak} gün", Modifier.weight(1f))
            }
        }
        st.allTimeSeconds?.let { all ->
            item {
                Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 10.dp)) {
                    StatTile("Tüm cihazlar, toplam", duration(all.coerceAtMost(Int.MAX_VALUE.toLong()).toInt()), Modifier.weight(1f))
                }
            }
        }
        if (st.topTracks.isNotEmpty()) {
            item { SectionTitle("En çok dinlenen şarkılar") { Text("Son 30 gün", fontSize = 12.sp, color = VynzColors.TextMuted, modifier = Modifier.padding(end = 8.dp)) } }
            val tracks = st.topTracks.map { it.first }
            itemsIndexed(st.topTracks, key = { _, (t, _) -> "tt" + t.id }) { i, (t, n) ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) {
                        TrackRow(t.copy(duration = 0f), playing = t.id == actions.currentId(), index = i + 1, onLongClick = { actions.menu(t, null) }) { actions.play(tracks, i, false) }
                    }
                    Text("$n kez", fontSize = 12.sp, color = VynzColors.TextMuted, modifier = Modifier.padding(end = 18.dp))
                }
            }
        }
        if (st.topArtists.isNotEmpty()) {
            item { SectionTitle("En çok dinlenen sanatçılar") }
            itemsIndexed(st.topArtists, key = { _, (a, _) -> "ta$a" }) { i, (a, n) ->
                Row(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("${i + 1}", fontFamily = VynzFonts.Mono, fontSize = 13.sp, color = VynzColors.TextMuted, modifier = Modifier.width(24.dp))
                    Text(a, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    Text("$n dinleme", fontSize = 12.sp, color = VynzColors.TextMuted)
                }
            }
        }
        item { SectionTitle("Bağlantılar") }
        item { AccountCard() }
        item { YtmCard(actions, onYtmLogin) }
    }
}

/** Ayarlar: ses kalitesi, öneriler, önbellek, diller ve Hakkında (profilin sağ üstündeki dişliden). */
@Composable
fun SettingsScreen(list: LazyListState, actions: Actions, pad: PaddingValues, onBack: () -> Unit) {
    val context = LocalContext.current
    val disTracks by Dislikes.tracks.collectAsState()
    val disArtists by Dislikes.artists.collectAsState()
    val totalDisliked = disTracks.size + disArtists.size
    LazyColumn(state = list, contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()), modifier = Modifier.fillMaxSize()) {
        item { PageHeader("Ayarlar", pad, onBack) }
        item { SectionTitle("Çalma") }
        item {
            SettingChoice("Ses kalitesi", listOf(false to "Yüksek", true to "Veri tasarrufu"), AppPrefs.dataSaver) { AppPrefs.updateDataSaver(it) }
        }
        item { SectionTitle("Sözler") }
        item {
            SettingChoice(
                "Kaydırma düğmeleri",
                listOf(true to "Açık", false to "Kapalı"),
                AppPrefs.lyricOffsetButtons,
                note = "Söz ekranında sözleri 0,5 sn ileri/geri kaydıran düğmeleri gösterir. Kayma sıfırdan farklıysa kapalıyken de görünür.",
            ) { AppPrefs.updateLyricOffsetButtons(it) }
        }
        item { SectionTitle("Öneriler") }
        item {
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button) { actions.open(Card("dislikes", "", "Önerilmeyenler", "", "")) }
                    .padding(horizontal = 16.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(painterResource(R.drawable.ic_ban), contentDescription = null, tint = VynzColors.TextSecondary, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text("Önerilmeyenler", fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                    Text(
                        if (totalDisliked == 0) "Önerilmeyen şarkı ya da sanatçı yok"
                        else "${disTracks.size} şarkı, ${disArtists.size} sanatçı",
                        fontSize = 12.sp,
                        color = VynzColors.TextMuted,
                    )
                }
            }
        }
        item { SectionTitle("Depolama") }
        item { CacheRow(context) }
        item { SectionTitle("Dil") }
        item {
            SettingChoice("İçerik dili", LANGS, AppPrefs.contentLang, note = "YouTube Music önerileri ve başlıkları; uygulama yeniden açılınca geçerli olur.") { AppPrefs.updateContentLang(it) }
        }
        item { SettingChoice("Söz çevirisi dili", LANGS, AppPrefs.translateTo) { AppPrefs.updateTranslateTo(it) } }
        item { SectionTitle("Hakkında") }
        item { About(context) }
    }
}

/** Önerilmeyen şarkılar ve sanatçılar: tek dokunuşla geri alma. */
@Composable
fun DislikesScreen(list: LazyListState, pad: PaddingValues, onBack: () -> Unit) {
    val disTracks by Dislikes.tracks.collectAsState()
    val disArtists by Dislikes.artists.collectAsState()
    LazyColumn(state = list, contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()), modifier = Modifier.fillMaxSize()) {
        item { PageHeader("Önerilmeyenler", pad, onBack) }
        if (disTracks.isEmpty() && disArtists.isEmpty()) {
            item { Hint("Önerilmeyen şarkı ya da sanatçı yok. Bir şarkının menüsünden \"Bunu önerme\" ya da \"Bu sanatçıyı önerme\" seçebilirsin.") }
        }
        if (disArtists.isNotEmpty()) {
            item { SectionTitle("Sanatçılar") }
            items(disArtists, key = { "da-$it" }) { artist ->
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(artist, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    Spacer(Modifier.width(10.dp))
                    SmallPill(R.drawable.ic_close, "Geri al") { Dislikes.undislikeArtist(artist) }
                }
            }
        }
        if (disTracks.isNotEmpty()) {
            item { SectionTitle("Şarkılar") }
            items(disTracks, key = { "dt-${it.id}" }) { t ->
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Cover(t.thumb, 44.dp, shape = RoundedCornerShape(8.dp))
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(t.title, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        if (t.artist.isNotEmpty()) Text(t.artist, fontSize = 12.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    Spacer(Modifier.width(10.dp))
                    SmallPill(R.drawable.ic_close, "Geri al") { Dislikes.undislikeTrack(t.id) }
                }
            }
        }
    }
}

@Composable
private fun StatTile(label: String, value: String, modifier: Modifier) {
    val shape = RoundedCornerShape(16.dp)
    Column(modifier.clip(shape).background(VynzColors.Surface1).border(1.dp, VynzColors.Border, shape).padding(14.dp)) {
        Text(label, fontSize = 12.sp, color = VynzColors.TextMuted)
        Text(value, fontFamily = VynzFonts.Display, fontSize = 22.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(top = 4.dp))
    }
}

/** Başlık ve seçenek hapları. */
@Composable
private fun <T> SettingChoice(title: String, options: List<Pair<T, String>>, selected: T, note: String? = null, onSelect: (T) -> Unit) {
    val accent = LocalAccent.current.color
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
        Text(title, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        if (note != null) Text(note, fontSize = 12.sp, color = VynzColors.TextMuted, modifier = Modifier.padding(top = 2.dp))
        androidx.compose.foundation.lazy.LazyRow(Modifier.padding(top = 8.dp).keepHorizontal(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(options, key = { it.second }) { (v, label) ->
                val on = v == selected
                val shape = RoundedCornerShape(999.dp)
                Text(
                    label,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = if (on) VynzColors.Text else VynzColors.TextSecondary,
                    modifier = Modifier
                        .clip(shape)
                        .background(if (on) accent.copy(alpha = 0.22f) else Color(0x0FFFFFFF))
                        .border(1.dp, if (on) accent.copy(alpha = 0.5f) else Color(0x17FFFFFF), shape)
                        .clickable(role = Role.RadioButton) { onSelect(v) }
                        .padding(horizontal = 14.dp, vertical = 8.dp),
                )
            }
        }
    }
}

/** Kapak önbelleği boyutu ve temizleme. Ses akışları önbelleğe alınmaz. */
@Composable
private fun CacheRow(context: Context) {
    val scope = rememberCoroutineScope()
    var size by remember { mutableLongStateOf(-1L) }
    LaunchedEffect(Unit) { size = withContext(Dispatchers.IO) { SingletonImageLoader.get(context).diskCache?.size ?: 0L } }
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text("Önbellek", fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            Text(
                if (size < 0) "Hesaplanıyor…" else String.format(Locale.getDefault(), "Kapaklar: %.1f MB", size / 1_048_576.0),
                fontSize = 12.sp,
                color = VynzColors.TextMuted,
            )
        }
        SmallPill(R.drawable.ic_trash, "Temizle") {
            scope.launch {
                withContext(Dispatchers.IO) {
                    val loader = SingletonImageLoader.get(context)
                    loader.diskCache?.clear()
                    loader.memoryCache?.clear()
                }
                size = 0L
            }
        }
    }
}

@Composable
private fun About(context: Context) {
    val version = remember {
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull().orEmpty()
    }
    Column(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 6.dp)) {
        Text("Vynz $version", fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(8.dp))
        Text("Lisanslar", fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.TextSecondary)
        LICENSES.forEach { (what, license) ->
            Row(Modifier.padding(top = 4.dp)) {
                Text(what, fontSize = 13.sp, color = VynzColors.TextSecondary, modifier = Modifier.weight(1f))
                Text(license, fontSize = 12.sp, color = VynzColors.TextMuted)
            }
        }
    }
}

private val LICENSES = listOf(
    "Jetpack Compose, Media3, AndroidX" to "Apache 2.0",
    "Coil" to "Apache 2.0",
    "UniFFI" to "MPL 2.0",
    "Lucide simgeleri" to "ISC",
    "Plus Jakarta Sans, Manrope, Newsreader, JetBrains Mono" to "OFL 1.1",
    "Şarkı sözleri: LRCLIB" to "Topluluk verisi",
)
