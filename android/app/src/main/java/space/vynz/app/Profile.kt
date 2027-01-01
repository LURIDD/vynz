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
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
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
    /** Anonim günlük kurulum sayacı (varsayılan açık, masaüstüyle aynı). */
    var anonPing by mutableStateOf(true)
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
        anonPing = p.getBoolean("anon_ping", true)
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

    fun updateAnonPing(on: Boolean) {
        anonPing = on
        prefs?.edit()?.putBoolean("anon_ping", on)?.apply()
    }

    /** Çeviri hedefi: ayar ya da etkin uygulama/sistem dili. */
    fun translationTarget(context: Context): String =
        translateTo.ifEmpty { AppLocale.effectiveLocale(context).language.ifEmpty { "en" } }
}

/** İçerik ve söz çevirisi için seçilebilir diller: kod → kendi adıyla. */
private val CONTENT_LANGS = listOf("tr" to "Türkçe", "en" to "English", "pt" to "Português", "de" to "Deutsch", "fr" to "Français", "es" to "Español", "ja" to "日本語", "ko" to "한국어")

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
        val initial = name?.trim()?.firstOrNull()?.uppercase(LocalLocale.current.platformLocale)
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
    val historyLabel = stringResource(R.string.home_history)
    val profileLabel = stringResource(R.string.home_profile)
    Row(Modifier.fillMaxWidth().padding(start = 18.dp, end = 12.dp, top = 6.dp, bottom = 2.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(painterResource(R.drawable.ic_logo), contentDescription = null, tint = VynzColors.Text, modifier = Modifier.size(22.dp))
        Spacer(Modifier.width(8.dp))
        Text("vynz", fontFamily = VynzFonts.Display, fontWeight = FontWeight.Bold, fontSize = 20.sp, letterSpacing = (-0.6).sp)
        Spacer(Modifier.weight(1f))
        CircleIcon(R.drawable.ic_history, historyLabel, size = 40.dp, iconSize = 19.dp, tint = VynzColors.Text) {
            actions.open(Card("history", "", historyLabel, "", ""))
        }
        Spacer(Modifier.width(8.dp))
        Box(Modifier.size(48.dp).clip(CircleShape).clickable(role = Role.Button, onClickLabel = profileLabel) { actions.open(Card("profile", "", profileLabel, "", "")) }, contentAlignment = Alignment.Center) {
            Avatar(name, 36.dp)
        }
    }
}

