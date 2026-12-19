package space.vynz.app

import android.content.Context
import android.widget.Toast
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import space.vynz.ffi.Track

/** Bayt boyutunu okunabilir biçime çevirir (MB / GB). */
fun formatBytes(context: Context, bytes: Long): String {
    val locale = AppLocale.effectiveLocale(context)
    val mb = bytes / 1_048_576.0
    return if (mb >= 1024.0) {
        String.format(locale, "%.2f GB", mb / 1024.0)
    } else {
        String.format(locale, "%.1f MB", mb)
    }
}

/** Hata türünü yerelleştirilmiş kısa açıklamaya çevirir. */
@Composable
private fun errorLabel(f: FailedDownload): String = when (f.kind) {
    DownloadErrorKind.AGE_RESTRICTED -> stringResource(R.string.downloads_error_age)
    DownloadErrorKind.UNAVAILABLE -> stringResource(R.string.downloads_error_unavailable)
    DownloadErrorKind.LOW_STORAGE -> stringResource(R.string.downloads_error_storage)
    DownloadErrorKind.NETWORK -> stringResource(R.string.downloads_error_network)
    DownloadErrorKind.INCOMPLETE -> stringResource(R.string.downloads_error_incomplete)
    DownloadErrorKind.OTHER -> stringResource(R.string.downloads_error_other)
}

/**
 * İndirilenler sayfası: çevrimdışı şarkılar, süren indirmeler (ilerleme + iptal),
 * hatalı indirmeler (yeniden dene) ve tek dokunuşla çalma/karıştırma.
 */
@Composable
fun DownloadsScreen(list: LazyListState, actions: Actions, pad: PaddingValues, onBack: () -> Unit) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val downloaded by Downloads.downloaded.collectAsState()
    val queue by Downloads.queue.collectAsState()
    val active by Downloads.active.collectAsState()
    val failed by Downloads.failed.collectAsState()
    val waiting by Downloads.waiting.collectAsState()
    val totalBytes by Downloads.totalBytes.collectAsState()
    val tracks = downloaded.map { it.track }
    val accent = LocalAccent.current.color

    LazyColumn(
        state = list,
        contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()),
        modifier = Modifier.fillMaxSize(),
    ) {
        item {
            Row(
                Modifier
                    .fillMaxWidth()
                    .padding(top = pad.calculateTopPadding())
                    .padding(start = 6.dp, end = 16.dp, top = 4.dp, bottom = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CircleIcon(R.drawable.ic_back, stringResource(R.string.action_back), size = 40.dp, tint = VynzColors.Text, onClick = onBack)
                Spacer(Modifier.width(6.dp))
                Column(Modifier.weight(1f)) {
                    Text(
                        stringResource(R.string.downloads_title),
                        style = MaterialTheme.typography.headlineSmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    val countStr = pluralStringResource(R.plurals.song_count, downloaded.size, downloaded.size)
                    val summary = if (totalBytes > 0L) "$countStr · ${formatBytes(context, totalBytes)}" else countStr
                    Text(summary, fontSize = 12.sp, color = VynzColors.TextMuted)
                }
            }
        }

        if (tracks.isNotEmpty()) {
            item {
                Row(
                    Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 10.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    DownloadActionPill(
                        icon = R.drawable.ic_play,
                        label = stringResource(R.string.library_play_all),
                        primary = true,
                        modifier = Modifier.weight(1f),
                    ) { actions.play(tracks, 0, false) }
                    DownloadActionPill(
                        icon = R.drawable.ic_shuffle,
                        label = stringResource(R.string.action_shuffle),
                        modifier = Modifier.weight(1f),
                    ) { actions.play(tracks, 0, true) }
                }
            }
        }

        if (waiting != null && queue.isNotEmpty()) {
            item(key = "waiting-banner") {
                val shape = RoundedCornerShape(14.dp)
                val msg = when (waiting) {
                    WaitingReason.WIFI_ONLY -> stringResource(R.string.downloads_waiting_wifi_banner)
                    WaitingReason.OFFLINE -> stringResource(R.string.downloads_waiting_offline_banner)
                    null -> ""
                }
                Row(
                    Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 6.dp)
                        .clip(shape)
                        .background(accent.copy(alpha = 0.14f))
                        .border(1.dp, accent.copy(alpha = 0.32f), shape)
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(painterResource(R.drawable.ic_wifi), contentDescription = null, tint = accent, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(10.dp))
                    Text(msg, fontSize = 13.sp, color = VynzColors.Text, modifier = Modifier.weight(1f))
                }
            }
        }

        if (queue.isNotEmpty()) {
            item(key = "sec-active") {
                SectionTitle(stringResource(R.string.downloads_in_progress)) {
                    SmallPill(R.drawable.ic_close, stringResource(R.string.action_cancel)) {
                        Downloads.cancelAll()
                    }
                }
            }
            items(queue, key = { "q-${it.id}" }) { t ->
                val act = active?.takeIf { it.track.id == t.id }
                QueueRow(t, act, waiting) {
                    Downloads.cancel(t.id)
                }
            }
        }

        if (failed.isNotEmpty()) {
            item(key = "sec-failed") { SectionTitle(stringResource(R.string.downloads_failed)) }
            items(failed, key = { "f-${it.track.id}" }) { f ->
                FailedRow(
                    item = f,
                    reason = errorLabel(f),
                    onRetry = { Downloads.retry(f.track) },
                    onDismiss = { Downloads.dismissFailed(f.track.id) },
                )
            }
        }

        if (downloaded.isNotEmpty()) {
            if (queue.isNotEmpty() || failed.isNotEmpty()) {
                item(key = "sec-done") { SectionTitle(stringResource(R.string.downloads_saved_section)) }
            }
            itemsIndexed(downloaded, key = { _, d -> "d-${d.track.id}" }) { i, d ->
                Row(
                    Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.weight(1f)) {
                        TrackRow(
                            t = d.track,
                            playing = d.track.id == actions.currentId(),
                            onLongClick = { actions.menu(d.track, null) },
                        ) { actions.play(tracks, i, false) }
                    }
                    CircleIcon(
                        icon = R.drawable.ic_trash,
                        description = stringResource(R.string.downloads_remove_one),
                        size = 34.dp,
                        iconSize = 16.dp,
                        tint = VynzColors.TextMuted,
                        background = Color.Transparent,
                        border = Color.Transparent,
                        modifier = Modifier.padding(end = 6.dp),
                    ) {
                        Downloads.remove(d.track.id)
                        Toast.makeText(context, resources.getString(R.string.downloads_removed_toast), Toast.LENGTH_SHORT).show()
                    }
                }
            }
        } else if (queue.isEmpty() && failed.isEmpty()) {
            item(key = "empty") {
                Hint(stringResource(R.string.downloads_empty_hint))
            }
        }
    }
}

