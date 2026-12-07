package space.vynz.app

import android.content.Context
import android.content.SharedPreferences
import android.widget.Toast
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import java.util.Locale
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import space.vynz.ffi.Lyrics
import space.vynz.ffi.Track
import space.vynz.ffi.lyrics as fetchLyrics
import space.vynz.ffi.translate as translateLines

/** Söz yazı stilleri (Atmosfer sözler tasarımı). */
enum class LyricStyle(val label: String) {
    Modern("Modern"),
    Serif("Editoryal"),
    Center("Ortalı odak"),
}

/** Kalıcı küçük arayüz tercihleri. */
object UiPrefs {
    private lateinit var prefs: SharedPreferences
    var lyricStyle by mutableStateOf(LyricStyle.Modern)
        private set
    var translate by mutableStateOf(false)
        private set

    fun init(context: Context) {
        if (::prefs.isInitialized) return
        prefs = context.getSharedPreferences("ui", Context.MODE_PRIVATE)
        lyricStyle = runCatching { LyricStyle.valueOf(prefs.getString("lyric_style", null) ?: "") }.getOrDefault(LyricStyle.Modern)
        translate = prefs.getBoolean("lyric_translate", false)
    }

    fun setStyle(s: LyricStyle) {
        lyricStyle = s
        prefs.edit().putString("lyric_style", s.name).apply()
    }

    fun toggleTranslate(on: Boolean) {
        translate = on
        prefs.edit().putBoolean("lyric_translate", on).apply()
    }
}

/** Sözler ve çevirileri; parça kimliğine göre önbellekte. */
class LyricsModel(private val scope: CoroutineScope) {
    private val found = mutableStateMapOf<String, Lyrics>()
    private val failed = mutableStateMapOf<String, String>()
    private val translations = mutableStateMapOf<String, List<String>>()
    /** Çevirisi gereksiz (zaten hedef dilde) ya da alınamayan parçalar ve nedeni. */
    private val noTranslation = mutableStateMapOf<String, String>()
    private val busy = HashSet<String>()
    private val trBusy = HashSet<String>()

    fun lyrics(id: String) = found[id]
    fun error(id: String) = failed[id]
    fun translation(id: String) = translations[id]
    fun translationNote(id: String) = noTranslation[id]
    fun translating(id: String) = id in trBusy

    fun load(t: Track) {
        if (t.id in found || t.id in failed || !busy.add(t.id)) return
        scope.launch {
            try {
                found[t.id] = withContext(Dispatchers.IO) { fetchLyrics(t, LYRICS_AGENT) }
            } catch (e: Exception) {
                failed[t.id] = e.message ?: e.toString()
            } finally {
                busy.remove(t.id)
            }
        }
    }

    fun retry(t: Track) {
        failed.remove(t.id)
        load(t)
    }

    fun translate(id: String, target: String) {
        val l = found[id] ?: return
        if (id in translations || id in noTranslation || !trBusy.add(id)) return
        scope.launch {
            try {
                val r = withContext(Dispatchers.IO) { translateLines(l.lines.map { it.text }, target) }
                if (r.lines.isEmpty()) noTranslation[id] = "Sözler zaten bu dilde" else translations[id] = r.lines
            } catch (e: Exception) {
                noTranslation[id] = "Çeviri alınamadı"
            } finally {
                trBusy.remove(id)
            }
        }
    }
}

/** LRCLIB istemciden kendini tanıtan bir User-Agent ister (masaüstündeki lyrics::USER_AGENT gibi). */
private const val LYRICS_AGENT = "Vynz/0.2 Android (https://github.com/LURIDD/vynz)"

/** Satırın zamanından biraz önce geçilir (masaüstündeki LINE_LEAD). */
private const val LINE_LEAD = 0.115f

/**
 * Sözler ekranı. Dikeyde tek sütun, yatayda iki sütun (Atmosfer B ve C).
 * `landscape`: ekranın şu anki yönü; `onRotate`: döndürme kilidi açık olanlar için elle döndür.
 */
