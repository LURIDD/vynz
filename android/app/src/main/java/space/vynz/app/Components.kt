package space.vynz.app

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import space.vynz.ffi.Card
import space.vynz.ffi.Shelf
import space.vynz.ffi.Track

@Composable
fun Cover(url: Any?, size: Dp, modifier: Modifier = Modifier, shape: Shape = RoundedCornerShape(8.dp)) {
    AsyncImage(
        model = url,
        contentDescription = null,
        contentScale = ContentScale.Crop,
        modifier = modifier.size(size).clip(shape).background(VynzColors.Raised),
    )
}

@Composable
fun TrackRow(t: Track, playing: Boolean = false, index: Int? = null, onLongClick: (() -> Unit)? = null, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().combinedClickable(onLongClick = onLongClick, onClick = onClick).padding(horizontal = 16.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (index != null) {
            Text(
                "$index",
                Modifier.width(28.dp),
                style = MaterialTheme.typography.bodyMedium,
                color = if (playing) VynzColors.Live else VynzColors.TextMuted,
            )
        } else {
            Cover(t.thumb, 48.dp)
            Spacer(Modifier.width(12.dp))
        }
        Column(Modifier.weight(1f)) {
            Text(
                t.title,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodyLarge,
                color = if (playing) VynzColors.Live else MaterialTheme.colorScheme.onSurface,
            )
            Text(
                listOf(t.artist, t.album).filter { it.isNotEmpty() }.joinToString(" · "),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (t.duration > 0) {
            Spacer(Modifier.width(8.dp))
            Text(clock(t.duration), style = MaterialTheme.typography.bodySmall, color = VynzColors.TextMuted)
        }
    }
}

@Composable
fun SectionTitle(text: String, modifier: Modifier = Modifier, action: (@Composable () -> Unit)? = null) {
    Row(modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 20.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(text, Modifier.weight(1f), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
        action?.invoke()
    }
}

/**
 * Yatay raf: diğer kartlar detay sayfası açar; şarkı kartı masaüstündeki gibi o şarkıyı ve
 * radyosunu çalar, uzun basınca şarkı menüsü açılır.
 */
@Composable
fun ShelfRow(shelf: Shelf, actions: Actions) {
    SectionTitle(shelf.title)
    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        itemsIndexed(shelf.cards, key = { _, c -> "c" + c.key }) { _, c -> CardTile(c) { actions.open(c) } }
        itemsIndexed(shelf.tracks, key = { _, t -> "t" + t.id }) { _, t ->
            Tile(t.thumb, t.title, t.artist, RoundedCornerShape(8.dp), onLongClick = { actions.menu(t, null) }) { actions.playOne(t) }
        }
    }
}

@Composable
fun CardTile(c: Card, onClick: () -> Unit) {
    val artist = c.kind == "artist"
    Tile(c.thumb, c.title, c.sub, if (artist) CircleShape else RoundedCornerShape(8.dp), center = artist, onClick = onClick)
}

@Composable
private fun Tile(thumb: String, title: String, sub: String, shape: Shape, center: Boolean = false, onLongClick: (() -> Unit)? = null, onClick: () -> Unit) {
    Column(
        Modifier.width(TILE).clip(RoundedCornerShape(10.dp)).combinedClickable(onLongClick = onLongClick, onClick = onClick),
        horizontalAlignment = if (center) Alignment.CenterHorizontally else Alignment.Start,
    ) {
        Cover(thumb, TILE, shape = shape)
        Spacer(Modifier.height(6.dp))
        Text(title, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium)
        if (sub.isNotEmpty()) {
            Text(sub, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

private val TILE = 144.dp

@Composable
fun HeartButton(t: Track?, modifier: Modifier = Modifier) {
    val likes by Library.likes.collectAsState()
    val liked = t != null && likes.any { it.id == t.id }
    IconButton(onClick = { t?.let(Library::toggleLike) }, enabled = t != null, modifier = modifier) {
        Icon(
            painterResource(if (liked) R.drawable.ic_heart_filled else R.drawable.ic_heart),
            contentDescription = if (liked) "Beğeniyi kaldır" else "Beğen",
            tint = if (liked) VynzColors.Live else MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(22.dp),
        )
    }
}

@Composable
fun Loading(modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().padding(32.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
}

@Composable
fun ErrorBox(message: String, onRetry: () -> Unit) {
    Column(Modifier.fillMaxWidth().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Text(message, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
        TextButton(onClick = onRetry) { Text("Yeniden dene") }
    }
}

/** Alt çubuk: çalan parça ve oynat/duraklat. Dokununca tam ekran açılır. */
@Composable
fun MiniPlayer(p: PlayerUi, onOpen: () -> Unit) {
    if (!p.hasItem) return
    Column(Modifier.fillMaxWidth().background(VynzColors.Floating).clickable(onClick = onOpen)) {
        val frac = if (p.duration > 0) (p.position / p.duration).coerceIn(0f, 1f) else 0f
        LinearProgressIndicator(
            progress = { frac },
            modifier = Modifier.fillMaxWidth().height(2.dp),
            color = VynzColors.Live,
            trackColor = Color.Transparent,
            drawStopIndicator = {},
        )
        Row(Modifier.padding(start = 12.dp, end = 4.dp, top = 8.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Cover(p.meta.artworkUri, 44.dp, shape = RoundedCornerShape(6.dp))
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(p.meta.titleText, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyLarge)
                Text(p.meta.artistText, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            HeartButton(p.c.currentMediaItem?.toTrack())
            IconButton(onClick = { p.toggle() }) { PlayPauseIcon(p, 26.dp) }
            IconButton(onClick = { p.c.seekToNext() }, enabled = p.c.hasNextMediaItem()) {
                Icon(painterResource(R.drawable.ic_skip_next), contentDescription = "Sonraki")
            }
        }
    }
}

@Composable
fun PlayPauseIcon(p: PlayerUi, size: Dp, tint: Color = MaterialTheme.colorScheme.onSurface) {
    when {
        p.buffering -> CircularProgressIndicator(Modifier.size(size * 0.8f), strokeWidth = 2.dp, color = tint)
        p.playing -> Icon(painterResource(R.drawable.ic_pause), contentDescription = "Duraklat", tint = tint, modifier = Modifier.size(size))
        else -> Icon(painterResource(R.drawable.ic_play), contentDescription = "Oynat", tint = tint, modifier = Modifier.size(size))
    }
}

fun clock(secs: Float): String {
    val s = secs.toInt()
    return when {
        s <= 0 -> "0:00"
        s >= 3600 -> "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60)
        else -> "%d:%02d".format(s / 60, s % 60)
    }
}
