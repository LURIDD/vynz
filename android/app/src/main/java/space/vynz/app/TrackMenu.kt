package space.vynz.app

import android.widget.Toast
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.media3.session.MediaController
import space.vynz.ffi.Track

/** Menü açılan şarkı; `queueIndex` yalnız sıra listesinden açıldıysa dolu. */
data class MenuTarget(
    val track: Track,
    val queueIndex: Int?,
    val playlist: String? = null,
    val fromNowPlaying: Boolean = false,
)

/** Masaüstündeki şarkı menüsünün karşılığı (src/main.rs menu_action). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TrackMenu(
    target: MenuTarget,
    c: MediaController?,
    onSearchArtist: (String) -> Unit,
    onAddToList: (Track) -> Unit,
    onSleepTimer: (() -> Unit)? = null,
    onUndo: ((String, () -> Unit) -> Unit)? = null,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val t = target.track
    fun done(msg: String? = null) {
        msg?.let { Toast.makeText(context, it, Toast.LENGTH_SHORT).show() }
        onDismiss()
    }
    val accent = LocalAccent.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = false)
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = accent.sheetColor(),
    ) {
        Column(Modifier.verticalScroll(rememberScrollState()).navigationBarsPadding().padding(bottom = 8.dp)) {
            Row(Modifier.padding(horizontal = 20.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Cover(t.thumb, 48.dp)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text(t.title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
                    Text(t.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            HorizontalDivider(color = VynzColors.Border)
            if (c != null) {
                Item(R.drawable.ic_play, "Şimdi çal") { c.playTracks(listOf(t)); done() }
                Item(R.drawable.ic_skip_next, "Sonra çal") { c.playNext(t); done("Sıradaki: ${t.title}") }
                Item(R.drawable.ic_library, "Sıraya ekle") { c.addToQueue(t); done("Sıraya eklendi: ${t.title}") }
                Item(R.drawable.ic_radio, "Radyo başlat") { c.startRadio(t); done("Radyo: ${t.title}") }
            }
            val liked = Library.isLiked(t.id)
            Item(if (liked) R.drawable.ic_heart_filled else R.drawable.ic_heart, if (liked) "Beğeniyi kaldır" else "Beğen") {
                Library.toggleLike(t)
                done(if (liked) "Beğendiklerinden çıkarıldı" else "Beğendiklerine eklendi")
            }
            Item(R.drawable.ic_list_plus, "Listeye ekle") { onDismiss(); onAddToList(t) }
            target.playlist?.let { name ->
                Item(R.drawable.ic_close, "Listeden çıkar") { Playlists.remove(name, t.id); done("\"$name\" listesinden çıkarıldı") }
            }
            val artist = t.artist.split(",", " & ", " ve ").first().trim()
            if (artist.isNotEmpty()) Item(R.drawable.ic_search, "Sanatçıyı ara") { onSearchArtist(artist); done() }
            Item(R.drawable.ic_ban, "Bunu önerme") {
                val wasLiked = Library.isLiked(t.id)
                Dislikes.dislikeTrack(t)
                val res = c?.purgeDisliked()
                val msg = if (res?.pausedEmpty == true) {
                    "Önerilmeyecek: ${t.title} · sırada uygun şarkı kalmadı"
                } else {
                    "Önerilmeyecek: ${t.title}"
                }
                val undo = {
                    Dislikes.undislikeTrack(t.id)
                    if (wasLiked && !Library.isLiked(t.id)) Library.toggleLike(t)
                }
                if (onUndo != null) {
                    onUndo(msg, undo)
                    done()
                } else {
                    done(msg)
                }
            }
            val primary = Dislikes.primaryArtist(t.artist)
            if (primary.isNotEmpty()) {
                Item(R.drawable.ic_ban, "Bu sanatçıyı önerme") {
                    Dislikes.dislikeArtist(primary)
                    val res = c?.purgeDisliked()
                    val msg = when {
                        res?.pausedEmpty == true -> "Önerilmeyecek: $primary · sırada uygun şarkı kalmadı"
                        res != null && res.removed > 0 -> "Önerilmeyecek: $primary · sıradan ${res.removed} şarkı çıkarıldı"
                        else -> "Önerilmeyecek: $primary"
                    }
                    val undo = { Dislikes.undislikeArtist(primary) }
                    if (onUndo != null) {
                        onUndo(msg, undo)
                        done()
                    } else {
                        done(msg)
                    }
                }
            }
            Item(R.drawable.ic_share, "Paylaş") { context.shareText(ShareLinks.track(t.id)); done() }
            if (target.fromNowPlaying && onSleepTimer != null) {
                val sleep by SleepTimer.state.collectAsState()
                val label = if (sleep.active) "Uyku zamanlayıcısı · ${formatSleepShort(sleep)}" else "Uyku zamanlayıcısı"
                Item(R.drawable.ic_sleep, label) {
                    onDismiss()
                    onSleepTimer()
                }
            }
            val qi = target.queueIndex
            if (c != null && qi != null && qi != c.currentMediaItemIndex) {
                Item(R.drawable.ic_close, "Sıradan çıkar") { c.removeMediaItem(qi); done() }
            }
        }
    }
}

@Composable
private fun Item(icon: Int, label: String, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 20.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(painterResource(icon), contentDescription = null, modifier = Modifier.size(22.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Spacer(Modifier.width(16.dp))
        Text(label, style = MaterialTheme.typography.bodyLarge)
    }
}