@Composable
fun LyricsScreen(p: PlayerUi, model: LyricsModel, landscape: Boolean, onRotate: () -> Unit, onQueue: () -> Unit, onClose: () -> Unit) {
    val accent = LocalAccent.current
    val context = LocalContext.current
    val track = p.c.currentMediaItem?.toTrack()
    val id = track?.id
    LaunchedEffect(id) { track?.let(model::load) }
    val target = remember { Locale.getDefault().language.ifEmpty { "tr" } }
    LaunchedEffect(id, UiPrefs.translate, model.lyrics(id ?: "")) {
        if (id != null && UiPrefs.translate) model.translate(id, target)
    }
    // Söz satırı için konum: oynatıcıdan sık okunur (mini oynatıcının yarım saniyelik adımı kaba kalır).
    var pos by remember { mutableFloatStateOf(p.c.currentPosition / 1000f) }
    LaunchedEffect(p.c) {
        while (true) {
            pos = p.c.currentPosition.coerceAtLeast(0) / 1000f
            delay(if (p.c.isPlaying) 80 else 300)
        }
    }
    val note = id?.let(model::translationNote)
    // Çeviri açıldığında sonuç henüz yoksa not, çeviri isteği bitince gösterilir.
    var asked by remember { mutableStateOf(false) }
    LaunchedEffect(note, asked) {
        if (asked && note != null) {
            Toast.makeText(context, note, Toast.LENGTH_SHORT).show()
            asked = false
        }
    }
    val onTranslate = {
        val on = !UiPrefs.translate
        UiPrefs.toggleTranslate(on)
        asked = on
    }
    Box(Modifier.fillMaxSize()) {
        AmbientBackground(accent, strength = 1.25f)
        if (landscape) {
            Landscape(p, model, track, pos, onTranslate, onRotate, onQueue, onClose)
        } else {
            Portrait(p, model, track, pos, onTranslate, onRotate, onClose)
        }
    }
}

@Composable
private fun Portrait(p: PlayerUi, model: LyricsModel, track: Track?, pos: Float, onTranslate: () -> Unit, onRotate: () -> Unit, onClose: () -> Unit) {
    Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).padding(start = 20.dp, end = 20.dp, top = 6.dp, bottom = 14.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            CircleIcon(R.drawable.ic_chevron_down, "Sözleri kapat", Modifier.offset(x = (-6).dp), tint = VynzColors.Text, onClick = onClose)
            MiniTrack(p, Modifier.weight(1f))
            CircleIcon(R.drawable.ic_rotate_landscape, "Yatay görünüme döndür", Modifier.offset(x = 6.dp), tint = VynzColors.Text, onClick = onRotate)
        }
        Stage(p, model, track, pos, landscape = false, modifier = Modifier.weight(1f))
        Row(Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, top = 6.dp, bottom = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            SourceNote(track?.id?.let(model::lyrics), Modifier.weight(1f))
            Text(UiPrefs.lyricStyle.label, fontSize = 12.sp, fontWeight = FontWeight.Medium, color = VynzColors.TextMuted)
        }
        val shape = RoundedCornerShape(22.dp)
        Column(
            Modifier.fillMaxWidth().clip(shape).background(Color(0xD113151C)).border(1.dp, Color(0x1AFFFFFF), shape).padding(horizontal = 14.dp, vertical = 10.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(clock(p.position), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = VynzColors.TextMuted)
                Spacer(Modifier.width(10.dp))
                Scrubber(p, Modifier.weight(1f), trackHeight = 3.5.dp)
                Spacer(Modifier.width(10.dp))
                Text(clock(p.duration), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = VynzColors.TextMuted)
            }
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                TranslatePill(onTranslate)
                Spacer(Modifier.weight(1f))
                IconTap(R.drawable.ic_skip_previous, "Önceki", size = 22.dp) { p.c.seekToPrevious() }
                PlayButton(p, 48.dp)
                IconTap(R.drawable.ic_skip_next, "Sonraki", size = 22.dp, enabled = p.c.hasNextMediaItem()) { p.c.seekToNext() }
                Spacer(Modifier.weight(1f))
                StylePill(showName = false)
            }
        }
    }
}

