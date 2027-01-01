package space.vynz.app

import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import space.vynz.ffi.Card
import space.vynz.ffi.Shelf
import space.vynz.ffi.Track
import android.view.HapticFeedbackConstants
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.remember
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.flow.first
import androidx.compose.runtime.snapshotFlow
import kotlin.math.abs

@Composable
fun Cover(url: Any?, size: Dp, modifier: Modifier = Modifier, shape: Shape = RoundedCornerShape(8.dp)) {
    // Çalan şarkının kapağı Uri, satırlarınki String gelir; inmiş kapak ikisinde de yerelden okunur.
    val covers by Downloads.coverVersion.collectAsState()
    val model = remember(url, covers) {
        if (url == LIKED_COVER) R.drawable.cover_liked else url?.let { Downloads.coverForThumb(it.toString()) } ?: url
    }
    AsyncImage(
        model = model,
        contentDescription = null,
        contentScale = ContentScale.Crop,
        modifier = modifier.size(size).clip(shape).background(VynzColors.Raised),
    )
}

/** Beğendiklerim'in sabit kapağı (res/drawable/cover_liked, masaüstüyle aynı); `Cover` tanır. */
const val LIKED_COVER = "vynz:liked"

/** Cam daire düğme (Atmosfer .icon-circle). */
@Composable
fun CircleIcon(
    icon: Int,
    description: String,
    modifier: Modifier = Modifier,
    size: Dp = 36.dp,
    iconSize: Dp = 18.dp,
    tint: Color = VynzColors.TextSecondary,
    background: Color = VynzColors.Surface1,
    border: Color = VynzColors.Border,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    // Dokunma alanı en az 48 dp; görünen daire `size`.
    Box(
        modifier
            .size(maxOf(size, 48.dp))
            .clip(CircleShape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier.size(size).clip(CircleShape).background(background).border(1.dp, border, CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            Icon(painterResource(icon), contentDescription = description, tint = if (enabled) tint else tint.copy(alpha = 0.4f), modifier = Modifier.size(iconSize))
        }
    }
}

/** Çalıyor göstergesi: üç zıplayan mor çubuk. */
@Composable
fun EqBars(modifier: Modifier = Modifier, color: Color = VynzColors.Live, animate: Boolean = true) {
    val t = rememberInfiniteTransition(label = "eq")
    val phases = listOf(0, 275, 550).map { delay ->
        t.animateFloat(0.45f, 1f, infiniteRepeatable(tween(550, delayMillis = 0), RepeatMode.Reverse, initialStartOffset = androidx.compose.animation.core.StartOffset(delay)), label = "b$delay")
    }
    Row(modifier.height(12.dp), horizontalArrangement = Arrangement.spacedBy(2.dp), verticalAlignment = Alignment.Bottom) {
        listOf(6, 12, 8).forEachIndexed { i, h ->
            val s = if (animate) phases[i].value else 0.6f
            Box(Modifier.width(2.5.dp).height(h.dp).graphicsLayer { scaleY = s; transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0.5f, 1f) }.clip(RoundedCornerShape(2.dp)).background(color))
        }
    }
}

@Composable
fun TrackRow(
    t: Track,
    playing: Boolean = false,
    index: Int? = null,
    active: Boolean = true,
    onLongClick: (() -> Unit)? = null,
    background: Color = Color.Transparent,
    trailing: (@Composable () -> Unit)? = null,
    onClick: () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp, vertical = 2.dp)
            .clip(RoundedCornerShape(13.dp))
            .background(if (playing) VynzColors.LiveBg else background)
            .combinedClickable(onLongClick = onLongClick, onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (index != null) {
            Box(Modifier.width(26.dp), contentAlignment = Alignment.Center) {
                if (playing) EqBars(animate = active)
                else Text("%02d".format(index), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = VynzColors.TextMuted)
            }
            Spacer(Modifier.width(8.dp))
        } else {
            Box {
                Cover(t.thumb, 44.dp, shape = RoundedCornerShape(8.dp))
                if (playing) {
                    Box(Modifier.size(44.dp).clip(RoundedCornerShape(8.dp)).background(Color(0x94090A0D)), contentAlignment = Alignment.Center) {
                        EqBars(animate = active)
                    }
                }
            }
            Spacer(Modifier.width(12.dp))
        }
        Column(Modifier.weight(1f)) {
            Text(
                t.title,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                fontSize = 14.sp,
                fontWeight = FontWeight.SemiBold,
                color = if (playing) VynzColors.Live else VynzColors.Text,
            )
            Text(
                listOf(t.artist, t.album).filter { it.isNotEmpty() }.joinToString(" · "),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                fontSize = 13.sp,
                color = VynzColors.TextSecondary,
                modifier = Modifier.padding(top = 2.dp),
            )
        }
        // Sabit alan: indirme durumu değiştiğinde satır yeniden ölçülmez.
        Box(Modifier.width(20.dp).height(16.dp), contentAlignment = Alignment.Center) { DownloadMarkIcon(t.id) }
        if (t.duration > 0) {
            Spacer(Modifier.width(4.dp))
            Text(clock(t.duration), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = if (playing) VynzColors.Live else VynzColors.TextMuted)
        }
        trailing?.invoke()
    }
}

