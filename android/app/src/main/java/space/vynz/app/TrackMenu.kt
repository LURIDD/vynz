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
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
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
    /** Sanatçı sayfasına git (şarkı, asıl sanatçı adı); null ise öğe görünmez. */
    onGoArtist: ((Track, String) -> Unit)? = null,
    /** Albüm sayfasına git (şarkı, asıl sanatçı adı); null ise öğe görünmez. */
    onGoAlbum: ((Track, String) -> Unit)? = null,
    /** Yalnız çalan şarkı menüsünde: oynatıcıyı tamamen kapat. */
    onClosePlayer: (() -> Unit)? = null,
    onUndo: ((String, () -> Unit) -> Unit)? = null,
    /** Geri alınabilir silme: ileti, geri al, süre dolunca kesinleştir (dosya silme). */
    onUndoCommit: ((String, () -> Unit, () -> Unit) -> Unit)? = null,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val t = target.track
    fun done(msg: String? = null) {
        msg?.let { Toast.makeText(context, it, Toast.LENGTH_SHORT).show() }
        onDismiss()
    }
    /** Geri al çubuğuyla bitir; çubuk yoksa eski davranış (bildirim). */
    fun doneUndo(msg: String, undo: () -> Unit) {
        if (onUndo != null) {
            onUndo(msg, undo)
            onDismiss()
        } else {
            done(msg)
        }
    }
    val accent = LocalAccent.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = false)
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        modifier = Modifier.belowStatusBar(),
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
                Item(R.drawable.ic_play, stringResource(R.string.menu_play_now)) { c.playTracks(listOf(t)); done() }
                Item(R.drawable.ic_skip_next, stringResource(R.string.menu_play_next)) { c.playNext(t); done(resources.getString(R.string.menu_play_next_toast, t.title)) }
                Item(R.drawable.ic_library, stringResource(R.string.menu_add_to_queue)) { c.addToQueue(t); done(resources.getString(R.string.menu_added_to_queue, t.title)) }
                Item(R.drawable.ic_radio, stringResource(R.string.menu_start_radio)) { c.startRadio(t); done(resources.getString(R.string.now_playing_radio_toast, t.title)) }
            }
            val liked = Library.isLiked(t.id)
            Item(if (liked) R.drawable.ic_heart_filled else R.drawable.ic_heart, stringResource(if (liked) R.string.action_unlike else R.string.action_like)) {
                if (liked) {
                    val at = Library.likes.value.indexOfFirst { it.id == t.id }
                    Library.toggleLike(t)
                    doneUndo(resources.getString(R.string.library_removed_from_liked)) { Library.restoreLike(t, at) }
                } else {
                    Library.toggleLike(t)
                    done(resources.getString(R.string.library_added_to_liked))
                }
            }
            val downloadedIds by Downloads.downloadedIds.collectAsState()
            val queue by Downloads.queue.collectAsState()
            val isDownloaded = t.id in downloadedIds
            val isQueued = queue.any { it.id == t.id }
            when {
                isDownloaded -> Item(R.drawable.ic_downloaded, stringResource(R.string.downloads_remove_one)) {
                    val pending = Downloads.removeUndoable(t.id)
                    val msg = resources.getString(R.string.downloads_removed_toast)
                    if (pending != null && onUndoCommit != null) {
                        onUndoCommit(msg, pending.undo, pending.commit)
                        onDismiss()
                    } else {
                        pending?.commit?.invoke()
                        done(msg)
                    }
                }
                isQueued -> Item(R.drawable.ic_close, stringResource(R.string.downloads_cancel_one)) {
                    Downloads.cancel(t.id)
                    done(resources.getString(R.string.downloads_cancelled_toast))
                }
                else -> Item(R.drawable.ic_download, stringResource(R.string.downloads_download_one)) {
                    Downloads.enqueue(listOf(t))
                    val reason = Downloads.currentBlockReason(context)
                    val msg = when (reason) {
                        WaitingReason.WIFI_ONLY -> resources.getString(R.string.downloads_queued_wifi_toast)
                        WaitingReason.OFFLINE -> resources.getString(R.string.downloads_queued_offline_toast)
                        null -> resources.getString(R.string.downloads_started_toast, t.title)
                    }
                    done(msg)
                }
            }
            Item(R.drawable.ic_list_plus, stringResource(R.string.library_add_to_list)) { onDismiss(); onAddToList(t) }
            target.playlist?.let { name ->
                Item(R.drawable.ic_close, stringResource(R.string.menu_remove_from_list)) {
                    val at = Playlists.indexOf(name, t.id)
                    Playlists.remove(name, t.id)
                    doneUndo(resources.getString(R.string.library_removed_from_list, name)) { if (at >= 0) Playlists.insert(name, t, at) }
                }
            }
            val artist = t.artist.split(",", " & ", " ve ").first().trim()
            if (artist.isNotEmpty() && onGoArtist != null) Item(R.drawable.ic_user, stringResource(R.string.menu_go_artist)) { onGoArtist(t, artist); done() }
            if (t.album.isNotEmpty() && onGoAlbum != null) Item(R.drawable.ic_library, stringResource(R.string.menu_go_album)) { onGoAlbum(t, artist); done() }
            if (artist.isNotEmpty()) Item(R.drawable.ic_search, stringResource(R.string.menu_search_artist)) { onSearchArtist(artist); done() }
            Item(R.drawable.ic_ban, stringResource(R.string.menu_dislike_track)) {
                val wasLiked = Library.isLiked(t.id)
                Dislikes.dislikeTrack(t)
                val res = c?.purgeDisliked()
                val msg = if (res?.pausedEmpty == true) {
                    resources.getString(R.string.menu_disliked_empty_toast, t.title)
                } else {
                    resources.getString(R.string.menu_disliked_toast, t.title)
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
                Item(R.drawable.ic_ban, stringResource(R.string.menu_dislike_artist)) {
                    Dislikes.dislikeArtist(primary)
                    val res = c?.purgeDisliked()
                    val msg = when {
                        res?.pausedEmpty == true -> resources.getString(R.string.menu_disliked_empty_toast, primary)
                        res != null && res.removed > 0 -> resources.getQuantityString(R.plurals.disliked_removed_count, res.removed, primary, res.removed)
                        else -> resources.getString(R.string.menu_disliked_toast, primary)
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
            Item(R.drawable.ic_share, stringResource(R.string.action_share)) { context.shareText(ShareLinks.track(t.id)); done() }
            if (target.fromNowPlaying && onSleepTimer != null) {
                val sleep by SleepTimer.state.collectAsState()
                val label = if (sleep.active) stringResource(R.string.menu_sleep_timer_active, formatSleepShort(context, sleep)) else stringResource(R.string.sleep_timer_title)
                Item(R.drawable.ic_sleep, label) {
                    onDismiss()
                    onSleepTimer()
                }
            }
            if (target.fromNowPlaying && onClosePlayer != null) {
                Item(R.drawable.ic_close, stringResource(R.string.player_close)) {
                    onDismiss()
                    onClosePlayer()
                }
            }
            val qi = target.queueIndex
            if (c != null && qi != null && qi != c.currentMediaItemIndex) {
                Item(R.drawable.ic_close, stringResource(R.string.menu_remove_from_queue)) {
                    val item = c.getMediaItemAt(qi)
                    c.removeMediaItem(qi)
                    doneUndo(resources.getString(R.string.menu_removed_from_queue_toast)) {
                        c.addMediaItem(qi.coerceAtMost(c.mediaItemCount), item)
                    }
                }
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
