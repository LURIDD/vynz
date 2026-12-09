package space.vynz.app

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
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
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
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.geometry.Offset
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.material3.HorizontalDivider
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.BoxScope
import androidx.activity.compose.BackHandler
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

/**
 * Tam ekran çalan parça (Atmosfer tasarımı A): kapak, bilgi, sarma, denetimler, Sözler/Sıra
 * hapları ve altta sıra çekmecesi. Oynatıcıyı aşağı çekme yalnız üst bölgeden ve kapaktan
 * başlar; alttaki karttan başlayan hareket sırayı açar.
 */
@Composable
fun NowPlaying(p: PlayerUi, sheet: PlayerSheet, onMenu: (MenuTarget) -> Unit, onLyrics: () -> Unit, onSleepTimer: () -> Unit, onClose: () -> Unit) {
    val accent = LocalAccent.current
    val current = p.c.currentMediaItem?.toTrack()
    val context = LocalContext.current
    val view = LocalView.current
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val sleep by SleepTimer.state.collectAsState()
    val queue = rememberPlayerSheet()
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
    BackHandler(enabled = queue.isOpen) { queue.close() }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        AmbientBackground(accent, strength = 1.35f)
        Column(
            Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).padding(start = 24.dp, end = 24.dp, top = 6.dp, bottom = 14.dp),
        ) {
            Column(Modifier.weight(1f).sheetDrag(sheet)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    CircleIcon(R.drawable.ic_chevron_down, "Kapat", Modifier.offset(x = (-6).dp), tint = VynzColors.Text, onClick = onClose)
                    Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                        Text("ŞİMDİ ÇALIYOR", fontSize = 12.sp, fontWeight = FontWeight.Bold, letterSpacing = 0.12.em, color = VynzColors.TextMuted)
                        if (sleep.active) {
                            Row(
                                Modifier
                                    .padding(top = 4.dp)
                                    .clip(CircleShape)
                                    .background(accent.color.copy(alpha = 0.18f))
                                    .border(1.dp, accent.color.copy(alpha = 0.4f), CircleShape)
                                    .clickable(role = Role.Button, onClickLabel = "Uyku zamanlayıcısı", onClick = onSleepTimer)
                                    .padding(horizontal = 10.dp, vertical = 3.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Icon(painterResource(R.drawable.ic_sleep), contentDescription = null, tint = accent.color, modifier = Modifier.size(12.dp))
                                Spacer(Modifier.width(5.dp))
                                Text(formatSleepShort(sleep), fontFamily = VynzFonts.Mono, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.Text)
                            }
                        } else {
                            val album = current?.album.orEmpty()
                            if (album.isNotEmpty()) {
                                Text(album, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 2.dp))
                            }
                        }
                    }
                    CircleIcon(R.drawable.ic_more, "Şarkı menüsü", Modifier.offset(x = 6.dp), tint = VynzColors.Text, enabled = current != null) {
                        current?.let { onMenu(MenuTarget(it, null, fromNowPlaying = true)) }
                    }
                }
                // Kapak kalan alana sığar: uzun ekranda tam genişlik, kısa ekranda küçülür.
                // Yatay sürükleme önceki/sonraki şarkıya geçer; üstteki dikey sheetDrag ile yön kilidiyle ayrışır.
                BoxWithConstraints(
                    Modifier
                        .weight(1f)
                        .fillMaxWidth()
                        .onSizeChanged {
                            coverStep = (it.width + with(density) { 24.dp.toPx() }).coerceAtLeast(1f)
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
                    val side = minOf(maxWidth, maxHeight - 16.dp)
                    val shape = RoundedCornerShape(24.dp)
                    Cover(
                        p.meta.artworkUri,
                        side,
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
                            }
                            .shadow(48.dp, shape, ambientColor = accent.color, spotColor = Color.Black)
                            .border(1.dp, Color(0x1FFFFFFF), shape),
                        shape = shape,
                    )
                    if (coverDir < 0 && nextMeta != null) {
                        Cover(
                            nextMeta.artworkUri,
                            side,
                            modifier = Modifier
                                .graphicsLayer {
                                    val o = coverOffset.value
                                    val progress = (abs(o) / coverStep).coerceIn(0f, 1f)
                                    translationX = o + coverStep
                                    val s = 0.94f + 0.06f * progress
                                    scaleX = s
                                    scaleY = s
                                    alpha = progress
                                }
                                .shadow(32.dp, shape, ambientColor = accent.color, spotColor = Color.Black)
                                .border(1.dp, Color(0x1FFFFFFF), shape),
                            shape = shape,
                        )
                    }
                    if (coverDir > 0 && prevMeta != null) {
                        Cover(
                            prevMeta.artworkUri,
                            side,
                            modifier = Modifier
                                .graphicsLayer {
                                    val o = coverOffset.value
                                    val progress = (abs(o) / coverStep).coerceIn(0f, 1f)
                                    translationX = o - coverStep
                                    val s = 0.94f + 0.06f * progress
                                    scaleX = s
                                    scaleY = s
                                    alpha = progress
                                }
                                .shadow(32.dp, shape, ambientColor = accent.color, spotColor = Color.Black)
                                .border(1.dp, Color(0x1FFFFFFF), shape),
                            shape = shape,
                        )
                    }
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f).clipToBounds()) {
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
                HeartButton(current, circle = true)
                CircleIcon(R.drawable.ic_radio, "Bu şarkıdan radyo", size = 40.dp, iconSize = 19.dp, tint = VynzColors.Text, enabled = current != null) {
                    current?.let {
                        p.c.startRadio(it)
                        android.widget.Toast.makeText(context, "Radyo: ${it.title}", android.widget.Toast.LENGTH_SHORT).show()
                    }
                }
                CircleIcon(R.drawable.ic_lyrics, "Sözler", size = 40.dp, iconSize = 19.dp, tint = VynzColors.Text, onClick = onLyrics)
            }
            Spacer(Modifier.height(14.dp))
            Scrubber(p, trackHeight = 4.dp)
            TimeRow(p)
            Spacer(Modifier.height(6.dp))
            Transport(p)
            // Sıra çekmecesinin kapalı hâli (Sıradaki kartı) için yer.
            Spacer(Modifier.height(QUEUE_PEEK + 10.dp))
        }
        QueueDrawer(p, queue, maxHeight, onMenu)
    }
}