@Composable
private fun PageHeader(title: String, pad: PaddingValues, onBack: () -> Unit, action: (@Composable () -> Unit)? = null) {
    Row(Modifier.fillMaxWidth().padding(top = pad.calculateTopPadding()).padding(start = 6.dp, end = 8.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        CircleIcon(R.drawable.ic_back, stringResource(R.string.action_back), size = 40.dp, tint = VynzColors.Text, onClick = onBack)
        Spacer(Modifier.width(6.dp))
        Text(title, style = MaterialTheme.typography.headlineSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        action?.invoke()
    }
}

/** Gün başlığı: Bugün, Dün, ya da yerel tarih biçimi. */
private fun dayLabel(context: Context, d: LocalDate, today: LocalDate): String = when (d) {
    today -> context.getString(R.string.day_today)
    today.minusDays(1) -> context.getString(R.string.day_yesterday)
    else -> {
        val pattern = context.getString(if (d.year == today.year) R.string.date_pattern_same_year else R.string.date_pattern_other_year)
        d.format(DateTimeFormatter.ofPattern(pattern, AppLocale.effectiveLocale(context)))
    }
}

/** Geçmiş: son dinlenenler, günlere göre. */
@Composable
fun HistoryScreen(list: LazyListState, actions: Actions, pad: PaddingValues, onBack: () -> Unit) {
    val context = LocalContext.current
    val plays by History.plays.collectAsState()
    val zone = ZoneId.systemDefault()
    val today = LocalDate.now()
    val days = remember(plays) { plays.groupBy { Instant.ofEpochMilli(it.at).atZone(zone).toLocalDate() }.toList() }
    val time = remember { DateTimeFormatter.ofPattern("HH:mm") }
    LazyColumn(state = list, contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()), modifier = Modifier.fillMaxSize()) {
        item { PageHeader(stringResource(R.string.home_history), pad, onBack) }
        if (plays.isEmpty()) item { Hint(stringResource(R.string.history_empty_hint)) }
        days.forEach { (day, ps) ->
            item(key = "d$day") { SectionTitle(dayLabel(context, day, today)) }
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

private fun duration(context: Context, s: Int): String {
    val h = s / 3600
    val m = (s % 3600) / 60
    return when {
        h > 0 -> context.getString(R.string.duration_hours_minutes, h, m)
        else -> context.getString(R.string.duration_minutes, m)
    }
}

/** Profil: istatistik, bağlantılar, ayarlar, hakkında. */
@Composable
fun ProfileScreen(list: LazyListState, actions: Actions, pad: PaddingValues, onYtmLogin: () -> Unit, onBack: () -> Unit) {
    val context = LocalContext.current
    val name = profileName()
    val plays by History.plays.collectAsState()
    val seconds by History.seconds.collectAsState()
    val monthly by History.monthly.collectAsState()
    val st = remember(plays, seconds, monthly) { stats(plays, seconds, monthly) }
    val settingsLabel = stringResource(R.string.settings_title)
    LazyColumn(state = list, contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()), modifier = Modifier.fillMaxSize()) {
        item {
            PageHeader(stringResource(R.string.home_profile), pad, onBack) {
                CircleIcon(R.drawable.ic_settings, settingsLabel, size = 40.dp, tint = VynzColors.Text) { actions.open(Card("settings", "", settingsLabel, "", "")) }
            }
        }
        item {
            Column(Modifier.fillMaxWidth().padding(vertical = 12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Avatar(name, 88.dp)
                Spacer(Modifier.height(12.dp))
                Text(name ?: stringResource(R.string.app_name), style = MaterialTheme.typography.headlineSmall)
                if (name == null) Text(stringResource(R.string.profile_signin_hint), fontSize = 13.sp, color = VynzColors.TextMuted)
            }
        }
        item { SectionTitle(stringResource(R.string.profile_listening)) }
        item {
            Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                StatTile(stringResource(R.string.profile_this_week), duration(context, st.weekSeconds), Modifier.weight(1f))
                StatTile(stringResource(R.string.profile_streak), pluralStringResource(R.plurals.day_count, st.streak, st.streak), Modifier.weight(1f))
            }
        }
        st.allTimeSeconds?.let { all ->
            item {
                Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 10.dp)) {
                    StatTile(stringResource(R.string.profile_all_devices), duration(context, all.coerceAtMost(Int.MAX_VALUE.toLong()).toInt()), Modifier.weight(1f))
                }
            }
        }
        if (st.topTracks.isNotEmpty()) {
            item { SectionTitle(stringResource(R.string.profile_top_tracks)) { Text(stringResource(R.string.profile_last_30_days), fontSize = 12.sp, color = VynzColors.TextMuted, modifier = Modifier.padding(end = 8.dp)) } }
            val tracks = st.topTracks.map { it.first }
            itemsIndexed(st.topTracks, key = { _, (t, _) -> "tt" + t.id }) { i, (t, n) ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) {
                        TrackRow(t.copy(duration = 0f), playing = t.id == actions.currentId(), index = i + 1, onLongClick = { actions.menu(t, null) }) { actions.play(tracks, i, false) }
                    }
                    Text(pluralStringResource(R.plurals.times_count, n, n), fontSize = 12.sp, color = VynzColors.TextMuted, modifier = Modifier.padding(end = 18.dp))
                }
            }
        }
        if (st.topArtists.isNotEmpty()) {
            item { SectionTitle(stringResource(R.string.profile_top_artists)) }
            itemsIndexed(st.topArtists, key = { _, (a, _) -> "ta$a" }) { i, (a, n) ->
                Row(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("${i + 1}", fontFamily = VynzFonts.Mono, fontSize = 13.sp, color = VynzColors.TextMuted, modifier = Modifier.width(24.dp))
                    Text(a, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    Text(pluralStringResource(R.plurals.play_count, n, n), fontSize = 12.sp, color = VynzColors.TextMuted)
                }
            }
        }
        item { SectionTitle(stringResource(R.string.profile_connections)) }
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
    val appLang by AppLocale.tag.collectAsState()
    val update by UpdateChecker.available.collectAsState()
    val updateStage by UpdateInstaller.stage.collectAsState()
    val totalDisliked = disTracks.size + disArtists.size
    val systemLabel = stringResource(R.string.lang_system)
    val appLangOptions = remember(systemLabel) { listOf("" to systemLabel) + AppLocale.SUPPORTED }
    val contentLangOptions = remember(systemLabel) { listOf("" to systemLabel) + CONTENT_LANGS }
    val dislikesTitle = stringResource(R.string.settings_dislikes)
    LazyColumn(state = list, contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()), modifier = Modifier.fillMaxSize()) {
        item { PageHeader(stringResource(R.string.settings_title), pad, onBack) }
        item { SectionTitle(stringResource(R.string.settings_playback)) }
        item {
            SettingChoice(
                stringResource(R.string.settings_audio_quality),
                listOf(false to stringResource(R.string.settings_quality_high), true to stringResource(R.string.settings_quality_data_saver)),
                AppPrefs.dataSaver,
            ) { AppPrefs.updateDataSaver(it) }
        }
        item { SectionTitle(stringResource(R.string.settings_lyrics)) }
        item {
            SettingChoice(
                stringResource(R.string.settings_offset_buttons),
                listOf(true to stringResource(R.string.action_on), false to stringResource(R.string.action_off)),
                AppPrefs.lyricOffsetButtons,
                note = stringResource(R.string.settings_offset_buttons_note),
            ) { AppPrefs.updateLyricOffsetButtons(it) }
        }
        item { SectionTitle(stringResource(R.string.settings_recommendations)) }
        item {
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button) { actions.open(Card("dislikes", "", dislikesTitle, "", "")) }
                    .padding(horizontal = 16.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(painterResource(R.drawable.ic_ban), contentDescription = null, tint = VynzColors.TextSecondary, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text(dislikesTitle, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                    Text(
                        if (totalDisliked == 0) stringResource(R.string.settings_dislikes_empty)
                        else stringResource(
                            R.string.settings_dislikes_summary,
                            pluralStringResource(R.plurals.song_count, disTracks.size, disTracks.size),
                            pluralStringResource(R.plurals.artist_count, disArtists.size, disArtists.size),
                        ),
                        fontSize = 12.sp,
                        color = VynzColors.TextMuted,
                    )
                }
            }
        }
        item { SectionTitle(stringResource(R.string.settings_storage)) }
        item { CacheRow(context) }
        item { DownloadsWifiSetting() }
        item { DownloadsClearRow(context) }
        item { SectionTitle(stringResource(R.string.settings_language)) }
        item {
            SettingChoice(stringResource(R.string.settings_app_language), appLangOptions, appLang) { AppLocale.set(context, it) }
        }
        item {
            SettingChoice(
                stringResource(R.string.settings_content_language),
                contentLangOptions,
                AppPrefs.contentLang,
                note = stringResource(R.string.settings_content_language_note),
            ) { AppPrefs.updateContentLang(it) }
        }
        item { SettingChoice(stringResource(R.string.settings_translate_language), contentLangOptions, AppPrefs.translateTo) { AppPrefs.updateTranslateTo(it) } }
        item { SectionTitle(stringResource(R.string.settings_privacy)) }
        item {
            SettingChoice(
                stringResource(R.string.settings_anon_ping),
                listOf(true to stringResource(R.string.action_on), false to stringResource(R.string.action_off)),
                AppPrefs.anonPing,
                note = stringResource(R.string.settings_anon_ping_note),
            ) { AppPrefs.updateAnonPing(it) }
        }
        item { SectionTitle(stringResource(R.string.settings_about)) }
        if (BuildConfig.UPDATE_CHECK) {
            update?.let { u ->
                item {
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clickable(enabled = updateAction(context, u, updateStage) != null, role = Role.Button) { UpdateInstaller.act(context, u) }
                            .padding(horizontal = 16.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(painterResource(R.drawable.ic_info), contentDescription = null, tint = LocalAccent.current.color, modifier = Modifier.size(20.dp))
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text(
                                updateTitle(context, u, updateStage),
                                fontSize = 16.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            updateNote(context, u, updateStage)?.let { note ->
                                Text(
                                    note,
                                    fontSize = 12.sp,
                                    color = VynzColors.TextMuted,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }
                }
            }
        }
        item { About(context) }
    }
}

/** Önerilmeyen şarkılar ve sanatçılar: tek dokunuşla geri alma. */
@Composable
fun DislikesScreen(list: LazyListState, pad: PaddingValues, onBack: () -> Unit) {
    val disTracks by Dislikes.tracks.collectAsState()
    val disArtists by Dislikes.artists.collectAsState()
    val undoLabel = stringResource(R.string.action_undo)
    LazyColumn(state = list, contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()), modifier = Modifier.fillMaxSize()) {
        item { PageHeader(stringResource(R.string.settings_dislikes), pad, onBack) }
        if (disTracks.isEmpty() && disArtists.isEmpty()) {
            item { Hint(stringResource(R.string.dislikes_empty_hint)) }
        }
        if (disArtists.isNotEmpty()) {
            item { SectionTitle(stringResource(R.string.dislikes_artists)) }
            items(disArtists, key = { "da-$it" }) { artist ->
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(artist, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    Spacer(Modifier.width(10.dp))
                    SmallPill(R.drawable.ic_close, undoLabel) { Dislikes.undislikeArtist(artist) }
                }
            }
        }
        if (disTracks.isNotEmpty()) {
            item { SectionTitle(stringResource(R.string.search_songs)) }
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
                    SmallPill(R.drawable.ic_close, undoLabel) { Dislikes.undislikeTrack(t.id) }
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
        Text(value, fontFamily = VynzFonts.Display, fontSize = 24.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(top = 4.dp))
    }
}

/** Başlık ve seçenek hapları. */
@Composable
private fun <T> SettingChoice(title: String, options: List<Pair<T, String>>, selected: T, note: String? = null, onSelect: (T) -> Unit) {
    val accent = LocalAccent.current.color
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
        Text(title, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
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
    var confirm by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { size = withContext(Dispatchers.IO) { SingletonImageLoader.get(context).diskCache?.size ?: 0L } }
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(stringResource(R.string.settings_cache), fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
            Text(
                if (size < 0) stringResource(R.string.settings_cache_calculating)
                else String.format(AppLocale.effectiveLocale(context), stringResource(R.string.settings_cache_covers), size / 1_048_576.0),
                fontSize = 12.sp,
                color = VynzColors.TextMuted,
            )
        }
        SmallPill(R.drawable.ic_trash, stringResource(R.string.action_clear)) { confirm = true }
    }
    if (confirm) {
        ConfirmDangerDialog(
            title = stringResource(R.string.settings_cache_clear_title),
            body = stringResource(R.string.settings_cache_clear_body),
            confirmLabel = stringResource(R.string.action_clear),
            onDismiss = { confirm = false },
        ) {
            scope.launch {
                withContext(Dispatchers.IO) {
                    val loader = SingletonImageLoader.get(context)
                    loader.diskCache?.clear()
                    loader.memoryCache?.clear()
                }
                size = 0L
                android.widget.Toast.makeText(context, context.getString(R.string.settings_cache_cleared_toast), android.widget.Toast.LENGTH_SHORT).show()
            }
        }
    }
}

/** Yalnız Wi-Fi'de indir ayarı (varsayılan açık). */
@Composable
private fun DownloadsWifiSetting() {
    val wifiOnly by Downloads.wifiOnly.collectAsState()
    SettingChoice(
        title = stringResource(R.string.settings_downloads_wifi_only),
        options = listOf(true to stringResource(R.string.action_on), false to stringResource(R.string.action_off)),
        selected = wifiOnly,
        note = stringResource(R.string.settings_downloads_wifi_only_note),
    ) { Downloads.setWifiOnly(it) }
}

/** İndirilen şarkıların toplam boyutu ve onaylı toplu silme. */
@Composable
private fun DownloadsClearRow(context: Context) {
    val downloaded by Downloads.downloaded.collectAsState()
    val totalBytes by Downloads.totalBytes.collectAsState()
    var confirm by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(stringResource(R.string.settings_downloads_clear), fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
            Text(
                if (downloaded.isEmpty()) stringResource(R.string.settings_downloads_empty)
                else "${pluralStringResource(R.plurals.song_count, downloaded.size, downloaded.size)} · ${formatBytes(context, totalBytes)}",
                fontSize = 12.sp,
                color = VynzColors.TextMuted,
            )
        }
        if (downloaded.isNotEmpty()) {
            SmallPill(R.drawable.ic_trash, stringResource(R.string.action_delete)) { confirm = true }
        }
    }
    if (confirm) {
        ConfirmDangerDialog(
            title = stringResource(R.string.settings_downloads_clear_title),
            body = stringResource(R.string.settings_downloads_clear_body, formatBytes(context, totalBytes)),
            confirmLabel = stringResource(R.string.action_delete),
            onDismiss = { confirm = false },
        ) { Downloads.removeAll() }
    }
}

@Composable
private fun About(context: Context) {
    val version = remember {
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull().orEmpty()
    }
    val licenses = listOf(
        "Jetpack Compose, Media3, AndroidX" to "Apache 2.0",
        "Coil" to "Apache 2.0",
        "UniFFI" to "MPL 2.0",
        stringResource(R.string.license_lucide) to "ISC",
        "Plus Jakarta Sans, Manrope, Newsreader, JetBrains Mono" to "OFL 1.1",
        stringResource(R.string.license_lrclib) to stringResource(R.string.license_community_data),
    )
    Column(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 6.dp)) {
        Text("${stringResource(R.string.app_name)} $version", fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(8.dp))
        Text(stringResource(R.string.settings_licenses), fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.TextSecondary)
        licenses.forEach { (what, license) ->
            Row(Modifier.padding(top = 4.dp)) {
                Text(what, fontSize = 13.sp, color = VynzColors.TextSecondary, modifier = Modifier.weight(1f))
                Text(license, fontSize = 12.sp, color = VynzColors.TextMuted)
            }
        }
    }
}
