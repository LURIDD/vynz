package space.vynz.app

import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.ui.zIndex
import android.view.HapticFeedbackConstants
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.Box
import androidx.compose.ui.draw.alpha
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import kotlin.math.abs
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import space.vynz.ffi.Track

/**
 * Tam ekran çalan parça (N2′a Cam Sahne · Üst Satır Eylemli): üst çubuk, ışıklı yüzen kapak ve
 * altta kapak rengiyle tonlu cam tabla (başlık + üç cam eylem dairesi, sarma, oynatma denetimleri
 * ve tam genişlik Sıradaki çubuğu). Oynatıcıyı aşağı çekme üst bölge ve kapaktan başlar;
 * Sıradaki çubuğuna dokunmak ya da yukarı sürüklemek sıra çekmecesini açar.
 */
@Composable
fun NowPlaying(p: PlayerUi, sheet: PlayerSheet, onMenu: (MenuTarget) -> Unit, onLyrics: () -> Unit, onSleepTimer: () -> Unit, onQueue: () -> Unit, onClose: () -> Unit) {
    val accent = LocalAccent.current
    val current = p.c.currentMediaItem?.toTrack()
    val context = LocalContext.current
    val resources = LocalResources.current
    val view = LocalView.current
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val sleep by SleepTimer.state.collectAsState()
    val coverOffset = remember { Animatable(0f) }
    var coverStep by remember { mutableFloatStateOf(1f) }
    val nextMeta = remember(p.mediaId, p.upNext, p.shuffle, p.repeat) {
        if (p.c.hasNextMediaItem()) p.c.getMediaItemAt(p.c.nextMediaItemIndex).mediaMetadata else null
    }
    val prevMeta = remember(p.mediaId, p.upNext, p.shuffle, p.repeat) {
        if (p.c.hasPreviousMediaItem()) p.c.getMediaItemAt(p.c.previousMediaItemIndex).mediaMetadata else null
    }
    val sheetSettled by remember { derivedStateOf { sheet.progress.value >= 0.99f } }
    val coverDir by remember {
        derivedStateOf {
            when {
                coverOffset.value < -0.5f -> -1
                coverOffset.value > 0.5f -> 1
                else -> 0
            }
        }
    }
    fun switchTrack(toNext: Boolean) {
        scope.launch {
            view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
            coverOffset.animateTo(if (toNext) -coverStep else coverStep, tween(200))
            val before = p.meta
            if (toNext) p.c.seekToNextMediaItem() else p.c.seekToPreviousMediaItem()
            withTimeoutOrNull(500) { snapshotFlow { p.meta }.first { it !== before } }
            coverOffset.snapTo(0f)
        }
    }
    // İç içe yarıçap: sıradaki kartı 16 + dolgu 16 = tabla 32.
    val deckShape = RoundedCornerShape(32.dp)
    val deckBrush = remember(accent) {
        Brush.verticalGradient(
            0f to lerp(accent.sheetColor(), accent.color, 0.14f).copy(alpha = 0.86f),
            0.46f to accent.sheetColor().copy(alpha = 0.90f),
            1f to lerp(VynzColors.Canvas, accent.dark, 0.22f).copy(alpha = 0.95f),
        )
    }
    val deckBorder = accent.color.copy(alpha = 0.22f)

    Box(Modifier.fillMaxSize()) {
        AmbientBackground(accent, strength = 1.35f * Taste.ambientStrength)
        Column(
            Modifier
                .fillMaxSize()
                .windowInsetsPadding(WindowInsets.safeDrawing)
                .padding(start = 20.dp, end = 20.dp, top = 6.dp, bottom = 12.dp),
        ) {
            Column(Modifier.weight(1f).sheetDrag(sheet)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    CircleIcon(R.drawable.ic_chevron_down, stringResource(R.string.action_close), Modifier.offset(x = (-6).dp), tint = VynzColors.Text, onClick = onClose)
                    Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                        Text(stringResource(R.string.now_playing_header), fontSize = 12.sp, fontWeight = FontWeight.Bold, letterSpacing = 0.12.em, color = VynzColors.TextMuted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        if (sleep.active) {
                            Row(
                                Modifier
                                    .padding(top = 4.dp)
                                    .clip(CircleShape)
                                    .background(accent.color.copy(alpha = 0.18f))
                                    .border(1.dp, accent.color.copy(alpha = 0.4f), CircleShape)
                                    .clickable(role = Role.Button, onClickLabel = stringResource(R.string.sleep_timer_title), onClick = onSleepTimer)
                                    .padding(horizontal = 10.dp, vertical = 3.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Icon(painterResource(R.drawable.ic_sleep), contentDescription = null, tint = accent.color, modifier = Modifier.size(12.dp))
                                Spacer(Modifier.width(5.dp))
                                Text(formatSleepShort(context, sleep), fontFamily = VynzFonts.Mono, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.Text)
                            }
                        } else {
                            val subtitle = current?.album.orEmpty().ifEmpty { p.meta.titleText }
                            if (subtitle.isNotEmpty()) {
                                Text(subtitle, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 2.dp))
                            }
                        }
                    }
                    CircleIcon(R.drawable.ic_more, stringResource(R.string.now_playing_track_menu), Modifier.offset(x = 6.dp), tint = VynzColors.Text, enabled = current != null) {
                        current?.let { onMenu(MenuTarget(it, null, fromNowPlaying = true)) }
                    }
                }
                // Işıklı yüzen kapak: alttaki cam tablayla aynı genişlikte (ekran kenarından 20 dp),
                // üst çubuk ile cam tabla arasında ortalı; kısa ekranlarda küçülerek kesilmeden sığar.
                // Yatay sürükleme önceki/sonraki şarkıya geçer; üstteki dikey sheetDrag ile yön kilidiyle ayrışır.
                BoxWithConstraints(
                    Modifier
                        .weight(1f)
                        .fillMaxWidth()
                        .onSizeChanged {
                            coverStep = (it.width + with(density) { 20.dp.toPx() }).coerceAtLeast(1f)
                        }
                        .draggable(
                            state = rememberDraggableState { d ->
                                val v = coverOffset.value + d
                                val free = (v < 0 && nextMeta != null) || (v > 0 && prevMeta != null)
                                val clamped = (coverOffset.value + if (free) d else d * 0.25f)
                                    .coerceIn(-coverStep, coverStep)
                                scope.launch { coverOffset.snapTo(clamped) }
                            },
                            orientation = Orientation.Horizontal,
                            enabled = sheetSettled,
                            onDragStopped = { velocity ->
                                val v = coverOffset.value
                                val far = abs(v) > coverStep * 0.28f || abs(velocity) > 1400f
                                when {
                                    far && v < 0 && nextMeta != null -> switchTrack(toNext = true)
                                    far && v > 0 && prevMeta != null -> switchTrack(toNext = false)
                                    else -> scope.launch {
                                        coverOffset.animateTo(0f, spring(dampingRatio = 0.75f, stiffness = Spring.StiffnessMediumLow))
                                    }
                                }
                            },
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    val side = minOf(maxWidth, (maxHeight - 20.dp).coerceAtLeast(120.dp))
                    val shape = RoundedCornerShape(24.dp)
                    FloatingCover(
                        artwork = p.meta.artworkUri,
                        side = side,
                        shape = shape,
                        accent = accent,
                        modifier = Modifier
                            .onGloballyPositioned {
                                // Çekmecenin o anki kaymasını çıkar: tam açıkkenki yer.
                                sheet.bigCover = it.boundsInRoot().translate(0f, -(1f - sheet.progress.value) * sheet.height)
                            }
                            // Geçişte uçan kapak çizilir; yerine oturunca yatay kaydırmayla saydamlaşır.
                            .graphicsLayer {
                                val o = coverOffset.value
                                val hasTarget = (o < 0f && nextMeta != null) || (o > 0f && prevMeta != null)
                                val progress = (abs(o) / coverStep).coerceIn(0f, 1f)
                                translationX = o
                                val s = if (hasTarget) 1f - 0.04f * progress else 1f
                                scaleX = s
                                scaleY = s
                                alpha = if (sheet.progress.value >= 1f || sheet.miniCover == null) {
                                    if (hasTarget) (1f - progress * 1.15f).coerceIn(0f, 1f) else 1f
                                } else {
                                    0f
                                }
                            },
                    )
                    if (coverDir < 0 && nextMeta != null) {
                        FloatingCover(
                            artwork = nextMeta.artworkUri,
                            side = side,
                            shape = shape,
                            accent = accent,
                            modifier = Modifier.graphicsLayer {
                                val o = coverOffset.value
                                val progress = (abs(o) / coverStep).coerceIn(0f, 1f)
                                translationX = o + coverStep
                                val s = 0.94f + 0.06f * progress
                                scaleX = s
                                scaleY = s
                                alpha = progress
                            },
                        )
                    }
                    if (coverDir > 0 && prevMeta != null) {
                        FloatingCover(
                            artwork = prevMeta.artworkUri,
                            side = side,
                            shape = shape,
                            accent = accent,
                            modifier = Modifier.graphicsLayer {
                                val o = coverOffset.value
                                val progress = (abs(o) / coverStep).coerceIn(0f, 1f)
                                translationX = o - coverStep
                                val s = 0.94f + 0.06f * progress
                                scaleX = s
                                scaleY = s
                                alpha = progress
                            },
                        )
                    }
                }
            }

            // Cam tabla (N2′a): üst satır eylemli, sarma, oynatma denetimleri ve tam genişlik Sıradaki.
            Column(
                Modifier
                    // Tabla, sayfanın 20dp kenar boşluğundan taşıp kenara 8dp kalacak kadar genişler.
                    .layout { m, c ->
                        val extra = 12.dp.roundToPx()
                        val w = c.maxWidth + extra * 2
                        val pl = m.measure(c.copy(minWidth = w, maxWidth = w))
                        layout(c.maxWidth, pl.height) { pl.place(-extra, 0) }
                    }
                    .clip(deckShape)
                    .background(deckBrush)
                    .border(1.dp, deckBorder, deckShape)
                    .padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 14.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f).clipToBounds().padding(end = 8.dp)) {
                        NowPlayingTitles(
                            p.meta,
                            Modifier.graphicsLayer {
                                val o = coverOffset.value
                                val hasTarget = (o < 0f && nextMeta != null) || (o > 0f && prevMeta != null)
                                val progress = (abs(o) / coverStep).coerceIn(0f, 1f)
                                translationX = o * 0.35f
                                alpha = if (hasTarget) (1f - progress * 1.35f).coerceIn(0f, 1f) else 1f
                            },
                        )
                        if (coverDir < 0 && nextMeta != null) {
                            NowPlayingTitles(
                                nextMeta,
                                Modifier.graphicsLayer {
                                    val progress = (abs(coverOffset.value) / coverStep).coerceIn(0f, 1f)
                                    val inP = ((progress - 0.12f) / 0.88f).coerceIn(0f, 1f)
                                    alpha = inP
                                    translationX = (1f - inP) * (coverStep * 0.2f)
                                },
                            )
                        }
                        if (coverDir > 0 && prevMeta != null) {
                            NowPlayingTitles(
                                prevMeta,
                                Modifier.graphicsLayer {
                                    val progress = (abs(coverOffset.value) / coverStep).coerceIn(0f, 1f)
                                    val inP = ((progress - 0.12f) / 0.88f).coerceIn(0f, 1f)
                                    alpha = inP
                                    translationX = -(1f - inP) * (coverStep * 0.2f)
                                },
                            )
                        }
                    }
                    // Düğmeler 48 dp dokunma alanında: görünen aralık 10 dp; sağdaki dairenin
                    // görünen kenarı eskisi gibi tablanın iç kenarına oturur (5 dp dışa kaydırma).
                    Row(
                        Modifier.offset(x = 5.dp),
                        horizontalArrangement = Arrangement.spacedBy(0.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        DeckHeartButton(current)
                        DeckCircleAction(
                            icon = R.drawable.ic_radio,
                            description = stringResource(R.string.now_playing_radio_from_song),
                            enabled = current != null,
                        ) {
                            current?.let {
                                p.c.startRadio(it)
                                android.widget.Toast.makeText(context, resources.getString(R.string.now_playing_radio_toast, it.title), android.widget.Toast.LENGTH_SHORT).show()
                            }
                        }
                        DeckCircleAction(
                            icon = R.drawable.ic_lyrics,
                            description = stringResource(R.string.now_playing_lyrics),
                            onClick = onLyrics,
                        )
                    }
                }
                Spacer(Modifier.height(10.dp))
                Scrubber(p, trackHeight = 4.dp)
                TimeRow(p)
                Spacer(Modifier.height(6.dp))
                Transport(p)
                Spacer(Modifier.height(18.dp))
                UpNextBar(p, onOpen = onQueue)
            }
        }
    }
}