@Composable
private fun Landscape(p: PlayerUi, model: LyricsModel, track: Track?, pos: Float, onTranslate: () -> Unit, onRotate: () -> Unit, onQueue: () -> Unit, onClose: () -> Unit) {
    val accent = LocalAccent.current
    // Arka plan ve sol panel ekranı kenardan kenara doldurur; yalnız içerik sistem çubukları ve
    // kamera çentiği kadar içeriden başlar.
    val safe = WindowInsets.safeDrawing
    Row(Modifier.fillMaxSize()) {
        Column(
            Modifier
                .fillMaxHeight()
                .background(Color(0x3D090A0D))
                .drawWithContent {
                    drawContent()
                    drawLine(Color(0x12FFFFFF), androidx.compose.ui.geometry.Offset(size.width, 0f), androidx.compose.ui.geometry.Offset(size.width, size.height), 1.dp.toPx())
                }
                .windowInsetsPadding(safe.only(WindowInsetsSides.Start + WindowInsetsSides.Vertical))
                .width(300.dp)
                .padding(start = 18.dp, end = 18.dp, top = 10.dp, bottom = 14.dp),
            verticalArrangement = Arrangement.SpaceBetween,
        ) {
            CircleIcon(R.drawable.ic_chevron_down, "Sözleri kapat", Modifier.offset(x = (-6).dp), tint = VynzColors.Text, onClick = onClose)
            Row(verticalAlignment = Alignment.CenterVertically) {
                val shape = RoundedCornerShape(18.dp)
                Cover(
                    p.meta.artworkUri,
                    112.dp,
                    modifier = Modifier.shadow(28.dp, shape, ambientColor = accent.color, spotColor = Color.Black).border(1.dp, Color(0x21FFFFFF), shape),
                    shape = shape,
                )
                Spacer(Modifier.width(14.dp))
                Column(Modifier.weight(1f)) {
                    Text(p.meta.titleText, fontFamily = VynzFonts.Display, fontSize = 18.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.02).em, maxLines = 3, overflow = TextOverflow.Ellipsis, lineHeight = 22.sp)
                    Text(p.meta.artistText, fontSize = 13.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 4.dp))
                    val album = track?.album.orEmpty()
                    if (album.isNotEmpty()) {
                        Text(
                            album,
                            fontSize = 12.sp,
                            color = VynzColors.TextMuted,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.padding(top = 8.dp).clip(CircleShape).background(Color(0x0FFFFFFF)).border(1.dp, VynzColors.Border, CircleShape).padding(horizontal = 9.dp, vertical = 3.dp),
                        )
                    }
                }
            }
            val shape = RoundedCornerShape(18.dp)
            Column(Modifier.fillMaxWidth().clip(shape).background(Color(0xB813151C)).border(1.dp, Color(0x17FFFFFF), shape).padding(horizontal = 12.dp, vertical = 6.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(clock(p.position), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = VynzColors.TextMuted)
                    Spacer(Modifier.width(8.dp))
                    Scrubber(p, Modifier.weight(1f), trackHeight = 3.5.dp)
                    Spacer(Modifier.width(8.dp))
                    Text(clock(p.duration), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = VynzColors.TextMuted)
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                    HeartButton(track)
                    IconTap(R.drawable.ic_skip_previous, "Önceki", size = 20.dp) { p.c.seekToPrevious() }
                    PlayButton(p, 44.dp)
                    IconTap(R.drawable.ic_skip_next, "Sonraki", size = 20.dp, enabled = p.c.hasNextMediaItem()) { p.c.seekToNext() }
                    IconTap(R.drawable.ic_queue, "Çalma sırasını aç", size = 20.dp, tint = VynzColors.TextSecondary, onClick = onQueue)
                }
            }
        }
        Column(Modifier.weight(1f).fillMaxHeight().windowInsetsPadding(safe.only(WindowInsetsSides.End + WindowInsetsSides.Vertical)).padding(start = 26.dp, end = 18.dp, top = 10.dp, bottom = 8.dp)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), verticalAlignment = Alignment.CenterVertically) {
                TranslatePill(onTranslate)
                StylePill(showName = true)
                CircleIcon(R.drawable.ic_rotate_portrait, "Dikey görünüme döndür", tint = VynzColors.Text, onClick = onRotate)
            }
            Stage(p, model, track, pos, landscape = true, modifier = Modifier.weight(1f))
            SourceNote(track?.id?.let(model::lyrics), Modifier.padding(top = 2.dp))
        }
    }
}