@Composable
private fun NowPlayingTitles(meta: MediaMetadata, modifier: Modifier = Modifier) {
    Column(modifier.fillMaxWidth()) {
        Text(
            meta.titleText,
            fontFamily = VynzFonts.Display,
            fontSize = 22.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = (-0.025).em,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            meta.artistText,
            fontSize = 14.sp,
            color = VynzColors.TextSecondary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 3.dp),
        )
    }
}

private val QUEUE_PEEK = 76.dp

/**
 * Sıra çekmecesi. Kapalıyken yalnız "Sıradaki" kartı görünür; yukarı sürükleyince ya da
 * dokununca parmağı izleyerek açılır, kart çekmecenin başlığı olur. Açıkken liste kendi içinde
 * kayar; liste en üstteyken aşağı sürüklemek çekmeceyi kapatır.
 */
@Composable
private fun BoxScope.QueueDrawer(p: PlayerUi, q: PlayerSheet, screen: Dp, onMenu: (MenuTarget) -> Unit) {
    val density = LocalDensity.current
    val insets = WindowInsets.safeDrawing.asPaddingValues()
    val bottom = insets.calculateBottomPadding() + 14.dp
    val topGap = insets.calculateTopPadding() + 56.dp
    // Kapalı: kart altta. Açık: üstte başlık satırının altından başlar.
    val travel = screen - topGap - QUEUE_PEEK - bottom
    q.height = with(density) { travel.toPx() }.coerceAtLeast(1f)
    val list = rememberLazyListState()
    val next = p.upNext.getOrNull(1)?.second?.toTrack()
    val shape = RoundedCornerShape(22.dp)
    // Liste en üstteyken aşağı çekiş ve yarı açıkken her çekiş çekmeceye gider.
    val nested = remember(q) {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                val v = q.progress.value
                return if (source == NestedScrollSource.UserInput && v > 0f && v < 1f) {
                    q.drag(available.y); available.copy(x = 0f)
                } else Offset.Zero
            }

            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                return if (source == NestedScrollSource.UserInput && available.y > 0f) {
                    q.dragStart(); q.drag(available.y); available.copy(x = 0f)
                } else Offset.Zero
            }

            override suspend fun onPreFling(available: Velocity): Velocity {
                val v = q.progress.value
                return if (v > 0f && v < 1f) { q.settle(available.y); available } else Velocity.Zero
            }
        }
    }
    LaunchedEffect(q.isOpen) {
        if (q.isOpen) list.scrollToItem(0)
    }
    Column(
        Modifier
            .align(Alignment.BottomCenter)
            .padding(start = 12.dp, end = 12.dp, bottom = bottom)
            .fillMaxWidth()
            .height(QUEUE_PEEK + travel * q.progress.value)
            .clip(shape)
            .background(Color(0xF013151C))
            .border(1.dp, Color(0x1AFFFFFF), shape),
    ) {
        // Başlık: Sıradaki kartı. Sürüklenir, dokununca açılır/kapanır.
        Row(
            Modifier
                .fillMaxWidth()
                .height(QUEUE_PEEK)
                .sheetDrag(q)
                .clickable(onClickLabel = if (q.isOpen) "Sırayı kapat" else "Sırayı aç") { if (q.isOpen) q.close() else q.open() }
                .padding(start = 12.dp, end = 8.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (next != null) {
                Cover(next.thumb, 52.dp, modifier = Modifier.border(1.dp, Color(0x1AFFFFFF), RoundedCornerShape(10.dp)), shape = RoundedCornerShape(10.dp))
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text("Sıradaki", fontSize = 11.sp, fontWeight = FontWeight.Bold, letterSpacing = 0.06.em, color = VynzColors.TextMuted)
                    Text(next.title, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(next.artist, fontSize = 13.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            } else {
                Text("Sırada başka şarkı yok", fontSize = 14.sp, color = VynzColors.TextSecondary, modifier = Modifier.weight(1f))
            }
            Icon(
                painterResource(if (q.isOpen) R.drawable.ic_chevron_down else R.drawable.ic_queue),
                contentDescription = null,
                tint = VynzColors.TextSecondary,
                modifier = Modifier.padding(10.dp).size(22.dp),
            )
        }
        if (q.visible) {
            HorizontalDivider(color = VynzColors.Border)
            LazyColumn(state = list, modifier = Modifier.fillMaxSize().nestedScroll(nested).graphicsLayer { alpha = q.progress.value }) {
                items(p.upNext, key = { (i, it) -> "$i-${it.mediaId}" }) { (i, item) ->
                    val t = item.toTrack()
                    TrackRow(t, playing = i == p.c.currentMediaItemIndex, active = p.playing, onLongClick = { onMenu(MenuTarget(t, i)) }) { p.c.seekTo(i, 0) }
                }
            }
        }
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
    Box(
        modifier
            .fillMaxWidth()
            .height(28.dp)
            .onSizeChanged { width = it.width.toFloat().coerceAtLeast(1f) }
            .semantics {
                contentDescription = "Şarkı konumu"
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
            if (p.shuffle) "Karıştırmayı kapat" else "Karıştır",
            tint = if (p.shuffle) accent else VynzColors.TextSecondary,
        ) { p.c.shuffleModeEnabled = !p.shuffle }
        IconTap(R.drawable.ic_skip_previous, "Önceki", size = 28.dp) { p.c.seekToPrevious() }
        Box(
            Modifier
                .size(66.dp)
                .shadow(16.dp, CircleShape, spotColor = Color.Black)
                .clip(CircleShape)
                .background(VynzColors.Text)
                .clickable(role = Role.Button) { p.toggle() },
            contentAlignment = Alignment.Center,
        ) {
            PlayPauseIcon(p, 28.dp, tint = VynzColors.OnPrimary)
        }
        IconTap(R.drawable.ic_skip_next, "Sonraki", size = 28.dp, enabled = p.c.hasNextMediaItem()) { p.c.seekToNext() }
        IconTap(
            if (p.repeat == Player.REPEAT_MODE_ONE) R.drawable.ic_repeat_one else R.drawable.ic_repeat,
            when (p.repeat) {
                Player.REPEAT_MODE_OFF -> "Tekrarla"
                Player.REPEAT_MODE_ALL -> "Bu şarkıyı tekrarla"
                else -> "Tekrarı kapat"
            },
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

/** Çalma sırası çekmecesi: çalma sırasıyla; dokununca o parçaya geçer, uzun basınca menü. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QueueSheet(p: PlayerUi, onMenu: (MenuTarget) -> Unit, onDismiss: () -> Unit) {
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = state, containerColor = VynzColors.Floating) {
        Text("Sıra", style = androidx.compose.material3.MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 18.dp, bottom = 8.dp))
        LazyColumn(Modifier.fillMaxWidth().navigationBarsPadding()) {
            items(p.upNext, key = { (i, it) -> "$i-${it.mediaId}" }) { (i, item) ->
                val t = item.toTrack()
                TrackRow(t, playing = i == p.c.currentMediaItemIndex, active = p.playing, onLongClick = { onMenu(MenuTarget(t, i)) }) { p.c.seekTo(i, 0) }
            }
        }
    }
}