/** Kapak renginde alt parıltılı ve gölgeli yüzen kapak. */
@Composable
private fun FloatingCover(
    artwork: Any?,
    side: Dp,
    shape: RoundedCornerShape,
    accent: Accent,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier.drawBehind {
            val radius = size.width * 0.72f
            val center = Offset(size.width / 2f, size.height * 0.66f)
            drawCircle(
                brush = Brush.radialGradient(
                    0f to accent.color.copy(alpha = 0.28f),
                    0.45f to accent.dark.copy(alpha = 0.34f),
                    1f to Color.Transparent,
                    center = center,
                    radius = radius,
                ),
                radius = radius,
                center = center,
            )
        },
        contentAlignment = Alignment.Center,
    ) {
        Cover(
            artwork,
            side,
            modifier = Modifier
                .shadow(32.dp, shape, ambientColor = accent.color, spotColor = accent.color)
                .border(1.dp, Color(0x1FFFFFFF), shape),
            shape = shape,
        )
    }
}

/** Cam tabladaki kompakt daire eylem düğmesi (Beğen / Radyo / Sözler). */
@Composable
private fun DeckCircleAction(
    icon: Int,
    description: String,
    tint: Color = VynzColors.Text,
    background: Color = VynzColors.Surface1,
    border: Color = VynzColors.BorderStrong,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    // Dokunma alanı 48 dp; görünen daire 38 dp (CircleIcon kalıbı).
    Box(
        Modifier
            .size(48.dp)
            .clip(CircleShape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(38.dp)
                .clip(CircleShape)
                .background(background)
                .border(1.dp, border, CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                painterResource(icon),
                contentDescription = description,
                tint = if (enabled) tint else tint.copy(alpha = 0.4f),
                modifier = Modifier.size(18.dp),
            )
        }
    }
}