@Composable
private fun MiniTrack(p: PlayerUi, modifier: Modifier) {
    val shape = RoundedCornerShape(14.dp)
    Row(
        modifier.padding(horizontal = 4.dp).clip(shape).background(Color(0x0BFFFFFF)).border(1.dp, VynzColors.Border, shape).padding(start = 5.dp, end = 10.dp, top = 5.dp, bottom = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(p.meta.artworkUri, 36.dp, modifier = Modifier.border(1.dp, Color(0x1AFFFFFF), RoundedCornerShape(10.dp)), shape = RoundedCornerShape(10.dp))
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Text(p.meta.titleText, fontFamily = VynzFonts.Display, fontSize = 14.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis, lineHeight = 17.sp)
            Text(p.meta.artistText, fontSize = 12.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun PlayButton(p: PlayerUi, size: androidx.compose.ui.unit.Dp) {
    Box(
        Modifier.padding(horizontal = 4.dp).size(size).shadow(10.dp, CircleShape, spotColor = Color.Black).clip(CircleShape).background(VynzColors.Text).clickable(role = Role.Button) { p.toggle() },
        contentAlignment = Alignment.Center,
    ) {
        PlayPauseIcon(p, size * 0.42f, tint = VynzColors.OnPrimary)
    }
}

@Composable
private fun TranslatePill(onClick: () -> Unit) {
    SmallPill(R.drawable.ic_translate, "Çeviri", active = if (UiPrefs.translate) LocalAccent.current.color else null, onClick = onClick)
}

@Composable
private fun StylePill(showName: Boolean) {
    var open by remember { mutableStateOf(false) }
    Box {
        SmallPill(R.drawable.ic_text_style, if (showName) UiPrefs.lyricStyle.label else "Stil") { open = true }
        DropdownMenu(
            expanded = open,
            onDismissRequest = { open = false },
            shape = RoundedCornerShape(16.dp),
            containerColor = Color(0xF012141B),
        ) {
            Text("Yazı stili", fontSize = 12.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.TextMuted, modifier = Modifier.padding(horizontal = 14.dp, vertical = 6.dp))
            LyricStyle.entries.forEach { s ->
                val on = s == UiPrefs.lyricStyle
                DropdownMenuItem(
                    text = { Text(s.label, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = if (on) VynzColors.Text else VynzColors.TextSecondary) },
                    trailingIcon = {
                        Text(
                            if (s == LyricStyle.Center) "≡" else "Aa",
                            fontFamily = if (s == LyricStyle.Serif) VynzFonts.Serif else VynzFonts.Display,
                            fontSize = 14.sp,
                            color = VynzColors.TextSecondary,
                        )
                    },
                    onClick = { UiPrefs.setStyle(s); open = false },
                    modifier = Modifier.padding(horizontal = 6.dp).clip(RoundedCornerShape(10.dp)).background(if (on) LocalAccent.current.color.copy(alpha = 0.18f) else Color.Transparent),
                )
            }
        }
    }
}

@Composable
private fun SourceNote(l: Lyrics?, modifier: Modifier = Modifier) {
    if (l == null) {
        Spacer(modifier)
        return
    }
    val accent = LocalAccent.current.color
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(6.dp).clip(CircleShape).background(accent.copy(alpha = 0.8f)))
        Spacer(Modifier.width(6.dp))
        Text(
            (if (l.synced) "Senkron sözler · " else "Sözler · ") + l.source,
            fontSize = 12.sp,
            fontWeight = FontWeight.Medium,
            color = VynzColors.TextMuted,
        )
    }
}

/** Söz akışı: geçmiş soluk, çalan belirgin, sıradakiler yarı soluk; çalan satır ortada tutulur. */
@Composable
private fun Stage(p: PlayerUi, model: LyricsModel, track: Track?, pos: Float, landscape: Boolean, modifier: Modifier) {
    val id = track?.id
    val l = id?.let(model::lyrics)
    val err = id?.let(model::error)
    Box(
        modifier
            .fillMaxWidth()
            .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
            .drawWithContent {
                drawContent()
                val stops = if (landscape) {
                    arrayOf(0f to Color.Transparent, 0.14f to Color.Black.copy(alpha = 0.85f), 0.26f to Color.Black, 0.76f to Color.Black, 0.88f to Color.Black.copy(alpha = 0.8f), 1f to Color.Transparent)
                } else {
                    arrayOf(0f to Color.Transparent, 0.11f to Color.Black.copy(alpha = 0.92f), 0.22f to Color.Black, 0.82f to Color.Black, 0.92f to Color.Black.copy(alpha = 0.85f), 1f to Color.Transparent)
                }
                drawRect(Brush.verticalGradient(*stops), blendMode = BlendMode.DstIn)
            },
        contentAlignment = Alignment.Center,
    ) {
        when {
            track == null -> Message("Çalan şarkı yok")
            l != null -> Lines(p, model, l, id, pos, landscape)
            err != null -> Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Message("Bu şarkının sözleri bulunamadı")
                SmallPill(R.drawable.ic_repeat, "Yeniden dene") { model.retry(track) }
            }
            else -> Loading()
        }
    }
}

@Composable
private fun Message(text: String) {
    Text(text, fontSize = 15.sp, color = VynzColors.TextSecondary, textAlign = TextAlign.Center, modifier = Modifier.padding(16.dp))
}

@Composable
private fun Lines(p: PlayerUi, model: LyricsModel, l: Lyrics, id: String, pos: Float, landscape: Boolean) {
    val style = UiPrefs.lyricStyle
    val accent = LocalAccent.current.color
    val tr = if (UiPrefs.translate) model.translation(id) else null
    val active = if (l.synced) l.lines.indexOfLast { it.t <= pos + LINE_LEAD } else -1
    val list = rememberLazyListState()
    // Elle kaydırınca birkaç saniye otomatik takip bekler.
    var auto by remember { mutableStateOf(false) }
    var userAt by remember { mutableLongStateOf(0L) }
    LaunchedEffect(list) {
        snapshotFlow { list.isScrollInProgress }.collect { if (it && !auto) userAt = System.currentTimeMillis() }
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val h = maxHeight
        LaunchedEffect(active, id) {
            if (active < 0 || System.currentTimeMillis() - userAt < 3500) return@LaunchedEffect
            auto = true
            // Üst boşluk görünür alanın %40'ı: kaydırılan satır oraya, yani ortanın biraz üstüne gelir.
            list.animateScrollToItem(active)
            auto = false
        }
        LazyColumn(
            state = list,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(top = h * 0.4f, bottom = h * 0.55f, start = 4.dp, end = 4.dp),
            verticalArrangement = Arrangement.spacedBy(if (landscape) 10.dp else 17.dp),
        ) {
            itemsIndexed(l.lines, key = { i, _ -> i }) { i, line ->
                val state = when {
                    !l.synced -> LineState.Upcoming
                    i < active -> LineState.Past
                    i == active -> LineState.Active
                    else -> LineState.Upcoming
                }
                LyricLine(
                    line.text,
                    tr?.getOrNull(i)?.takeIf { state == LineState.Active && it.isNotBlank() && !it.equals(line.text, ignoreCase = true) },
                    state,
                    style,
                    landscape,
                    accent,
                    enabled = l.synced,
                ) { p.c.seekTo((line.t * 1000).toLong()); userAt = 0 }
            }
        }
    }
}

private enum class LineState { Past, Active, Upcoming }

@Composable
private fun LyricLine(
    text: String,
    translation: String?,
    state: LineState,
    style: LyricStyle,
    landscape: Boolean,
    accent: Color,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val serif = style == LyricStyle.Serif
    val center = style == LyricStyle.Center
    val (size, weight, color) = when (state) {
        LineState.Past -> Triple(if (landscape) 16 else 19, FontWeight.SemiBold, Color(0x42F5F6F8))
        LineState.Active -> Triple(
            if (serif) (if (landscape) 24 else 26) else (if (landscape) 22 else 24),
            if (serif) FontWeight.SemiBold else FontWeight.ExtraBold,
            Color.White,
        )
        LineState.Upcoming -> Triple(if (landscape) 17 else 20, FontWeight.SemiBold, Color(0x8FF5F6F8))
    }
    val c by animateColorAsState(color, tween(260), label = "lyric")
    val family: FontFamily = if (serif) VynzFonts.Serif else VynzFonts.Display
    Column(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .clickable(enabled = enabled, onClickLabel = "Bu satıra git", onClick = onClick)
            .padding(horizontal = 4.dp, vertical = 2.dp),
        horizontalAlignment = if (center) Alignment.CenterHorizontally else Alignment.Start,
    ) {
        Text(
            text,
            style = TextStyle(
                fontFamily = family,
                fontSize = size.sp,
                fontWeight = weight,
                lineHeight = (size * if (landscape) 1.26f else 1.3f).sp,
                letterSpacing = if (serif) (-0.01).em else (-0.02).em,
                color = c,
                textAlign = if (center) TextAlign.Center else TextAlign.Start,
                shadow = if (state == LineState.Active) Shadow(accent.copy(alpha = 0.36f), blurRadius = 28f) else null,
            ),
        )
        if (translation != null) {
            val trStyle = TextStyle(
                fontFamily = VynzFonts.Body,
                fontSize = (if (landscape) 13.5f else 14f).sp,
                fontWeight = FontWeight.Medium,
                fontStyle = if (serif) FontStyle.Italic else FontStyle.Normal,
                lineHeight = 20.sp,
                color = if (center) accent.copy(alpha = 0.95f) else Color(0xC7F5F6F8),
                textAlign = if (center) TextAlign.Center else TextAlign.Start,
            )
            if (center) {
                Text(translation, style = trStyle, modifier = Modifier.padding(top = if (landscape) 5.dp else 7.dp))
            } else {
                Row(Modifier.padding(top = if (landscape) 5.dp else 7.dp).height(androidx.compose.foundation.layout.IntrinsicSize.Min)) {
                    Box(Modifier.width(2.dp).fillMaxHeight().background(accent))
                    Spacer(Modifier.width(11.dp))
                    Text(translation, style = trStyle)
                }
            }
        }
    }
}

