package space.vynz.app

import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.media3.common.Player
import coil3.compose.AsyncImage

/** Tam ekran çalan parça: kapak, sarma, denetimler, karıştır/tekrar ve sıra. */
@Composable
fun NowPlaying(p: PlayerUi, onMenu: (MenuTarget) -> Unit, onClose: () -> Unit) {
    val list = rememberLazyListState()
    val context = LocalContext.current
    val current = p.c.currentMediaItem?.toTrack()
    Box(
        Modifier
            .fillMaxSize()
            .background(Brush.verticalGradient(listOf(VynzColors.Raised, VynzColors.Canvas, VynzColors.Canvas))),
    ) {
        LazyColumn(state = list, modifier = Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
            item {
                Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = onClose) { Icon(painterResource(R.drawable.ic_chevron_down), contentDescription = "Kapat") }
                    Text(
                        "Şimdi çalıyor",
                        Modifier.weight(1f),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (current != null) {
                        // Masaüstündeki "çalandan radyo": çalan şarkı sürer, sıranın gerisi radyo olur.
                        IconButton(onClick = {
                            p.c.startRadio(current)
                            Toast.makeText(context, "Radyo: ${current.title}", Toast.LENGTH_SHORT).show()
                        }) {
                            Icon(painterResource(R.drawable.ic_radio), contentDescription = "Bu şarkıdan radyo")
                        }
                        IconButton(onClick = { context.shareText(ShareLinks.track(current.id)) }) {
                            Icon(painterResource(R.drawable.ic_share), contentDescription = "Paylaş")
                        }
                    }
                }
            }
            item {
                AsyncImage(
                    model = p.meta.artworkUri,
                    contentDescription = null,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier
                        .padding(horizontal = 28.dp, vertical = 16.dp)
                        .fillMaxWidth()
                        .aspectRatio(1f)
                        .clip(RoundedCornerShape(16.dp))
                        .background(VynzColors.Raised),
                )
            }
            item {
                Row(Modifier.padding(start = 28.dp, end = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(p.meta.titleText, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        Text(p.meta.artistText, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    HeartButton(p.c.currentMediaItem?.toTrack())
                }
            }
            item { Seek(p) }
            item { Controls(p) }
            item {
                Text(
                    "Sıradaki",
                    Modifier.padding(start = 16.dp, top = 24.dp, bottom = 8.dp),
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                )
            }
            items(p.upNext, key = { (i, it) -> "$i-${it.mediaId}" }) { (i, item) ->
                val t = item.toTrack()
                TrackRow(t, playing = i == p.c.currentMediaItemIndex, onLongClick = { onMenu(MenuTarget(t, i)) }) { p.c.seekTo(i, 0) }
            }
        }
    }
}

@Composable
private fun Seek(p: PlayerUi) {
    val max = p.duration.coerceAtLeast(1f)
    Column(Modifier.padding(horizontal = 20.dp, vertical = 8.dp)) {
        Slider(
            value = p.position.coerceIn(0f, max),
            onValueChange = { p.dragging = true; p.position = it },
            onValueChangeFinished = { p.c.seekTo((p.position * 1000).toLong()); p.dragging = false },
            valueRange = 0f..max,
            enabled = p.duration > 0,
            colors = SliderDefaults.colors(thumbColor = VynzColors.Text, activeTrackColor = VynzColors.Text, inactiveTrackColor = VynzColors.Border),
        )
        Row(Modifier.padding(horizontal = 4.dp)) {
            Text(clock(p.position), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.weight(1f))
            Text(clock(p.duration), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun Controls(p: PlayerUi) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp),
        horizontalArrangement = Arrangement.SpaceEvenly,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = { p.c.shuffleModeEnabled = !p.shuffle }) {
            Icon(
                painterResource(R.drawable.ic_shuffle),
                contentDescription = if (p.shuffle) "Karıştırmayı kapat" else "Karıştır",
                tint = if (p.shuffle) VynzColors.Live else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        IconButton(onClick = { p.c.seekToPrevious() }, modifier = Modifier.size(56.dp)) {
            Icon(painterResource(R.drawable.ic_skip_previous), contentDescription = "Önceki", modifier = Modifier.size(32.dp))
        }
        FilledIconButton(
            onClick = { p.toggle() },
            modifier = Modifier.size(72.dp),
            shape = CircleShape,
            colors = IconButtonDefaults.filledIconButtonColors(containerColor = VynzColors.Text, contentColor = VynzColors.Canvas),
        ) {
            PlayPauseIcon(p, 34.dp, tint = VynzColors.Canvas)
        }
        IconButton(onClick = { p.c.seekToNext() }, modifier = Modifier.size(56.dp)) {
            Icon(painterResource(R.drawable.ic_skip_next), contentDescription = "Sonraki", modifier = Modifier.size(32.dp))
        }
        IconButton(onClick = { p.cycleRepeat() }) {
            Icon(
                painterResource(if (p.repeat == Player.REPEAT_MODE_ONE) R.drawable.ic_repeat_one else R.drawable.ic_repeat),
                contentDescription = when (p.repeat) {
                    Player.REPEAT_MODE_OFF -> "Tekrarla"
                    Player.REPEAT_MODE_ALL -> "Tek parçayı tekrarla"
                    else -> "Tekrarı kapat"
                },
                tint = if (p.repeat != Player.REPEAT_MODE_OFF) VynzColors.Live else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    Spacer(Modifier.height(8.dp))
}
