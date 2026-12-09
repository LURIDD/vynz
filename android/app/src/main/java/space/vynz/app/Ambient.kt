package space.vynz.app

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.platform.LocalContext
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.toBitmap
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Çalan kapaktan türeyen renkler: vurgu ve arka plan lekeleri için koyu ton. */
data class Accent(val color: Color, val dark: Color) {
    /** Çekmece ve menü zeminleri için kapak rengine göre tonlanmış koyu yüzey. */
    fun sheetColor(): Color = lerp(VynzColors.Floating, dark, 0.28f)

    companion object {
        /** Bir şey çalmıyorken: masaüstünün "canlı" moru. */
        val Default = Accent(VynzColors.Live, Color(0xFF3B2C70))

        /**
         * Masaüstündeki art.rs accent_of: doygun piksellere ağırlık veren ortalama, sonra koyu
         * zeminde okunur aralığa (açıklık 0.68) çekilir. Koyu ton Atmosfer tasarımındaki
         * --accent-dark oranıyla (açıklık 0.29).
         */
        fun of(bmp: Bitmap): Accent {
            val w = bmp.width
            val h = bmp.height
            val px = IntArray(w * h)
            bmp.getPixels(px, 0, w, 0, 0, w, h)
            var r = 0.0
            var g = 0.0
            var b = 0.0
            var sum = 0.0
            var i = 0
            while (i < px.size) {
                val p = px[i]
                val pr = (p shr 16 and 0xFF) / 255.0
                val pg = (p shr 8 and 0xFF) / 255.0
                val pb = (p and 0xFF) / 255.0
                val mx = max(pr, max(pg, pb))
                val mn = min(pr, min(pg, pb))
                val sat = if (mx > 0) (mx - mn) / mx else 0.0
                val weight = 0.05 + sat * sat * mx
                r += pr * weight
                g += pg * weight
                b += pb * weight
                sum += weight
                i += 7
            }
            if (sum <= 0) return Default
            val (hue, s0, _) = rgbToHsl(r / sum, g / sum, b / sum)
            val s = if (s0 < 0.12) s0 else s0.coerceIn(0.45, 0.85)
            return Accent(hsl(hue, s, 0.68), hsl(hue, s * 0.9, 0.29))
        }

        private fun rgbToHsl(r: Double, g: Double, b: Double): Triple<Double, Double, Double> {
            val mx = max(r, max(g, b))
            val mn = min(r, min(g, b))
            val l = (mx + mn) / 2
            if (mx == mn) return Triple(0.0, 0.0, l)
            val d = mx - mn
            val s = if (l > 0.5) d / (2 - mx - mn) else d / (mx + mn)
            val h = when (mx) {
                r -> (g - b) / d + if (g < b) 6 else 0
                g -> (b - r) / d + 2
                else -> (r - g) / d + 4
            }
            return Triple(h / 6, s, l)
        }

        private fun hsl(h: Double, s: Double, l: Double): Color =
            Color.hsl((h * 360).toFloat().coerceIn(0f, 359.99f), s.toFloat().coerceIn(0f, 1f), l.toFloat().coerceIn(0f, 1f))
    }
}

val LocalAccent = compositionLocalOf { Accent.Default }

private val cache = HashMap<String, Accent>()

private suspend fun accentOf(context: Context, url: String): Accent? {
    cache[url]?.let { return it }
    // Beğendiklerim kapağı: masaüstündeki kartın renkleri (#A855F7 kapak, #3B1F5E zemin).
    if (url == LIKED_COVER) return Accent(Color(0xFFA855F7), Color(0xFF3B1F5E))
    val req = ImageRequest.Builder(context).data(url).size(64).allowHardware(false).build()
    val res = SingletonImageLoader.get(context).execute(req) as? SuccessResult ?: return null
    val a = withContext(Dispatchers.Default) { Accent.of(res.image.toBitmap()) }
    cache[url] = a
    return a
}

/** Kapak adresinden yumuşak geçişli vurgu. */
@Composable
fun rememberAccent(artwork: String?): Accent {
    val context = LocalContext.current
    var target by remember { mutableStateOf(Accent.Default) }
    LaunchedEffect(artwork) {
        target = artwork?.let { accentOf(context, it) } ?: Accent.Default
    }
    val color by animateColorAsState(target.color, tween(600), label = "accent")
    val dark by animateColorAsState(target.dark, tween(600), label = "accentDark")
    return Accent(color, dark)
}

/**
 * Atmosfer arka planı: zemin rengi ve kapaktan türeyen üç bulanık leke. Bulanıklık yerine
 * radyal geçiş çizilir (RenderEffect API 31 ister, minSdk 26).
 * Yerleşim tasarımdaki 390 dp genişlikli ekrana göre oranlanır.
 */
@Composable
fun AmbientBackground(accent: Accent, modifier: Modifier = Modifier, strength: Float = 1f) {
    // Ayrı, ekran dışı katman: lekeler yalnız renk değişince yeniden çizilir, kaydırmada
    // önbellekteki doku kullanılır.
    Canvas(modifier.fillMaxSize().graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen)) {
        drawRect(VynzColors.Canvas)
        val k = size.width / 390f
        // blob-1: 280, üst -60, sağ -50 · blob-2: 310, üst 160, sol -120 · blob-3: 240, alt 80, sağ -60
        blob(accent.color.copy(alpha = 0.24f * strength), Offset(size.width + 50 * k - 140 * k, -60 * k + 140 * k), 140 * k)
        blob(accent.dark.copy(alpha = 0.36f * strength), Offset(-120 * k + 155 * k, 160 * k + 155 * k), 155 * k)
        blob(accent.color.copy(alpha = 0.11f * strength), Offset(size.width + 60 * k - 120 * k, size.height - 80 * k - 120 * k), 120 * k)
    }
}

private fun DrawScope.blob(c: Color, center: Offset, r: Float) {
    // CSS'teki 58 px bulanıklığın yaklaşığı: yarıçap + bulanıklık boyunca sönen geçiş.
    val reach = r + 58f * (size.width / 390f) * 1.6f
    drawCircle(
        Brush.radialGradient(
            0f to c,
            (r / reach) * 0.55f to c.copy(alpha = c.alpha * 0.85f),
            (r / reach) to c.copy(alpha = c.alpha * 0.45f),
            1f to Color.Transparent,
            center = center,
            radius = reach,
        ),
        radius = reach,
        center = center,
    )
}