@Composable
private fun DeckHeartButton(t: Track?) {
    val likes by Library.likes.collectAsState()
    val removedMsg = stringResource(R.string.library_removed_from_liked)
    val liked = t != null && likes.any { it.id == t.id }
    val accent = LocalAccent.current.color
    DeckCircleAction(
        icon = if (liked) R.drawable.ic_heart_filled else R.drawable.ic_heart,
        description = stringResource(if (liked) R.string.action_unlike else R.string.action_like),
        tint = accent,
        background = accent.copy(alpha = 0.16f),
        border = accent.copy(alpha = 0.34f),
        enabled = t != null,
    ) { t?.let { Library.heartTap(it, removedMsg) } }
}

@Composable
private fun NowPlayingTitles(meta: MediaMetadata, modifier: Modifier = Modifier) {
    Column(modifier.fillMaxWidth()) {
        Text(
            meta.titleText,
            fontFamily = VynzFonts.Display,
            fontSize = 20.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = (-0.025).em,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            meta.artistText,
            fontSize = 13.sp,
            color = VynzColors.TextSecondary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 2.dp),
        )
    }
}

/**
 * Cam tablanın en altındaki tam genişlik "Sıradaki" çubuğu: kapak rengiyle tonlu dinamik zemin;
 * dokununca ya da yukarı sürükleyince uzun sıra çekmecesini (`QueueSheet`) açar.
 */
