package space.vynz.app

import androidx.compose.runtime.remember
import androidx.compose.material3.ripple
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.animation.core.animateFloat
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import space.vynz.ffi.Card
import space.vynz.ffi.Shelf
import space.vynz.ffi.Track

/**
 * Ana sayfa bileşen tipleri: sütunlu liste rafı (YouTube Music `numItemsPerColumn`, 3–4 satır),
 * sıralı liste (trend, popüler sanatçılar) ve öne çıkan kart.
 */

/** Liste rafı: sütunlar yatay kayar, her sütunda `rows` satır; sütun ekranın ~%86'sı. */
@Composable
fun ColumnShelf(shelf: Shelf, actions: Actions) {
    val context = LocalContext.current
    SectionTitle(localizeShelfTitle(context, shelf.title)) { ShelfAllLink(shelf, actions) }
    val rows = shelf.rows.toInt().coerceIn(2, 4)
    val width = (LocalConfiguration.current.screenWidthDp * 0.86f).dp.coerceAtMost(380.dp)
    // Öğeler: şarkılar ya da kartlar (sanatçılar), ortak satır biçiminde.
    val entries: List<Pair<Track?, Card?>> = shelf.tracks.map { it to null } + shelf.cards.map { null to it }
    val columns = entries.withIndex().chunked(rows)
    val state = rememberLazyListState()
    LazyRow(
        Modifier.keepHorizontal(),
        state = state,
        contentPadding = PaddingValues(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        flingBehavior = rememberSnapFlingBehavior(state, SnapPosition.Start),
    ) {
        itemsIndexed(columns, key = { i, _ -> "col$i" }) { _, col ->
            Column(Modifier.width(width), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                col.forEach { (i, e) ->
                    val (t, c) = e
                    val rank = if (shelf.ranked) i + 1 else null
                    when {
                        t != null -> ListRow(
                            t.thumb, t.title, t.artist, rank, circle = false, playing = t.id == actions.currentId(),
                            onLongClick = { actions.menu(t, null) },
                        ) { actions.play(shelf.tracks, shelf.tracks.indexOf(t), false) }
                        c != null -> ListRow(c.thumb, c.title, c.sub, rank, circle = c.kind == "artist", playing = false) { actions.open(c) }
                    }
                }
                // Son sütun kısa kalırsa sütun yüksekliği sabit kalsın (alttaki raf zıplamasın).
                repeat(rows - col.size) { Spacer(Modifier.height(ROW_H + 2.dp)) }
            }
        }
    }
}

internal val ROW_H = 56.dp

@Composable
internal fun ListRow(
    thumb: String,
    title: String,
    sub: String,
    rank: Int?,
    circle: Boolean,
    playing: Boolean,
    onLongClick: (() -> Unit)? = null,
    onClick: () -> Unit,
) {
    val accent = LocalAccent.current.color
    Row(
        Modifier
            .fillMaxWidth()
            .height(ROW_H)
            .clip(RoundedCornerShape(12.dp))
            .background(if (playing) VynzColors.LiveBg else Color.Transparent)
            .combinedClickable(onLongClick = onLongClick, onClick = onClick)
            .padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (rank != null) {
            Text(
                "$rank",
                Modifier.width(26.dp),
                fontFamily = VynzFonts.Mono,
                fontSize = 13.sp,
                fontWeight = FontWeight.SemiBold,
                textAlign = TextAlign.Center,
                color = if (rank <= 3) accent else VynzColors.TextMuted,
            )
            Spacer(Modifier.width(6.dp))
        }
        Cover(thumb, 44.dp, shape = if (circle) CircleShape else RoundedCornerShape(8.dp))
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(title, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, color = if (playing) VynzColors.Live else VynzColors.Text)
            if (sub.isNotEmpty()) Text(sub, fontSize = 13.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (playing) EqBars(Modifier.padding(start = 8.dp, end = 6.dp))
    }
}

/**
 * Öne çıkan kart: ana sayfanın ilk kart rafının ilk öğesi, büyük kapak ve "Çal" düğmesiyle
 * (Atmosfer cam yüzeyi; tasarımdaki editoryal kahraman kartından).
 */
@Composable
fun FeaturedCard(card: Card, kicker: String, actions: Actions) {
    val accent = LocalAccent.current.color
    val shape = RoundedCornerShape(20.dp)
    Row(
        Modifier
            .padding(start = 16.dp, end = 16.dp, top = 18.dp)
            .fillMaxWidth()
            .clip(shape)
            .background(Brush.linearGradient(listOf(accent.copy(alpha = 0.14f), Color(0x0AFFFFFF))))
            .border(1.dp, accent.copy(alpha = 0.24f), shape)
            .clickable(onClickLabel = stringResource(R.string.action_open)) { actions.open(card) }
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val artist = card.kind == "artist"
        Cover(card.thumb, 104.dp, shape = if (artist) CircleShape else RoundedCornerShape(14.dp))
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            // Vynz'in kendi raf adları arayüz dilinde, YouTube Music'ten gelenler içerik dilinde
            // büyütülür (Türkçe arayüzde İngilizce "Low key vibes" -> "LOW KEY VİBES" olmasın).
            val localized = localizeShelfTitle(LocalContext.current, kicker)
            val caseLocale = if (localized != kicker) LocalLocale.current.platformLocale else Core.contentLocale()
            Text(localized.uppercase(caseLocale), fontFamily = VynzFonts.Mono, fontSize = 12.sp, letterSpacing = 0.09.em, color = accent, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Spacer(Modifier.height(4.dp))
            Text(card.title, fontFamily = VynzFonts.Display, fontSize = 16.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.02).em, maxLines = 2, overflow = TextOverflow.Ellipsis, lineHeight = 21.sp)
            if (card.sub.isNotEmpty()) {
                Text(card.sub, fontSize = 12.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 2.dp))
            }
            if (!artist) {
                Row(
                    Modifier
                        .padding(top = 10.dp)
                        .clip(RoundedCornerShape(10.dp))
                        .background(VynzColors.Text)
                        .clickable(role = Role.Button, onClickLabel = stringResource(R.string.action_play)) { actions.playCard(card) }
                        .padding(horizontal = 12.dp, vertical = 7.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(painterResource(R.drawable.ic_play), contentDescription = null, tint = VynzColors.OnPrimary, modifier = Modifier.size(12.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.action_play), fontSize = 12.sp, fontWeight = FontWeight.Bold, color = VynzColors.OnPrimary, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

/**
 * Öne çıkan kartın kaynağı: ilk raftan (index 0) sonraki kart raflarından en fazla bir öğe.
 * Aynı adlı başka bir rafta ya da ilk rafta zaten varsa (veya ilk rafla aynı adlıysa) vitrin atlanır.
 */
fun featuredOf(shelves: List<Shelf>): Pair<Int, Card>? {
    if (shelves.size < 2) return null
    val first = shelves[0]
    for (i in 1 until shelves.size) {
        val shelf = shelves[i]
        if (shelf.rows >= 2u || shelf.cards.size < 3) continue
        if (shelf.title.equals(first.title, ignoreCase = true)) continue
        val card = shelf.cards.first()
        if (card.kind == "artist") continue
        val duplicate = shelves.indices.any { j ->
            j != i && (j == 0 || shelves[j].title.equals(shelf.title, ignoreCase = true)) &&
                shelves[j].cards.any { it.kind == card.kind && it.key == card.key }
        }
        if (duplicate) continue
        return i to card
    }
    return null
}

/**
 * Ana sayfa sahne kartı (Yön B: .b-stage): çalan/duraklatılmış parça ya da uygulama yeni açıldığında
 * "Kaldığın yer" hâli. Kart dokunuşu Şimdi Çalıyor'u açar (ya da geçmişten başlatır); sıra ve
 * "Sıradaki" satırı sıra çekmecesini açar.
 */
@Composable
fun StageCard(
    player: PlayerUi?,
    fallbackTrack: Track?,
    sheet: PlayerSheet,
    onOpenNowPlaying: () -> Unit,
    onOpenQueue: () -> Unit,
    onPlayFallback: (Track) -> Unit,
) {
    val activePlayer = player?.takeIf { it.hasItem }
    if (activePlayer == null && fallbackTrack == null) return

    val accent = LocalAccent.current.color
    val isPlaying = activePlayer != null && activePlayer.playing
    val isPaused = activePlayer != null && !activePlayer.playing && activePlayer.playedInSession
    val pillLabel = stringResource(
        when {
            isPlaying -> R.string.stage_now_playing
            isPaused -> R.string.stage_paused
            else -> R.string.stage_pick_up
        },
    )

    val artwork: Any? = if (activePlayer != null) activePlayer.meta.artworkUri else fallbackTrack!!.thumb
    val title = if (activePlayer != null) activePlayer.meta.titleText else fallbackTrack!!.title
    val artist = if (activePlayer != null) activePlayer.meta.artistText else fallbackTrack!!.artist
    val album = if (activePlayer != null) activePlayer.meta.albumTitle?.toString().orEmpty() else fallbackTrack!!.album
    val subtitle = listOf(artist, album).filter { it.isNotEmpty() }.joinToString(" · ")
    val position = activePlayer?.position ?: 0f
    val duration = activePlayer?.duration ?: 0f
    val showProgress = activePlayer != null && (duration > 0f || position > 0f)
    val queueCount = activePlayer?.upNext?.size ?: 0
    val nextMeta = activePlayer?.upNext?.getOrNull(1)?.second?.mediaMetadata

    val shape = RoundedCornerShape(26.dp)
    val coverShape = RoundedCornerShape(18.dp)

    Column(
        Modifier
            .padding(start = 16.dp, end = 16.dp, top = 10.dp)
            .fillMaxWidth()
            .clip(shape)
            .drawBehind {
                drawRect(Color.White.copy(alpha = 0.045f))
                drawCircle(
                    brush = Brush.radialGradient(
                        0f to accent.copy(alpha = 0.36f),
                        0.72f to Color.Transparent,
                        center = Offset(size.width * 0.20f, size.height * 0.15f),
                        radius = size.width * 0.72f,
                    ),
                    radius = size.width * 0.72f,
                    center = Offset(size.width * 0.20f, size.height * 0.15f),
                )
                drawCircle(
                    brush = Brush.radialGradient(
                        0f to VynzColors.Live.copy(alpha = 0.16f),
                        0.70f to Color.Transparent,
                        center = Offset(size.width * 0.90f, size.height * 0.90f),
                        radius = size.width * 0.65f,
                    ),
                    radius = size.width * 0.65f,
                    center = Offset(size.width * 0.90f, size.height * 0.90f),
                )
            }
            .border(1.dp, Color.White.copy(alpha = 0.12f), shape)
            .clickable(onClickLabel = stringResource(if (activePlayer != null) R.string.stage_open_now_playing else R.string.stage_play_pick_up)) {
                if (activePlayer != null) onOpenNowPlaying() else fallbackTrack?.let(onPlayFallback)
            }
            .padding(16.dp),
    ) {
        // Üst satır: durum hapı + sıra sayısı
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                Modifier
                    .clip(CircleShape)
                    .background(VynzColors.Live.copy(alpha = 0.16f))
                    .border(1.dp, VynzColors.Live.copy(alpha = 0.32f), CircleShape)
                    .padding(horizontal = 9.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (isPlaying || isPaused) {
                    EqBars(animate = isPlaying)
                } else {
                    Icon(
                        painterResource(R.drawable.ic_history),
                        contentDescription = null,
                        tint = VynzColors.Live,
                        modifier = Modifier.size(12.dp),
                    )
                }
                Text(
                    pillLabel,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Bold,
                    color = VynzColors.Live,
                    letterSpacing = 0.03.em,
                )
            }
            if (activePlayer != null && queueCount > 0) {
                Row(
                    Modifier
                        .clip(CircleShape)
                        .clickable(role = Role.Button, onClickLabel = stringResource(R.string.stage_open_queue), onClick = onOpenQueue)
                        .padding(horizontal = 6.dp, vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Icon(
                        painterResource(R.drawable.ic_queue),
                        contentDescription = null,
                        tint = VynzColors.TextSecondary,
                        modifier = Modifier.size(13.dp),
                    )
                    Text(
                        stringResource(R.string.stage_queue_count, queueCount),
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium,
                        color = VynzColors.TextSecondary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }

        Spacer(Modifier.height(12.dp))

        // Ana satır: büyük kapak (+ yuvarlak oynat/duraklat) ve şarkı bilgisi + ilerleme çubuğu
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Box(Modifier.size(92.dp)) {
                Cover(
                    artwork,
                    92.dp,
                    modifier = Modifier
                        .onGloballyPositioned {
                            val b = it.boundsInRoot()
                            if (activePlayer != null && b.left >= 0f && b.bottom > 0f) sheet.miniCover = b
                        }
                        .shadow(14.dp, coverShape, ambientColor = Color.Black, spotColor = Color.Black)
                        .border(1.dp, Color.White.copy(alpha = 0.18f), coverShape),
                    shape = coverShape,
                )
                Box(
                    Modifier
                        .align(Alignment.BottomEnd)
                        .size(44.dp)
                        .clip(CircleShape)
                        .clickable(role = Role.Button, onClickLabel = stringResource(if (isPlaying) R.string.action_pause else R.string.action_play_control)) {
                            if (activePlayer != null) activePlayer.toggle() else fallbackTrack?.let(onPlayFallback)
                        },
                    contentAlignment = Alignment.BottomEnd,
                ) {
                    Box(
                        Modifier
                            .padding(end = 5.dp, bottom = 5.dp)
                            .size(34.dp)
                            .shadow(8.dp, CircleShape, ambientColor = Color.Black, spotColor = Color.Black)
                            .clip(CircleShape)
                            .background(VynzColors.Text.copy(alpha = 0.94f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        if (activePlayer != null) {
                            PlayPauseIcon(activePlayer, 15.dp, tint = VynzColors.OnPrimary)
                        } else {
                            Icon(
                                painterResource(R.drawable.ic_play),
                                contentDescription = stringResource(R.string.action_play_control),
                                tint = VynzColors.OnPrimary,
                                modifier = Modifier.size(15.dp),
                            )
                        }
                    }
                }
            }

            Column(Modifier.weight(1f)) {
                Text(
                    title,
                    fontFamily = VynzFonts.Display,
                    fontWeight = FontWeight.ExtraBold,
                    fontSize = 20.sp,
                    letterSpacing = (-0.025).em,
                    lineHeight = 24.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    color = VynzColors.Text,
                )
                if (subtitle.isNotEmpty()) {
                    Text(
                        subtitle,
                        fontSize = 13.sp,
                        color = VynzColors.TextSecondary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(top = 3.dp),
                    )
                }
                if (showProgress) {
                    val frac = if (duration > 0f) (position / duration).coerceIn(0f, 1f) else 0f
                    Row(
                        Modifier.padding(top = 11.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            clock(position),
                            fontFamily = VynzFonts.Mono,
                            fontSize = 12.sp,
                            color = VynzColors.TextMuted,
                        )
                        Box(
                            Modifier
                                .weight(1f)
                                .height(3.dp)
                                .clip(CircleShape)
                                .background(Color.White.copy(alpha = 0.12f)),
                        ) {
                            Box(
                                Modifier
                                    .fillMaxHeight()
                                    .fillMaxWidth(frac)
                                    .clip(CircleShape)
                                    .background(VynzColors.Text),
                            )
                        }
                        Text(
                            clock(duration),
                            fontFamily = VynzFonts.Mono,
                            fontSize = 12.sp,
                            color = VynzColors.TextMuted,
                        )
                    }
                }
            }
        }

        // Alt satır: sıradaki parça
        if (nextMeta != null) {
            val upNextPrefix = stringResource(R.string.stage_up_next_prefix)
            Spacer(Modifier.height(12.dp))
            HorizontalDivider(color = Color.White.copy(alpha = 0.08f))
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button, onClickLabel = stringResource(R.string.stage_open_queue), onClick = onOpenQueue)
                    .padding(top = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    buildAnnotatedString {
                        withStyle(SpanStyle(color = VynzColors.TextSecondary)) { append("$upNextPrefix ") }
                        withStyle(SpanStyle(color = VynzColors.Text, fontWeight = FontWeight.SemiBold)) {
                            append(nextMeta.titleText)
                        }
                        if (nextMeta.artistText.isNotEmpty()) {
                            withStyle(SpanStyle(color = VynzColors.TextSecondary)) {
                                append(" · ${nextMeta.artistText}")
                            }
                        }
                    },
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Spacer(Modifier.width(8.dp))
                Icon(
                    painterResource(R.drawable.ic_chevron_down),
                    contentDescription = null,
                    tint = VynzColors.TextSecondary.copy(alpha = 0.65f),
                    modifier = Modifier
                        .size(14.dp)
                        .graphicsLayer { rotationZ = -90f },
                )
            }
        }
    }
}

/**
 * İkili karışım kartları (Yön B: .duo-mix): kişisel karışımların ilk ikisi yan yana kare-ımsı
 * iki kart; tek karışım varsa tam genişlik. Üçüncü ve sonraki karışımlar altta sade yatay şeritte.
 */
@Composable
fun PersonalMixCards(mixes: List<Shelf>, actions: Actions) {
    if (mixes.isEmpty()) return
    val pair = mixes.take(2)
    val extra = mixes.drop(2)
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = 16.dp, end = 16.dp, top = 14.dp)
            .height(IntrinsicSize.Max),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        pair.forEachIndexed { idx, shelf ->
            DuoMixCard(
                shelf = shelf,
                isDiscover = idx > 0 || shelf.title == "Yeni keşifler",
                actions = actions,
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight(),
            )
        }
    }
    if (extra.isNotEmpty()) {
        LazyRow(
            Modifier
                .keepHorizontal()
                .padding(top = 10.dp),
            contentPadding = PaddingValues(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            itemsIndexed(extra, key = { i, s -> "mix-extra-$i-${s.title}" }) { _, shelf ->
                val shape = CircleShape
                val displayTitle = localizeShelfTitle(LocalContext.current, shelf.title)
                Row(
                    Modifier
                        .clip(shape)
                        .background(VynzColors.Surface1)
                        .border(1.dp, VynzColors.Border, shape)
                        .clickable(onClickLabel = stringResource(R.string.mix_open_list, displayTitle)) {
                            val key = ShelfStore.put(shelf)
                            actions.open(Card("shelf", key, shelf.title, "", ""))
                        }
                        .padding(start = 6.dp, end = 12.dp, top = 6.dp, bottom = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Cover(shelf.tracks.firstOrNull()?.thumb.orEmpty(), 24.dp, shape = CircleShape)
                    Text(
                        displayTitle,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = VynzColors.Text,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

@Composable
private fun DuoMixCard(shelf: Shelf, isDiscover: Boolean, actions: Actions, modifier: Modifier = Modifier) {
    val accent = LocalAccent.current.color
    val tint = if (isDiscover) VynzColors.Live else accent
    val shape = RoundedCornerShape(20.dp)
    val displayTitle = localizeShelfTitle(LocalContext.current, shelf.title)
    val thumb = shelf.tracks.firstOrNull()?.thumb.orEmpty()
    val artists = shelf.tracks
        .mapNotNull { it.artist.split(',').firstOrNull()?.trim()?.takeIf(String::isNotEmpty) }
        .distinct()
        .take(3)
        .joinToString(", ")
    val trackCountText = pluralStringResource(R.plurals.track_count, shelf.tracks.size, shelf.tracks.size)
    val sub = when {
        artists.isNotEmpty() && isDiscover -> stringResource(R.string.mix_artists_tracks, artists, trackCountText)
        artists.isNotEmpty() -> artists
        else -> trackCountText
    }
    val openList = {
        val key = ShelfStore.put(shelf)
        actions.open(Card("shelf", key, shelf.title, "", ""))
    }
    Column(
        modifier
            .clip(shape)
            .background(
                Brush.linearGradient(
                    listOf(
                        tint.copy(alpha = if (isDiscover) 0.14f else 0.16f),
                        Color.White.copy(alpha = 0.03f),
                    ),
                ),
            )
            .border(1.dp, tint.copy(alpha = if (isDiscover) 0.24f else 0.25f), shape)
            .clickable(onClickLabel = stringResource(R.string.mix_open_list, displayTitle), onClick = openList)
            .padding(12.dp),
        verticalArrangement = Arrangement.Top,
    ) {
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.Top,
        ) {
            Cover(thumb, 48.dp, shape = RoundedCornerShape(8.dp))
            // Dokunma alanı 48 dp; görünen 34 dp daire sağ üst köşede kalır. Dış alan kırpılmaz
            // (daire biçimli kırpma köşedeki daireyi kesiyordu), dokunma dalgası yalnız dairede.
            val playSrc = remember { MutableInteractionSource() }
            Box(
                Modifier
                    .size(48.dp)
                    .clickable(
                        interactionSource = playSrc,
                        indication = null,
                        role = Role.Button,
                        onClickLabel = stringResource(R.string.mix_play, displayTitle),
                    ) {
                        actions.play(shelf.tracks, -1, false)
                    },
                contentAlignment = Alignment.TopEnd,
            ) {
                Box(
                    Modifier
                        .size(34.dp)
                        .clip(CircleShape)
                        .background(Color.White.copy(alpha = 0.92f))
                        .indication(playSrc, ripple()),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        painterResource(R.drawable.ic_play),
                        contentDescription = null,
                        tint = VynzColors.OnPrimary,
                        modifier = Modifier.size(14.dp),
                    )
                }
            }
        }
        Spacer(Modifier.height(10.dp))
        Column {
            Text(
                stringResource(if (isDiscover) R.string.mix_kicker_discover else R.string.mix_kicker_personal),
                fontSize = 12.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = 0.08.em,
                color = if (isDiscover) VynzColors.Live else accent.copy(alpha = 0.95f),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                displayTitle,
                fontFamily = VynzFonts.Display,
                fontSize = 16.sp,
                fontWeight = FontWeight.Bold,
                letterSpacing = (-0.02).em,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                color = VynzColors.Text,
                modifier = Modifier.padding(top = 2.dp),
            )
            Text(
                sub,
                fontSize = 13.sp,
                lineHeight = 17.sp,
                color = VynzColors.TextSecondary,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(top = 2.dp),
            )
        }
    }
}

/** Ana sayfa yüklenirken raf iskeletleri: başlık çizgisi ve kart yer tutucuları, hafif parıltıyla. */
@Composable
fun SkeletonShelves() {
    val t = androidx.compose.animation.core.rememberInfiniteTransition(label = "iskelet")
    val a by t.animateFloat(
        0.05f, 0.11f,
        androidx.compose.animation.core.infiniteRepeatable(
            androidx.compose.animation.core.tween(900),
            androidx.compose.animation.core.RepeatMode.Reverse,
        ),
        label = "parıltı",
    )
    val fill = Color.White.copy(alpha = a)
    val loadingDesc = stringResource(R.string.loading)
    Column(Modifier.loadingSemantics(loadingDesc)) {
        repeat(3) {
            Box(Modifier.padding(start = 16.dp, top = 26.dp, bottom = 12.dp).size(140.dp, 18.dp).clip(RoundedCornerShape(6.dp)).background(fill))
            Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                repeat(3) {
                    Column {
                        Box(Modifier.size(140.dp).clip(RoundedCornerShape(14.dp)).background(fill))
                        Box(Modifier.padding(top = 10.dp).size(110.dp, 13.dp).clip(RoundedCornerShape(4.dp)).background(fill))
                        Box(Modifier.padding(top = 6.dp).size(80.dp, 11.dp).clip(RoundedCornerShape(4.dp)).background(fill))
                    }
                }
            }
        }
    }
}

private fun Modifier.loadingSemantics(desc: String) = this.then(Modifier.clearAndSetSemantics { contentDescription = desc })

/**
 * Sahne kartının yerine, hiçbir şey çalmıyorken ve dinleme geçmişi yokken (ilk açılış): kişisel
 * karışım hazırsa önizlemedeki "Senin için karışım hazır" kartı, değilse "Bir şarkıyla başla".
 * Sahne kartıyla aynı yeri ve görünümü paylaşır; çalma başlayınca yerini sahne kartı alır.
 */
@Composable
fun StartCard(mix: Shelf?, actions: Actions) {
    val context = LocalContext.current
    val accent = LocalAccent.current.color
    val shape = RoundedCornerShape(26.dp)
    val picked = GENRES.filter { it.first in Taste.genres }.map { context.getString(it.second) }
    val subtitle = when {
        mix != null && picked.isNotEmpty() -> stringResource(R.string.start_sub_genres, picked.take(3).joinToString(", "))
        mix != null -> stringResource(R.string.start_sub_generic)
        else -> stringResource(R.string.start_sub_empty)
    }
    Column(
        Modifier
            .padding(start = 16.dp, end = 16.dp, top = 10.dp)
            .fillMaxWidth()
            .clip(shape)
            .drawBehind {
                drawRect(Color.White.copy(alpha = 0.045f))
                drawCircle(
                    brush = Brush.radialGradient(
                        0f to accent.copy(alpha = 0.36f),
                        0.72f to Color.Transparent,
                        center = Offset(size.width * 0.20f, size.height * 0.15f),
                        radius = size.width * 0.72f,
                    ),
                    radius = size.width * 0.72f,
                    center = Offset(size.width * 0.20f, size.height * 0.15f),
                )
            }
            .border(1.dp, Color.White.copy(alpha = 0.12f), shape)
            .padding(16.dp),
    ) {
        Text(
            stringResource(R.string.start_label), fontSize = 12.sp, fontWeight = FontWeight.Bold,
            letterSpacing = 0.12.em, color = accent,
        )
        Spacer(Modifier.height(10.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            val thumbs = mix?.tracks?.map { it.thumb }?.filter { it.isNotEmpty() }?.distinct()?.take(3).orEmpty()
            if (thumbs.isNotEmpty()) {
                // Üç kapak üst üste, hafif açılı: karışımın içinden
                Box(Modifier.size(width = 104.dp, height = 88.dp)) {
                    thumbs.forEachIndexed { i, url ->
                        Cover(
                            url, 72.dp, shape = RoundedCornerShape(14.dp),
                            modifier = Modifier
                                .offset(x = (i * 16).dp, y = (if (i == 1) 0 else 8).dp)
                                .graphicsLayer { rotationZ = listOf(-6f, 0f, 6f)[i]; alpha = if (i == thumbs.lastIndex) 1f else 0.85f },
                        )
                    }
                }
                Spacer(Modifier.width(14.dp))
            }
            Column(Modifier.weight(1f)) {
                Text(
                    stringResource(if (mix != null) R.string.start_title_mix else R.string.start_title_empty),
                    fontSize = 22.sp, lineHeight = 27.sp, fontWeight = FontWeight.ExtraBold, color = VynzColors.Text,
                )
                Spacer(Modifier.height(4.dp))
                Text(subtitle, fontSize = 13.sp, lineHeight = 18.sp, color = VynzColors.TextSecondary, maxLines = 3, overflow = TextOverflow.Ellipsis)
            }
        }
        Spacer(Modifier.height(14.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            if (mix != null) {
                Row(
                    Modifier.height(44.dp).clip(CircleShape).background(VynzColors.Text)
                        .clickable(role = Role.Button) { actions.play(mix.tracks, -1, false) }
                        .padding(horizontal = 18.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(painterResource(R.drawable.ic_play), null, Modifier.size(18.dp), tint = Color.Black)
                    Text(stringResource(R.string.start_play_mix), fontSize = 15.sp, fontWeight = FontWeight.Bold, color = Color.Black)
                }
            }
            Row(
                Modifier.height(44.dp).clip(CircleShape)
                    .background(if (mix == null) VynzColors.Text else Color.White.copy(alpha = 0.08f))
                    .clickable(role = Role.Button) { actions.openSearch() }
                    .padding(horizontal = 18.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                val fg = if (mix == null) Color.Black else VynzColors.Text
                Icon(painterResource(R.drawable.ic_search), null, Modifier.size(18.dp), tint = fg)
                Text(stringResource(R.string.start_search), fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = fg)
            }
        }
    }
}
