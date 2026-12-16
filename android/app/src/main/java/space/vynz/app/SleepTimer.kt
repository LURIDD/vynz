package space.vynz.app

import android.content.Context
import android.os.SystemClock
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.exoplayer.ExoPlayer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

enum class SleepMode { Off, Countdown, EndOfTrack }

data class SleepState(
    val mode: SleepMode = SleepMode.Off,
    val remainingSec: Int = 0,
    val fading: Boolean = false,
) {
    val active: Boolean get() = mode != SleepMode.Off
}

/**
 * Uyku zamanlayıcısı: PlaybackService içinde çalışır (uygulama arka plandayken de sürer).
 * Süre dolunca masaüstündeki `sleep_fire` gibi 8 saniyede sesi kısar (f²), duraklatır ve
 * ses düzeyini eski hâline geri verir.
 */
object SleepTimer {
    private val _state = MutableStateFlow(SleepState())
    val state: StateFlow<SleepState> = _state.asStateFlow()

    private var player: ExoPlayer? = null
    private var scope: CoroutineScope? = null
    private var timerJob: Job? = null
    private var endElapsedMs: Long = 0L
    private var savedVolume: Float? = null

    fun attach(p: ExoPlayer, s: CoroutineScope) {
        player = p
        scope = s
        // Servis yeniden bağlandığında aktif bir geri sayım varsa sürdür.
        val cur = _state.value
        if (cur.mode == SleepMode.Countdown && endElapsedMs > SystemClock.elapsedRealtime()) {
            launchCountdown()
        }
    }

    fun detach() {
        timerJob?.cancel()
        timerJob = null
        restoreVolumeIfNeeded()
        player = null
        scope = null
    }

    fun startMinutes(minutes: Int) {
        if (minutes <= 0) {
            cancel()
            return
        }
        cancelInternal(resetState = false)
        val secs = minutes * 60
        endElapsedMs = SystemClock.elapsedRealtime() + secs * 1000L
        _state.value = SleepState(SleepMode.Countdown, remainingSec = secs, fading = false)
        launchCountdown()
    }

    fun startEndOfTrack() {
        cancelInternal(resetState = false)
        endElapsedMs = 0L
        _state.value = SleepState(SleepMode.EndOfTrack, remainingSec = 0, fading = false)
    }

    fun cancel() {
        cancelInternal(resetState = true)
    }

    /** PlaybackService'ten parça kendiliğinden bittiğinde/sonrakine geçtiğinde çağrılır. */
    fun onTrackEnded() {
        if (_state.value.mode != SleepMode.EndOfTrack) return
        val p = player
        _state.value = SleepState()
        if (p != null) {
            p.pause()
            if (p.currentPosition < 3_000L) {
                p.seekTo(0)
            }
        }
    }

    private fun cancelInternal(resetState: Boolean) {
        timerJob?.cancel()
        timerJob = null
        endElapsedMs = 0L
        restoreVolumeIfNeeded()
        if (resetState) {
            _state.value = SleepState()
        }
    }

    private fun restoreVolumeIfNeeded() {
        val v = savedVolume ?: return
        savedVolume = null
        player?.volume = v
    }

    private fun launchCountdown() {
        val s = scope ?: return
        timerJob?.cancel()
        timerJob = s.launch {
            while (true) {
                val leftMs = endElapsedMs - SystemClock.elapsedRealtime()
                if (leftMs <= 0L) break
                val sec = ((leftMs + 999L) / 1000L).toInt().coerceAtLeast(1)
                _state.value = SleepState(SleepMode.Countdown, remainingSec = sec, fading = false)
                delay(1_000L)
            }
            fadeAndPause()
        }
    }

    /** Masaüstü `sleep_fire`: 8 saniyede (32 × 250 ms) sesi kıs, duraklat, sesi geri ver. */
    private suspend fun fadeAndPause() {
        val p = player
        if (p == null) {
            _state.value = SleepState()
            return
        }
        val v0 = p.volume.coerceIn(0f, 1f)
        savedVolume = v0
        _state.value = SleepState(SleepMode.Countdown, remainingSec = 0, fading = true)
        val steps = 32
        var cancelled = false
        for (k in 1..steps) {
            if (!p.isPlaying) {
                cancelled = true
                break
            }
            val f = 1f - k.toFloat() / steps.toFloat()
            p.volume = v0 * f * f
            delay(250L)
        }
        if (!cancelled) {
            p.pause()
        }
        p.volume = v0
        savedVolume = null
        endElapsedMs = 0L
        _state.value = SleepState()
    }
}

fun formatSleepShort(context: Context, s: SleepState): String = when (s.mode) {
    SleepMode.Off -> ""
    SleepMode.EndOfTrack -> context.getString(R.string.sleep_end_of_track)
    SleepMode.Countdown -> {
        if (s.fading) context.getString(R.string.sleep_fading)
        else {
            val h = s.remainingSec / 3600
            val m = (s.remainingSec % 3600) / 60
            val sec = s.remainingSec % 60
            if (h > 0) "%d:%02d:%02d".format(h, m, sec) else "%d:%02d".format(m, sec)
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SleepTimerSheet(onDismiss: () -> Unit) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val sleep by SleepTimer.state.collectAsState()
    val accent = LocalAccent.current.color
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState, containerColor = VynzColors.Floating) {
        Column(Modifier.navigationBarsPadding().padding(bottom = 12.dp)) {
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(painterResource(R.drawable.ic_sleep), contentDescription = null, tint = if (sleep.active) accent else VynzColors.TextSecondary, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(12.dp))
                Text(stringResource(R.string.sleep_timer_title), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                if (sleep.active) {
                    Text(formatSleepShort(context, sleep), fontFamily = VynzFonts.Mono, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = accent)
                }
            }
            HorizontalDivider(color = VynzColors.Border)
            val presets = listOf(15, 30, 45, 60)
            presets.forEach { mins ->
                val label = pluralStringResource(R.plurals.minute_count, mins, mins)
                SleepOptionRow(label, active = false) {
                    SleepTimer.startMinutes(mins)
                    Toast.makeText(context, resources.getString(R.string.sleep_set_minutes_toast, label), Toast.LENGTH_SHORT).show()
                    onDismiss()
                }
            }
            SleepOptionRow(stringResource(R.string.sleep_end_of_track), active = sleep.mode == SleepMode.EndOfTrack) {
                SleepTimer.startEndOfTrack()
                Toast.makeText(context, resources.getString(R.string.sleep_set_end_toast), Toast.LENGTH_SHORT).show()
                onDismiss()
            }
            if (sleep.active) {
                HorizontalDivider(color = VynzColors.Border, modifier = Modifier.padding(vertical = 4.dp))
                SleepOptionRow(stringResource(R.string.sleep_cancel_option), active = false, tint = MaterialTheme.colorScheme.error) {
                    SleepTimer.cancel()
                    Toast.makeText(context, resources.getString(R.string.sleep_cancelled_toast), Toast.LENGTH_SHORT).show()
                    onDismiss()
                }
            }
        }
    }
}

@Composable
private fun SleepOptionRow(label: String, active: Boolean, tint: Color = VynzColors.Text, onClick: () -> Unit) {
    val accent = LocalAccent.current.color
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 10.dp, vertical = 2.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(if (active) accent.copy(alpha = 0.16f) else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 13.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            label,
            style = MaterialTheme.typography.bodyLarge,
            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
            color = if (active) accent else tint,
        )
    }
}