@Composable
private fun QueueRow(track: Track, active: ActiveDownload?, waiting: WaitingReason?, onCancel: () -> Unit) {
    val accent = LocalAccent.current.color
    val context = LocalContext.current
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(track.thumb, 44.dp, shape = RoundedCornerShape(9.dp))
        Spacer(Modifier.width(11.dp))
        Column(Modifier.weight(1f)) {
            Text(track.title, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
            val sub = when {
                active != null && active.totalBytes > 0L -> {
                    val pct = (active.progress * 100f).toInt().coerceIn(0, 100)
                    "$pct% · ${formatBytes(context, active.downloadedBytes)} / ${formatBytes(context, active.totalBytes)}"
                }
                active != null -> stringResource(R.string.downloads_starting)
                waiting == WaitingReason.WIFI_ONLY -> stringResource(R.string.downloads_waiting_wifi)
                waiting == WaitingReason.OFFLINE -> stringResource(R.string.downloads_waiting_offline)
                else -> stringResource(R.string.downloads_queued)
            }
            Text(sub, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 12.sp, color = VynzColors.TextSecondary)
            if (active != null) {
                Spacer(Modifier.height(5.dp))
                if (active.totalBytes > 0L) {
                    LinearProgressIndicator(
                        progress = { active.progress.coerceIn(0f, 1f) },
                        modifier = Modifier.fillMaxWidth().height(3.dp).clip(RoundedCornerShape(2.dp)),
                        color = accent,
                        trackColor = Color(0x1FFFFFFF),
                    )
                } else {
                    LinearProgressIndicator(
                        modifier = Modifier.fillMaxWidth().height(3.dp).clip(RoundedCornerShape(2.dp)),
                        color = accent,
                        trackColor = Color(0x1FFFFFFF),
                    )
                }
            }
        }
        Spacer(Modifier.width(8.dp))
        CircleIcon(
            icon = R.drawable.ic_close,
            description = stringResource(R.string.downloads_cancel_one),
            size = 34.dp,
            iconSize = 16.dp,
            tint = VynzColors.TextSecondary,
        ) { onCancel() }
    }
}

@Composable
private fun FailedRow(item: FailedDownload, reason: String, onRetry: () -> Unit, onDismiss: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(item.track.thumb, 44.dp, shape = RoundedCornerShape(9.dp))
        Spacer(Modifier.width(11.dp))
        Column(Modifier.weight(1f)) {
            Text(item.track.title, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
            Text(reason, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 12.sp, color = MaterialTheme.colorScheme.error)
        }
        Spacer(Modifier.width(8.dp))
        SmallPill(R.drawable.ic_sync, stringResource(R.string.action_retry), onClick = onRetry)
        Spacer(Modifier.width(4.dp))
        CircleIcon(
            icon = R.drawable.ic_close,
            description = stringResource(R.string.action_cancel),
            size = 34.dp,
            iconSize = 15.dp,
            tint = VynzColors.TextMuted,
            background = Color.Transparent,
            border = Color.Transparent,
        ) { onDismiss() }
    }
}

@Composable
private fun DownloadActionPill(
    icon: Int,
    label: String,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
    onClick: () -> Unit,
) {
    val shape = RoundedCornerShape(999.dp)
    Row(
        modifier
            .height(46.dp)
            .clip(shape)
            .background(if (primary) VynzColors.Text else VynzColors.Surface2)
            .border(1.dp, if (primary) Color.Transparent else Color(0x1FFFFFFF), shape)
            .clickable(role = Role.Button, onClick = onClick),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val c = if (primary) VynzColors.OnPrimary else VynzColors.Text
        Icon(painterResource(icon), contentDescription = null, tint = c, modifier = Modifier.size(16.dp))
        Spacer(Modifier.width(7.dp))
        Text(
            label,
            fontFamily = VynzFonts.Display,
            fontSize = 14.sp,
            fontWeight = if (primary) FontWeight.Bold else FontWeight.SemiBold,
            color = c,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