@Composable
fun SectionTitle(text: String, modifier: Modifier = Modifier, action: (@Composable () -> Unit)? = null) {
    // Üst 20: önceki bölümün alt boşluğuyla birlikte bölüm → bölüm ≈ 32; alt 12: başlık → içerik.
    Row(modifier.fillMaxWidth().padding(start = Space.page, end = Space.s2, top = Space.s5, bottom = Space.s3), verticalAlignment = Alignment.CenterVertically) {
        Text(text, Modifier.weight(1f), style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
        action?.invoke()
    }
}

/**
 * Yatay raf: kart dokunuşu detay sayfası açar, köşedeki oynat rozeti hepsini çalar; şarkı kartı
 * masaüstündeki gibi o şarkıyı ve radyosunu çalar, uzun basınca şarkı menüsü açılır.
 */
@Composable
fun ShelfRow(shelf: Shelf, actions: Actions) {
    if (shelf.rows >= 2u) return ColumnShelf(shelf, actions)
    val context = LocalContext.current
    SectionTitle(localizeShelfTitle(context, shelf.title)) { ShelfAllLink(shelf, actions) }
    LazyRow(Modifier.keepHorizontal(), contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        itemsIndexed(shelf.cards, key = { _, c -> "c" + c.key }) { _, c ->
            CardTile(c, onPlay = if (c.kind == "artist") null else ({ actions.playCard(c) })) { actions.open(c) }
        }
        itemsIndexed(shelf.tracks, key = { _, t -> "t" + t.id }) { _, t ->
            Tile(t.thumb, t.title, t.artist, RoundedCornerShape(16.dp), playing = t.id == actions.currentId(), onLongClick = { actions.menu(t, null) }) { actions.playOne(t) }
        }
    }
}

@Composable
fun CardTile(c: Card, onPlay: (() -> Unit)? = null, onClick: () -> Unit) {
    val artist = c.kind == "artist"
    Tile(c.thumb, c.title, c.sub, if (artist) CircleShape else RoundedCornerShape(16.dp), center = artist, onPlay = onPlay, onClick = onClick)
}

@Composable
private fun Tile(
    thumb: String,
    title: String,
    sub: String,
    shape: Shape,
    center: Boolean = false,
    playing: Boolean = false,
    onPlay: (() -> Unit)? = null,
    onLongClick: (() -> Unit)? = null,
    onClick: () -> Unit,
) {
    Column(
        // Sütun kırpılmaz: yuvarlak alt köşe alt yazının ilk harfini kesiyordu.
        Modifier.width(TILE).combinedClickable(onLongClick = onLongClick, onClick = onClick),
        horizontalAlignment = if (center) Alignment.CenterHorizontally else Alignment.Start,
    ) {
        Box {
            Cover(thumb, TILE, modifier = Modifier.border(1.dp, VynzColors.Border, shape), shape = shape)
            if (playing) {
                Box(Modifier.align(Alignment.BottomEnd).padding(8.dp).size(32.dp).clip(CircleShape).background(Color(0xB8090A0D)), contentAlignment = Alignment.Center) {
                    EqBars()
                }
            } else if (onPlay != null) {
                // Dokunma alanı 48 dp; görünen 32 dp daire eskisi gibi köşeden 8 dp içeride.
                Box(
                    Modifier
                        .align(Alignment.BottomEnd)
                        .size(48.dp)
                        .clip(CircleShape)
                        .clickable(role = Role.Button, onClick = onPlay),
                    contentAlignment = Alignment.Center,
                ) {
                    Box(
                        Modifier.size(32.dp).clip(CircleShape).background(Color(0xB8090A0D)).border(1.dp, Color(0x29FFFFFF), CircleShape),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(painterResource(R.drawable.ic_play), contentDescription = stringResource(R.string.mix_play, title), tint = VynzColors.Text, modifier = Modifier.size(14.dp))
                    }
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        // Metin alanı sabit yükseklikte (başlık 2 satır + alt yazı 1 satır): raf kayarken kart
        // yükseklikleri değişip alttaki raflar zıplamasın.
        Text(
            title, minLines = 2, maxLines = 2, overflow = TextOverflow.Ellipsis,
            fontFamily = VynzFonts.Display, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, lineHeight = 17.sp,
            textAlign = if (center) TextAlign.Center else TextAlign.Start,
        )
        Text(
            sub, minLines = 1, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 12.sp, lineHeight = 16.sp,
            color = VynzColors.TextSecondary, modifier = Modifier.padding(top = 2.dp),
        )
    }
}

private val TILE = 138.dp

@Composable
fun HeartButton(t: Track?, modifier: Modifier = Modifier, circle: Boolean = false) {
    val likes by Library.likes.collectAsState()
    val removedMsg = stringResource(R.string.library_removed_from_liked)
    val liked = t != null && likes.any { it.id == t.id }
    val accent = LocalAccent.current.color
    val desc = stringResource(if (liked) R.string.action_unlike else R.string.action_like)
    val icon = if (liked) R.drawable.ic_heart_filled else R.drawable.ic_heart
    if (circle) {
        CircleIcon(
            icon,
            desc,
            modifier,
            size = 40.dp,
            iconSize = 19.dp,
            tint = accent,
            background = accent.copy(alpha = 0.16f),
            border = accent.copy(alpha = 0.3f),
            enabled = t != null,
        ) { t?.let { Library.heartTap(it, removedMsg) } }
    } else {
        Box(
            modifier.size(48.dp).clip(CircleShape).clickable(enabled = t != null, role = Role.Button) { t?.let { Library.heartTap(it, removedMsg) } },
            contentAlignment = Alignment.Center,
        ) {
            Icon(painterResource(icon), contentDescription = desc, tint = accent, modifier = Modifier.size(20.dp))
        }
    }
}

@Composable
fun Loading(modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().padding(32.dp), contentAlignment = Alignment.Center) {
        CircularProgressIndicator(color = LocalAccent.current.color, strokeWidth = 2.dp)
    }
}

/** Boş durum: sönük ileti ve "Yeniden dene". */
@Composable
fun EmptyBox(message: String, onRetry: () -> Unit) {
    Column(Modifier.fillMaxWidth().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Text(message, color = VynzColors.TextSecondary, style = MaterialTheme.typography.bodyMedium, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
        TextButton(onClick = onRetry) { Text(stringResource(R.string.action_retry), color = VynzColors.Text) }
    }
}

@Composable
fun ErrorBox(message: String, onRetry: () -> Unit) {
    Column(Modifier.fillMaxWidth().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Text(message, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
        TextButton(onClick = onRetry) { Text(stringResource(R.string.action_retry), color = VynzColors.Text) }
    }
}

/**
 * Yüzen mini oynatıcı (Atmosfer .a-mini-player). Dokununca ya da yukarı sürükleyince tam ekran
 * açılır; aşağı kaydırınca oynatıcı kapanır (çalma durur, sıra boşalır).
 */
@Composable
fun MiniPlayer(p: PlayerUi, sheet: PlayerSheet, onClose: () -> Unit, onOpen: () -> Unit) {
    if (!p.hasItem) return
    val accent = LocalAccent.current
    val shape = RoundedCornerShape(22.dp)
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val dismiss = remember { Animatable(0f) }
    val dismissAt = with(density) { 56.dp.toPx() }
    val closeLabel = stringResource(R.string.player_close)
    Box(
        Modifier
            .fillMaxWidth()
            .graphicsLayer {
                translationY = dismiss.value
                alpha = 1f - (dismiss.value / (dismissAt * 2f)).coerceIn(0f, 0.85f)
            }
            .semantics { customActions = listOf(CustomAccessibilityAction(closeLabel) { onClose(); true }) }
            .shadow(14.dp, shape, ambientColor = Color.Black, spotColor = Color.Black)
            .clip(shape)
            .background(Color(0xF213151C))
            .background(accent.color.copy(alpha = 0.06f))
            .border(1.dp, Color(0x1CFFFFFF), shape)
            // Yukarı: çekmece açılır (sheetDrag ile aynı). Çekmece kapalıyken aşağı: kapatma.
            .draggable(
                state = rememberDraggableState { dy ->
                    if (sheet.progress.value == 0f && (dismiss.value > 0f || dy > 0f)) {
                        scope.launch { dismiss.snapTo((dismiss.value + dy).coerceAtLeast(0f)) }
                    } else {
                        sheet.drag(dy)
                    }
                },
                orientation = Orientation.Vertical,
                onDragStarted = { sheet.dragStart() },
                onDragStopped = { v ->
                    if (dismiss.value > 0f) {
                        if (dismiss.value > dismissAt || v > 1600f) {
                            dismiss.animateTo(dismissAt * 2.5f, tween(160))
                            onClose()
                        } else {
                            dismiss.animateTo(0f, spring(dampingRatio = 0.75f, stiffness = Spring.StiffnessMediumLow))
                        }
                    } else {
                        sheet.settle(v)
                    }
                },
            )
            .clickable(onClickLabel = stringResource(R.string.now_playing_open_mini), onClick = onOpen),
    ) {
        // Kalp ve oynat düğmeleri 48 dp: dikey dolgu 2 dp azaldı, mini oynatıcı yüksekliği aynı.
        Row(Modifier.padding(start = 8.dp, end = 4.dp, top = 6.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            SwipeTrack(p, sheet, Modifier.weight(1f))
            HeartButton(remember(p.mediaId, p.meta) { p.c.currentMediaItem?.toTrack() })
            Box(
                Modifier.size(48.dp).clip(CircleShape).clickable(role = Role.Button, onClick = { p.toggle() }),
                contentAlignment = Alignment.Center,
            ) {
                Box(Modifier.size(32.dp).clip(CircleShape).background(VynzColors.Text), contentAlignment = Alignment.Center) {
                    PlayPauseIcon(p, 16.dp, tint = VynzColors.OnPrimary)
                }
            }
        }
        val frac = if (p.duration > 0) (p.position / p.duration).coerceIn(0f, 1f) else 0f
        Box(Modifier.align(Alignment.BottomCenter).padding(horizontal = 12.dp).fillMaxWidth().height(2.dp).clip(RoundedCornerShape(2.dp)).background(Color(0x1AFFFFFF))) {
            Box(Modifier.fillMaxHeight().fillMaxWidth(frac).background(accent.color))
        }
    }
}

/**
 * Mini oynatıcının kayan bölümü: yalnız kapak ve şarkı bilgisi. Sola kaydırma sonraki, sağa
 * kaydırma önceki şarkı; eski bilgi parmakla saydamlaşarak çıkar, yeni bilgi (kapak + yazı)
 * saydamlıktan belirerek ve hafif kayarak girer. Eşik geçilmezse yaylanarak döner. Dış kart,
 * kalp ve oynat düğmesi sabit kalır.
 */
@Composable
private fun SwipeTrack(p: PlayerUi, sheet: PlayerSheet, modifier: Modifier) {
    val scope = rememberCoroutineScope()
    val view = LocalView.current
    val offset = remember { Animatable(0f) }
    var width by remember { mutableIntStateOf(1) }
    val c = p.c
    val next = remember(p.mediaId, p.upNext, p.shuffle, p.repeat) {
        if (c.hasNextMediaItem()) c.getMediaItemAt(c.nextMediaItemIndex).mediaMetadata else null
    }
    val prev = remember(p.mediaId, p.upNext, p.shuffle, p.repeat) {
        if (c.hasPreviousMediaItem()) c.getMediaItemAt(c.previousMediaItemIndex).mediaMetadata else null
    }
    val dir by remember {
        derivedStateOf {
            when {
                offset.value < -0.5f -> -1
                offset.value > 0.5f -> 1
                else -> 0
            }
        }
    }
    fun change(toNext: Boolean) {
        scope.launch {
            view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
            offset.animateTo(if (toNext) -width.toFloat() else width.toFloat(), tween(180))
            val before = p.meta
            if (toNext) c.seekToNextMediaItem() else c.seekToPreviousMediaItem()
            // Komşu bilgi zaten tam yerindeydi; oynatıcı yeni şarkıyı bildirince aynı yerde çizilir.
            withTimeoutOrNull(500) { snapshotFlow { p.meta }.first { it !== before } }
            offset.snapTo(0f)
        }
    }
    val nextLabel = stringResource(R.string.action_next)
    val prevLabel = stringResource(R.string.action_previous)
    Box(
        modifier
            .onSizeChanged { width = it.width.coerceAtLeast(1) }
            .clipToBounds()
            .semantics {
                customActions = buildList {
                    if (next != null) add(CustomAccessibilityAction(nextLabel) { c.seekToNextMediaItem(); true })
                    if (prev != null) add(CustomAccessibilityAction(prevLabel) { c.seekToPreviousMediaItem(); true })
                }
            }
            .draggable(
                state = rememberDraggableState { d ->
                    val v = offset.value + d
                    // Gidilecek şarkı yoksa direnç: bilgi az kayar.
                    val free = (v < 0 && next != null) || (v > 0 && prev != null)
                    val clamped = (offset.value + if (free) d else d * 0.25f)
                        .coerceIn(-width.toFloat(), width.toFloat())
                    scope.launch { offset.snapTo(clamped) }
                },
                orientation = Orientation.Horizontal,
                onDragStopped = { velocity ->
                    val v = offset.value
                    val far = abs(v) > width * 0.3f || abs(velocity) > 1600f
                    when {
                        far && v < 0 && next != null -> change(toNext = true)
                        far && v > 0 && prev != null -> change(toNext = false)
                        else -> scope.launch {
                            offset.animateTo(0f, spring(dampingRatio = 0.72f, stiffness = Spring.StiffnessMediumLow))
                        }
                    }
                },
            ),
    ) {
        TrackInfo(
            p.meta,
            Modifier.graphicsLayer {
                val o = offset.value
                val hasTarget = (o < 0f && next != null) || (o > 0f && prev != null)
                val progress = (abs(o) / width.toFloat()).coerceIn(0f, 1f)
                translationX = o
                alpha = if (hasTarget) (1f - progress * 1.35f).coerceIn(0f, 1f) else 1f
            },
            moving = p.playing,
        ) {
            // Çekmece açılırken bu kapak büyük kapağa uçar (FlyingCover); burada gizlenir.
            Modifier
                .onGloballyPositioned { sheet.miniCover = it.boundsInRoot() }
                .graphicsLayer { alpha = if (sheet.progress.value > 0f) 0f else 1f }
        }
        if (dir < 0 && next != null) {
            TrackInfo(
                next,
                Modifier.graphicsLayer {
                    val progress = (abs(offset.value) / width.toFloat()).coerceIn(0f, 1f)
                    val inP = ((progress - 0.12f) / 0.88f).coerceIn(0f, 1f)
                    alpha = inP
                    translationX = (1f - inP) * (width * 0.28f)
                },
            )
        }
        if (dir > 0 && prev != null) {
            TrackInfo(
                prev,
                Modifier.graphicsLayer {
                    val progress = (abs(offset.value) / width.toFloat()).coerceIn(0f, 1f)
                    val inP = ((progress - 0.12f) / 0.88f).coerceIn(0f, 1f)
                    alpha = inP
                    translationX = -(1f - inP) * (width * 0.28f)
                },
            )
        }
    }
}

/** Sığmayan çalan şarkı adını yavaşça kaydırır; duraklatınca durur. Sistemde animasyon kapalıysa kaymaz. */
fun Modifier.titleMarquee(active: Boolean): Modifier =
    if (active) basicMarquee(iterations = Int.MAX_VALUE, initialDelayMillis = 2400, repeatDelayMillis = 2400) else this

@Composable
private fun TrackInfo(m: androidx.media3.common.MediaMetadata, modifier: Modifier, moving: Boolean = false, cover: () -> Modifier = { Modifier }) {
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Cover(m.artworkUri, 40.dp, cover(), shape = RoundedCornerShape(10.dp))
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Text(m.titleText, Modifier.titleMarquee(moving), maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
            Text(m.artistText, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 12.sp, color = VynzColors.TextSecondary)
        }
    }
}

/** Yüzen gezinme hapı (Atmosfer .a-nav-pill). Seçim vurgusu sayfayla birlikte kayar. */
@Composable
fun NavPill(current: Tab, position: () -> Float, onSelect: (Tab) -> Unit) {
    val shape = RoundedCornerShape(22.dp)
    BoxWithConstraints(
        Modifier
            .fillMaxWidth()
            .shadow(14.dp, shape, ambientColor = Color.Black, spotColor = Color.Black)
            .clip(shape)
            .background(Color(0xF2101218))
            .border(1.dp, Color(0x17FFFFFF), shape)
            .padding(5.dp),
    ) {
        val gap = 4.dp
        val n = Tab.entries.size
        val itemW = (maxWidth - gap * (n - 1)) / n
        val step = with(LocalDensity.current) { (itemW + gap).toPx() }
        Box(
            Modifier
                .matchParentSize()
                .wrapContentWidth(Alignment.Start)
                .width(itemW)
                .graphicsLayer { translationX = position() * step }
                .clip(RoundedCornerShape(17.dp))
                .background(VynzColors.Surface2),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(gap)) {
            Tab.entries.forEach { t ->
                val on = t == current
                Column(
                    Modifier
                        .weight(1f)
                        .clip(RoundedCornerShape(17.dp))
                        .clickable(role = Role.Tab, onClick = { onSelect(t) })
                        .padding(vertical = 7.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Icon(painterResource(t.icon), contentDescription = null, tint = if (on) VynzColors.Text else VynzColors.TextMuted, modifier = Modifier.size(19.dp))
                    Text(
                        stringResource(t.labelRes),
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = if (on) VynzColors.Text else VynzColors.TextMuted,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

/**
 * Yatay rafın artan kaydırmasını yutar: raf ucuna gelince hareket sekme sayfasına geçmez.
 * Sayfa değiştirmek için raf dışından kaydırılır.
 */
fun Modifier.keepHorizontal(): Modifier = nestedScroll(KeepHorizontal)

private object KeepHorizontal : NestedScrollConnection {
    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource) = available.copy(y = 0f)
    override suspend fun onPostFling(consumed: Velocity, available: Velocity) = available.copy(y = 0f)
}

@Composable
fun PlayPauseIcon(p: PlayerUi, size: Dp, tint: Color = MaterialTheme.colorScheme.onSurface) {
    when {
        p.buffering -> CircularProgressIndicator(Modifier.size(size * 0.9f), strokeWidth = 2.dp, color = tint)
        p.playing -> Icon(painterResource(R.drawable.ic_pause), contentDescription = stringResource(R.string.action_pause), tint = tint, modifier = Modifier.size(size))
        else -> Icon(painterResource(R.drawable.ic_play), contentDescription = stringResource(R.string.action_play_control), tint = tint, modifier = Modifier.size(size))
    }
}

/** Ekranın arkasındaki boşluk: kaydırılan içerik yüzen alt bölmenin altında kalmasın. */
@Composable
fun BottomSpace(pad: PaddingValues) {
    Spacer(Modifier.height(pad.calculateBottomPadding() + 12.dp))
}

fun clock(secs: Float): String {
    val s = secs.toInt()
    return when {
        s <= 0 -> "0:00"
        s >= 3600 -> "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60)
        else -> "%d:%02d".format(s / 60, s % 60)
    }
}

/**
 * Alt sayfa (ModalBottomSheet) durum çubuğunun altına girmesin. Material'da sayfanın üst boşluğu
 * kendi konumundan hesaplanıyor: boyu tam çubuğun kenarına denk gelirse konum ile boy birbirini
 * değiştirip duruyor, sayfa "hareket ediyor" sayıldığı için de bütün dokunuşlar yutuluyordu.
 * Boşluk dışarıda ve sabit olunca bu döngü kurulamıyor.
 */
@Composable
fun Modifier.belowStatusBar(): Modifier = windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top))
