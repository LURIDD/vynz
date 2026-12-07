package space.vynz.app

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.lerp
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * Çalan şarkı çekmecesi: 0 kapalı (yalnız mini oynatıcı), 1 tam ekran. Mini oynatıcıdan yukarı,
 * tam ekrandan aşağı sürüklenir; parmak bırakılınca hız ya da %35 mesafe eşiğiyle yerine oturur.
 */
@Stable
class PlayerSheet(private val scope: CoroutineScope) {
    val progress = Animatable(0f)
    /** Çekmecenin kaydığı yükseklik (piksel, ekran yüksekliği). */
    var height by mutableFloatStateOf(1f)
    /** Mini oynatıcı kapağının ve tam ekran kapağın kökteki yeri (çekmece açıkken). */
    var miniCover by mutableStateOf<Rect?>(null)
    var bigCover by mutableStateOf<Rect?>(null)
    private var startedOpen = false
    /** Bırakılırsa hangi yere oturacağı (eşiğin hangi yanında); değişince kısa titreşim. */
    private var wouldOpen = false
    /** Eşik geçilince çağrılır (titreşim). */
    var haptic: (() -> Unit)? = null

    /** Çekmece ekranda (kısmen de olsa). */
    val visible by derivedStateOf { progress.value > 0f }
    /** Tam açık ya da açılıyor. */
    val isOpen by derivedStateOf { progress.targetValue >= 1f && progress.value > 0f }

    fun open() = scope.launch { progress.animateTo(1f, spring(dampingRatio = 0.9f, stiffness = 420f)) }
    fun close() = scope.launch { progress.animateTo(0f, spring(dampingRatio = 0.9f, stiffness = 420f)) }

    fun dragStart() {
        startedOpen = progress.value >= 0.5f
        wouldOpen = startedOpen
    }

    /** `dy`: parmağın aşağı doğru kayması (piksel). */
    fun drag(dy: Float) {
        val p = (progress.value - dy / height).coerceIn(0f, 1f)
        val open = if (startedOpen) p > 1f - THRESHOLD else p > THRESHOLD
        if (open != wouldOpen) {
            wouldOpen = open
            haptic?.invoke()
        }
        scope.launch { progress.snapTo(p) }
    }

    /** `velocity`: aşağı doğru hız (piksel/sn). */
    fun settle(velocity: Float) {
        val p = progress.value
        val toOpen = when {
            velocity < -FLING -> true
            velocity > FLING -> false
            startedOpen -> p > 1f - THRESHOLD
            else -> p > THRESHOLD
        }
        if (toOpen) open() else close()
    }

    companion object {
        private const val FLING = 1200f
        private const val THRESHOLD = 0.35f
    }
}

@Composable
fun rememberPlayerSheet(): PlayerSheet {
    val scope = rememberCoroutineScope()
    val view = androidx.compose.ui.platform.LocalView.current
    return remember { PlayerSheet(scope) }.also { s ->
        s.haptic = {
            val c = if (android.os.Build.VERSION.SDK_INT >= 34) {
                android.view.HapticFeedbackConstants.GESTURE_THRESHOLD_ACTIVATE
            } else {
                android.view.HapticFeedbackConstants.CLOCK_TICK
            }
            view.performHapticFeedback(c)
        }
    }
}

/** Dikey sürüklemeyi çekmeceye bağlar (mini oynatıcı ve tam ekran oynatıcı). */
@Composable
fun Modifier.sheetDrag(sheet: PlayerSheet): Modifier = draggable(
    state = rememberDraggableState { sheet.drag(it) },
    orientation = Orientation.Vertical,
    onDragStarted = { sheet.dragStart() },
    onDragStopped = { sheet.settle(it) },
)

/**
 * Geçiş sırasında mini kapaktan büyük kapağa uçan kapak. Büyük kapağın yeri çekmeceyle birlikte
 * aşağıdan gelir; ilerlemeye göre ikisi arasında ara değer alınır.
 */
@Composable
fun FlyingCover(sheet: PlayerSheet, artwork: Any?) {
    val mini = sheet.miniCover ?: return
    val big = sheet.bigCover ?: return
    val p = sheet.progress.value
    if (p <= 0f || p >= 1f) return
    val target = big.translate(0f, (1f - p) * sheet.height)
    val r = lerp(mini, target, p)
    val density = LocalDensity.current
    with(density) {
        Cover(
            artwork,
            androidx.compose.ui.unit.Dp.Unspecified,
            Modifier
                .offset { IntOffset(r.left.roundToInt(), r.top.roundToInt()) }
                .size(r.width.toDp(), r.height.toDp()),
            RoundedCornerShape(lerp(10.dp, 24.dp, p)),
        )
    }
}
