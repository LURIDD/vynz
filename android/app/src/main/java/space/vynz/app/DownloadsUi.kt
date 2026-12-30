package space.vynz.app

import android.content.Context
import android.widget.Toast
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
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
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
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

/**
 * Şarkının indirme durumu. Satır yalnız kendi durumu değişince yeniden çizilir: ilerleme
 * saniyede birkaç kez gelir ve uzun listedeki bütün satırları çizdirmemeli.
 */
@Composable
fun rememberDownloadMark(id: String): State<DownloadMark> {
    val done = Downloads.downloadedIds.collectAsState()
    val queued = Downloads.queuedIds.collectAsState()
    val failed = Downloads.failedIds.collectAsState()
    val active = Downloads.active.collectAsState()
    return remember(id) {
        derivedStateOf {
            val a = active.value
            when {
                id in done.value -> DownloadMark.Done
                id !in queued.value -> if (id in failed.value) DownloadMark.Failed else DownloadMark.None
                a != null && a.track.id == id && a.totalBytes > 0L -> DownloadMark.Running((a.progress * 100f).toInt().coerceIn(0, 100))
                else -> DownloadMark.Queued
            }
        }
    }
}

/** Satırdaki indirme işareti: sırada (soluk halka), sürüyor (dolan halka), başarısız, indirildi. */
@Composable
fun DownloadMarkIcon(id: String) {
    val mark by rememberDownloadMark(id)
    val accent = LocalAccent.current.color
    when (val m = mark) {
        DownloadMark.None -> Unit
        DownloadMark.Done -> Icon(
            painterResource(R.drawable.ic_downloaded),
            contentDescription = stringResource(R.string.downloads_badge_desc),
            tint = VynzColors.TextMuted.copy(alpha = 0.55f),
            modifier = Modifier.size(13.dp),
        )
        DownloadMark.Failed -> Icon(
            painterResource(R.drawable.ic_info),
            contentDescription = stringResource(R.string.downloads_error_other),
            tint = MaterialTheme.colorScheme.error,
            modifier = Modifier.size(14.dp),
        )
        DownloadMark.Queued -> ProgressRing(0f, accent, 13.dp, stringResource(R.string.downloads_queued))
        is DownloadMark.Running -> ProgressRing(m.percent / 100f, accent, 13.dp, stringResource(R.string.downloads_in_progress) + " ${m.percent}%")
    }
}

@Composable
private fun ProgressRing(progress: Float, color: Color, size: Dp, description: String, stroke: Dp = 2.dp) {
    val p by animateFloatAsState(progress, tween(300), label = "dl")
    CircularProgressIndicator(
        progress = { p },
        modifier = Modifier.size(size).semantics { contentDescription = description },
        color = color,
        strokeWidth = stroke,
        trackColor = color.copy(alpha = 0.28f),
        gapSize = 0.dp,
    )
}

/**
 * Listeyi indir düğmesi: basınca indirir; sürerken çevresinde toplam ilerleme halkası döner ve
 * basınca İndirilenler açılır (iptal orada); hepsi inince onay işareti gösterir.
 */
@Composable
fun DownloadAllButton(tracks: List<Track>, onShow: () -> Unit) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val done = Downloads.downloadedIds.collectAsState()
    val queued = Downloads.queuedIds.collectAsState()
    val active = Downloads.active.collectAsState()
    val ids = remember(tracks) { tracks.mapTo(LinkedHashSet()) { it.id } }
    val percent by remember(ids) {
        derivedStateOf {
            val a = active.value
            listProgress(ids, done.value, queued.value, a?.track?.id, a?.progress ?: 0f)?.let { (it * 100f).toInt() }
        }
    }
    val all by remember(ids) { derivedStateOf { ids.isNotEmpty() && done.value.containsAll(ids) } }
    val accent = LocalAccent.current.color
    val pct = percent
    Box(contentAlignment = Alignment.Center) {
        CircleIcon(
            if (all) R.drawable.ic_downloaded else R.drawable.ic_download,
            when {
                pct != null -> stringResource(R.string.downloads_in_progress) + " $pct%"
                all -> stringResource(R.string.downloads_badge_desc)
                else -> stringResource(R.string.downloads_download_all)
            },
            size = 48.dp,
            iconSize = 18.dp,
            tint = if (all || pct != null) accent else VynzColors.Text,
        ) {
            if (pct != null) return@CircleIcon onShow()
            val added = Downloads.enqueue(tracks)
            val msg = when {
                added == 0 -> resources.getString(R.string.downloads_all_already)
                Downloads.currentBlockReason(context) == WaitingReason.WIFI_ONLY ->
                    resources.getQuantityString(R.plurals.downloads_queued_wifi_count, added, added)
                Downloads.currentBlockReason(context) == WaitingReason.OFFLINE -> resources.getString(R.string.downloads_queued_offline_toast)
                else -> resources.getQuantityString(R.plurals.downloads_queued_count, added, added)
            }
            Toast.makeText(context, msg, Toast.LENGTH_SHORT).show()
        }
        // Halka dokunmayı engellemez; düğmenin kenar çizgisinin üstüne oturur.
        if (pct != null) ProgressRing(pct / 100f, accent, 44.dp, "", 2.5.dp)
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
    var confirmCancelAll by remember { mutableStateOf(false) }
    var find by rememberSaveable { mutableStateOf("") }
    val shown = remember(downloaded, find) { findInList(tracks, find) }
    if (confirmCancelAll) {
        ConfirmDangerDialog(
            title = stringResource(R.string.downloads_cancel_all_title),
            body = pluralStringResource(R.plurals.song_count, queue.size, queue.size),
            confirmLabel = stringResource(R.string.downloads_cancel_all_action),
            dismissLabel = stringResource(R.string.downloads_keep),
            onDismiss = { confirmCancelAll = false },
        ) { Downloads.cancelAll() }
    }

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
                    ) { actions.play(tracks, -1, false) }
                    DownloadActionPill(
                        icon = R.drawable.ic_shuffle,
                        label = stringResource(R.string.action_shuffle),
                        modifier = Modifier.weight(1f),
                    ) { actions.play(tracks, 0, true) }
                }
            }
        }

        if (tracks.isNotEmpty()) {
            item(key = "find") {
                LibrarySearchField(find, placeholder = R.string.library_find_in_list) { find = it }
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
                        confirmCancelAll = true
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
            if (shown.isEmpty()) item(key = "no-match") { Hint(stringResource(R.string.library_no_match, find.trim())) }
            items(shown, key = { (_, t) -> "d-${t.id}" }) { (i, track) ->
                Row(
                    Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.weight(1f)) {
                        TrackRow(
                            t = track,
                            playing = track.id == actions.currentId(),
                            onLongClick = { actions.menu(track, null) },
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
                        // Geri alınabilir: dosya "Geri al" süresi dolunca silinir.
                        val pending = Downloads.removeUndoable(track.id)
                        if (pending != null) actions.undo(resources.getString(R.string.downloads_removed_toast), pending.undo, pending.commit)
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