@Composable
private fun UpNextBar(p: PlayerUi, onOpen: () -> Unit) {
    val accent = LocalAccent.current
    val density = LocalDensity.current
    val next = p.upNext.getOrNull(1)?.second?.toTrack()
    val shape = RoundedCornerShape(16.dp)
    val dragThreshold = with(density) { 24.dp.toPx() }
    var dragAccum by remember { mutableFloatStateOf(0f) }
    var openedByDrag by remember { mutableFloatStateOf(0f) }
    val barBrush = remember(accent) {
        Brush.linearGradient(
            listOf(
                lerp(accent.sheetColor(), accent.color, 0.20f).copy(alpha = 0.90f),
                lerp(accent.sheetColor(), accent.dark, 0.42f).copy(alpha = 0.94f),
            ),
        )
    }

    Row(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(barBrush)
            .border(1.dp, accent.color.copy(alpha = 0.26f), shape)
            .draggable(
                state = rememberDraggableState { d ->
                    dragAccum += d
                    if (openedByDrag == 0f && dragAccum <= -dragThreshold) {
                        openedByDrag = 1f
                        onOpen()
                    }
                },
                orientation = Orientation.Vertical,
                onDragStarted = {
                    dragAccum = 0f
                    openedByDrag = 0f
                },
                onDragStopped = { velocity ->
                    if (openedByDrag == 0f && velocity < -600f) onOpen()
                    dragAccum = 0f
                    openedByDrag = 0f
                },
            )
            .clickable(onClickLabel = stringResource(R.string.stage_open_queue), onClick = onOpen)
            .padding(start = 8.dp, end = 12.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (next != null) {
            Cover(next.thumb, 44.dp, modifier = Modifier.border(1.dp, Color(0x1AFFFFFF), RoundedCornerShape(8.dp)), shape = RoundedCornerShape(8.dp))
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f)) {
                Text(stringResource(R.string.now_playing_up_next_label), fontSize = 12.sp, fontWeight = FontWeight.Bold, letterSpacing = 0.08.em, color = accent.color)
                Text(next.title, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(next.artist, fontSize = 12.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        } else {
            Text(stringResource(R.string.now_playing_queue_empty), fontSize = 13.sp, color = VynzColors.TextSecondary, modifier = Modifier.weight(1f).padding(vertical = 8.dp, horizontal = 4.dp))
        }
        Icon(
            painterResource(R.drawable.ic_queue),
            contentDescription = null,
            tint = VynzColors.Text.copy(alpha = 0.78f),
            modifier = Modifier.padding(start = 8.dp).size(20.dp),
        )
    }
}

@Composable
fun TimeRow(p: PlayerUi) {
    Row(Modifier.fillMaxWidth().padding(top = 4.dp)) {
        Text(clock(p.position), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = VynzColors.TextMuted)
        Spacer(Modifier.weight(1f))
        Text(clock(p.duration), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = VynzColors.TextMuted)
    }
}

/** Sarma çubuğu: vurgu dolgusu, beyaz tutamak; dokunarak ya da sürükleyerek sarılır. */
@Composable
fun Scrubber(p: PlayerUi, modifier: Modifier = Modifier, trackHeight: Dp = 4.dp) {
    val accent = LocalAccent.current.color
    var width by remember { mutableFloatStateOf(1f) }
    val dur = p.duration
    val frac = if (dur > 0) (p.position / dur).coerceIn(0f, 1f) else 0f
    fun seekTo(x: Float) {
        if (dur <= 0) return
        p.position = (x / width).coerceIn(0f, 1f) * dur
    }
    val thumb = 12.dp
    val scrubberDesc = stringResource(R.string.now_playing_scrubber_desc)
    Box(
        modifier
            .fillMaxWidth()
            .height(28.dp)
            .onSizeChanged { width = it.width.toFloat().coerceAtLeast(1f) }
            .semantics {
                contentDescription = scrubberDesc
                progressBarRangeInfo = ProgressBarRangeInfo(p.position, 0f..dur.coerceAtLeast(1f))
                setProgress { v -> p.c.seekTo((v * 1000).toLong()); true }
            }
            .pointerInput(dur) {
                detectTapGestures { o ->
                    seekTo(o.x)
                    p.c.seekTo((p.position * 1000).toLong())
                }
            }
            .pointerInput(dur) {
                detectHorizontalDragGestures(
                    onDragStart = { o -> p.dragging = true; seekTo(o.x) },
                    onDragEnd = { p.c.seekTo((p.position * 1000).toLong()); p.dragging = false },
                    onDragCancel = { p.dragging = false },
                ) { change, _ -> seekTo(change.position.x) }
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        Box(Modifier.fillMaxWidth().height(trackHeight).clip(CircleShape).background(Color(0x24FFFFFF))) {
            Box(Modifier.fillMaxHeight().fillMaxWidth(frac).background(accent))
        }
        val px = with(LocalDensity.current) { (width * frac).toDp() }
        Box(
            Modifier
                .offset(x = px - thumb / 2)
                .size(thumb + 6.dp)
                .offset(x = (-3).dp)
                .clip(CircleShape)
                .background(accent.copy(alpha = 0.32f)),
            contentAlignment = Alignment.Center,
        ) {
            Box(Modifier.size(thumb).clip(CircleShape).background(VynzColors.Text))
        }
    }
}

@Composable
private fun Transport(p: PlayerUi) {
    val accent = LocalAccent.current.color
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
        IconTap(
            R.drawable.ic_shuffle,
            stringResource(if (p.shuffle) R.string.action_shuffle_off else R.string.action_shuffle),
            tint = if (p.shuffle) accent else VynzColors.TextSecondary,
        ) { p.c.shuffleModeEnabled = !p.shuffle }
        IconTap(R.drawable.ic_skip_previous, stringResource(R.string.action_previous), size = 28.dp) { p.c.seekToPrevious() }
        Box(
            Modifier
                .size(60.dp)
                .shadow(16.dp, CircleShape, spotColor = Color.Black)
                .clip(CircleShape)
                .background(VynzColors.Text)
                .clickable(role = Role.Button) { p.toggle() },
            contentAlignment = Alignment.Center,
        ) {
            PlayPauseIcon(p, 26.dp, tint = VynzColors.OnPrimary)
        }
        IconTap(R.drawable.ic_skip_next, stringResource(R.string.action_next), size = 28.dp, enabled = p.c.hasNextMediaItem()) { p.c.seekToNext() }
        IconTap(
            if (p.repeat == Player.REPEAT_MODE_ONE) R.drawable.ic_repeat_one else R.drawable.ic_repeat,
            stringResource(
                when (p.repeat) {
                    Player.REPEAT_MODE_OFF -> R.string.action_repeat
                    Player.REPEAT_MODE_ALL -> R.string.action_repeat_one
                    else -> R.string.action_repeat_off
                },
            ),
            tint = if (p.repeat != Player.REPEAT_MODE_OFF) accent else VynzColors.TextSecondary,
        ) { p.cycleRepeat() }
    }
}

@Composable
fun IconTap(icon: Int, description: String, size: Dp = 22.dp, tint: Color = VynzColors.Text, enabled: Boolean = true, onClick: () -> Unit) {
    Box(
        Modifier.size(48.dp).clip(CircleShape).clickable(enabled = enabled, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(painterResource(icon), contentDescription = description, tint = if (enabled) tint else tint.copy(alpha = 0.35f), modifier = Modifier.size(size))
    }
}

/**
 * Çalma sırası çekmecesi: çalma sırasıyla; dokununca o parçaya geçer, uzun basınca menü.
 * Sıradakiler yana kaydırılınca çıkar (geri alınabilir), tutamaktan sürüklenince yer değiştirir
 * (karıştırma kapalıyken; karışık sırada konum ile çalma sırası ayrıştığı için kapalı).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QueueSheet(
    p: PlayerUi,
    onMenu: (MenuTarget) -> Unit,
    snackbar: androidx.compose.material3.SnackbarHostState? = null,
    onUndo: (String, () -> Unit) -> Unit = { _, _ -> },
    onDismiss: () -> Unit,
) {
    val accent = LocalAccent.current
    val resources = LocalContext.current.resources
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        modifier = Modifier.belowStatusBar(),
        sheetState = state,
        containerColor = accent.sheetColor(),
        scrimColor = Color.Black.copy(alpha = 0.48f),
    ) {
        Box(Modifier.fillMaxWidth().fillMaxHeight(0.84f)) {
        Column(Modifier.fillMaxSize()) {
            val upcoming = p.upNext.drop(1)
            Row(Modifier.fillMaxWidth().height(48.dp).padding(start = 16.dp, end = 10.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.queue_title), style = androidx.compose.material3.MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
                if (upcoming.isNotEmpty()) {
                    Box(
                        Modifier.height(40.dp).clip(RoundedCornerShape(20.dp)).background(VynzColors.Surface2)
                            .clickable(role = Role.Button) {
                                val removed = upcoming.sortedBy { it.first }
                                removed.asReversed().forEach { (i, _) -> p.c.removeMediaItem(i) }
                                onUndo(resources.getString(R.string.queue_cleared)) {
                                    removed.forEach { (i, item) -> p.c.addMediaItem(i.coerceAtMost(p.c.mediaItemCount), item) }
                                }
                            }
                            .padding(horizontal = 16.dp),
                        contentAlignment = Alignment.Center,
                    ) { Text(stringResource(R.string.queue_clear), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.Text) }
                }
            }
            // Önce çalınanlar da listede kalır (soluk); açılışta çalan parça, üstünde bir önceki görünecek biçimde gelir.
            val listState = androidx.compose.foundation.lazy.rememberLazyListState(
                initialFirstVisibleItemIndex = (p.played.size - 1).coerceAtLeast(0),
            )
            // Sürükleme sırasında yerel sıra gösterilir; bırakınca tek moveMediaItem ile işlenir.
            var dragOrder by remember { mutableStateOf<List<Pair<Int, androidx.media3.common.MediaItem>>?>(null) }
            var dragKey by remember { mutableStateOf<String?>(null) }
            var dragOffset by remember { mutableFloatStateOf(0f) }
            var rowHeight by remember { mutableFloatStateOf(1f) }
            val shown = dragOrder ?: upcoming
            val canReorder = !p.shuffle && upcoming.size > 1
            // Liste kaydırma durumunu anahtarla saklar: her çıkarmada kuşak artar ki geri alınan
            // satır "çıkarıldı" hâlinde dönmesin ve yeniden kaydırılabilsin.
            var gen by remember { mutableIntStateOf(0) }
            fun keyOf(e: Pair<Int, androidx.media3.common.MediaItem>) = "$gen/${e.first}-${e.second.mediaId}"
            // Yatay sürükleme listede tüketilir: satır dokunması iptal olur. Eskiden satırı yana
            // kaydırmak dokunma sayılıp o şarkıya atlıyordu; sıradakilerde artık çıkarma demek.
            LazyColumn(
                Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .navigationBarsPadding()
                    .draggable(rememberDraggableState { }, Orientation.Horizontal),
                state = listState,
            ) {
                items(p.played, key = { (i, it) -> "p$i-${it.mediaId}" }) { (i, item) ->
                    val t = item.toTrack()
                    Box(Modifier.alpha(0.5f)) {
                        TrackRow(t, onLongClick = { onMenu(MenuTarget(t, i)) }) { p.c.seekTo(i, 0) }
                    }
                }
                p.upNext.firstOrNull()?.let { (i, item) ->
                    item(key = "c$i-${item.mediaId}") {
                        val t = item.toTrack()
                        TrackRow(t, playing = true, active = p.playing, onLongClick = { onMenu(MenuTarget(t, i)) }) {
                            if (!p.c.tapCurrent(item.mediaId)) p.c.seekTo(i, 0)
                        }
                    }
                }
                items(shown, key = { keyOf(it) }) { entry ->
                    val (i, item) = entry
                    val t = item.toTrack()
                    val k = keyOf(entry)
                    val dragging = dragKey == k
                    val swipe = androidx.compose.material3.rememberSwipeToDismissBoxState(
                        confirmValueChange = { v ->
                            if (v != androidx.compose.material3.SwipeToDismissBoxValue.Settled && dragKey == null) {
                                p.c.removeMediaItem(i)
                                gen++
                                onUndo(resources.getString(R.string.menu_removed_from_queue_toast)) {
                                    p.c.addMediaItem(i.coerceAtMost(p.c.mediaItemCount), item)
                                }
                                true
                            } else false
                        },
                    )
                    Box(
                        Modifier
                            .then(if (dragging) Modifier.zIndex(1f).graphicsLayer { translationY = dragOffset } else Modifier.animateItem())
                            .onSizeChanged { rowHeight = it.height.toFloat().coerceAtLeast(1f) },
                    ) {
                        androidx.compose.material3.SwipeToDismissBox(
                            swipe,
                            gesturesEnabled = dragKey == null,
                            backgroundContent = {
                                Box(
                                    Modifier.fillMaxSize().padding(horizontal = 8.dp, vertical = 2.dp).clip(RoundedCornerShape(13.dp))
                                        .background(VynzColors.Danger.copy(alpha = 0.22f)).padding(horizontal = 20.dp),
                                    contentAlignment = if (swipe.dismissDirection == androidx.compose.material3.SwipeToDismissBoxValue.EndToStart) Alignment.CenterEnd else Alignment.CenterStart,
                                ) { Icon(painterResource(R.drawable.ic_trash), null, Modifier.size(20.dp), tint = VynzColors.Text) }
                            },
                        ) {
                            TrackRow(
                                t,
                                onLongClick = { onMenu(MenuTarget(t, i)) },
                                background = if (dragging) VynzColors.Raised else accent.sheetColor(),
                                trailing = if (!canReorder) null else ({
                                    Box(
                                        Modifier
                                            .padding(start = 4.dp)
                                            .size(40.dp)
                                            .pointerInput(k) {
                                                detectDragGestures(
                                                    onDragStart = { dragOrder = upcoming; dragKey = k; dragOffset = 0f },
                                                    onDrag = { change, amount ->
                                                        change.consume()
                                                        dragOffset += amount.y
                                                        val list = dragOrder ?: return@detectDragGestures
                                                        val pos = list.indexOfFirst { keyOf(it) == k }
                                                        if (dragOffset > rowHeight / 2 && pos < list.size - 1) {
                                                            dragOrder = list.toMutableList().apply { add(pos + 1, removeAt(pos)) }
                                                            dragOffset -= rowHeight
                                                        } else if (dragOffset < -rowHeight / 2 && pos > 0) {
                                                            dragOrder = list.toMutableList().apply { add(pos - 1, removeAt(pos)) }
                                                            dragOffset += rowHeight
                                                        }
                                                    },
                                                    onDragEnd = {
                                                        val list = dragOrder
                                                        if (list != null) {
                                                            val from = i
                                                            val to = upcoming[list.indexOfFirst { keyOf(it) == k }].first
                                                            if (from != to) p.c.moveMediaItem(from, to)
                                                        }
                                                        dragOrder = null; dragKey = null; dragOffset = 0f
                                                    },
                                                    onDragCancel = { dragOrder = null; dragKey = null; dragOffset = 0f },
                                                )
                                            }
                                            .semantics { contentDescription = resources.getString(R.string.queue_reorder) },
                                        contentAlignment = Alignment.Center,
                                    ) { Icon(painterResource(R.drawable.ic_drag_handle), null, Modifier.size(20.dp), tint = VynzColors.TextMuted) }
                                }),
                            ) { p.c.seekTo(i, 0) }
                        }
                    }
                }
            }
        }
        // Çekmece ayrı bir pencere: uygulamanın alttaki "Geri al" çubuğu bunun arkasında kalıyordu
        // (kuyruktan çıkarınca görünmüyordu). Aynı durum burada da çizilir.
        if (snackbar != null) {
            androidx.compose.material3.SnackbarHost(
                snackbar,
                Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(12.dp),
            ) { data ->
                androidx.compose.material3.Snackbar(
                    snackbarData = data,
                    containerColor = VynzColors.Floating,
                    contentColor = VynzColors.Text,
                    actionColor = accent.color,
                )
            }
        }
        }
    }
}
