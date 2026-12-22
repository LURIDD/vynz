package space.vynz.app

import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Masaüstü ui/theme.slint renkleri (koyu tema) ve Atmosfer tasarımının cam yüzeyleri. */
object VynzColors {
    val Outer = Color(0xFF050507)
    val Canvas = Color(0xFF090A0D)
    val Floating = Color(0xFF13151C)
    val Drawer = Color(0xFF101218)
    val Raised = Color(0xFF1A1C24)
    val Text = Color(0xFFF5F6F8)
    val TextSecondary = Color(0xA3F5F6F8)
    /**
     * Sönük metin (süreler, sayaçlar). %52 opaklık: koyu zeminlerde (Canvas, Floating, Raised,
     * Surface2) küçük metin için WCAG AA 4,5:1'in üstünde kalır (hesap: 5,2-5,4:1). Eski %38
     * değeri 3,3:1 veriyordu. TextSecondary (%64, 7,7:1) ile arasındaki kademe korunur.
     */
    val TextMuted = Color(0x85F5F6F8)
    val OnPrimary = Canvas
    /** Geri alınamaz eylemler (Sil, Temizle). */
    val Danger = Color(0xFFE5484D)
    val Live = Color(0xFFA78BFA)
    val LiveBg = Color(0x26A78BFA)
    val Border = Color(0x14FFFFFF)
    val BorderStrong = Color(0x24FFFFFF)
    val Surface1 = Color(0x0DFFFFFF)
    val Surface2 = Color(0x14FFFFFF)
    val Surface3 = Color(0x20FFFFFF)
}

// Değişken fontun kalınlık ekseni (FontVariation) cihazda uygulanmıyordu: her kalınlık 400
// çiziliyordu. Bu yüzden her kalınlık ayrı, statik bir dosya (fontTools instancer ile üretildi).
private fun static(vararg files: Pair<Int, Int>, style: FontStyle = FontStyle.Normal) =
    files.map { (w, res) -> Font(res, FontWeight(w), style) }

object VynzFonts {
    /** Başlıklar: Plus Jakarta Sans */
    val Display = FontFamily(
        static(
            400 to R.font.plus_jakarta_sans_400, 500 to R.font.plus_jakarta_sans_500, 600 to R.font.plus_jakarta_sans_600,
            700 to R.font.plus_jakarta_sans_700, 800 to R.font.plus_jakarta_sans_800,
        ),
    )
    /** Gövde: Manrope */
    val Body = FontFamily(
        static(
            400 to R.font.manrope_400, 500 to R.font.manrope_500, 600 to R.font.manrope_600,
            700 to R.font.manrope_700, 800 to R.font.manrope_800,
        ),
    )
    /** Süreler: JetBrains Mono */
    val Mono = FontFamily(
        static(400 to R.font.jetbrains_mono_400, 500 to R.font.jetbrains_mono_500, 600 to R.font.jetbrains_mono_600, 700 to R.font.jetbrains_mono_700),
    )
    /** Sözlerde "Editoryal" stil: Newsreader */
    val Serif = FontFamily(
        static(400 to R.font.newsreader_400, 500 to R.font.newsreader_500, 600 to R.font.newsreader_600, 700 to R.font.newsreader_700) +
            static(
                400 to R.font.newsreader_italic_400, 500 to R.font.newsreader_italic_500,
                600 to R.font.newsreader_italic_600, 700 to R.font.newsreader_italic_700,
                style = FontStyle.Italic,
            ),
    )
}

private val scheme = darkColorScheme(
    primary = VynzColors.Text,
    onPrimary = VynzColors.Canvas,
    primaryContainer = VynzColors.LiveBg,
    onPrimaryContainer = VynzColors.Text,
    secondaryContainer = VynzColors.Surface2,
    onSecondaryContainer = VynzColors.Text,
    background = VynzColors.Canvas,
    onBackground = VynzColors.Text,
    surface = VynzColors.Canvas,
    onSurface = VynzColors.Text,
    surfaceVariant = VynzColors.Raised,
    onSurfaceVariant = VynzColors.TextSecondary,
    surfaceContainerLowest = VynzColors.Outer,
    surfaceContainerLow = VynzColors.Drawer,
    surfaceContainer = VynzColors.Floating,
    surfaceContainerHigh = VynzColors.Raised,
    surfaceContainerHighest = Color(0xFF22252F),
    outline = Color(0x33FFFFFF),
    outlineVariant = VynzColors.Border,
)

/** Boşluk ölçeği (denetim 3.1, masaüstüyle aynı): 2·4·8·12·16·20·24·32·40·48·64.
 *  İlişkiler: sayfa kenarı 16, bölüm başlığı → içerik 12, bölüm → bölüm 32,
 *  kart dolgusu 12 (büyük kart 16), satır içi kapak → metin 12, başlık → alt yazı 2. */
object Space {
    val hair = 2.dp
    val s1 = 4.dp
    val s2 = 8.dp
    val s3 = 12.dp
    val s4 = 16.dp
    val s5 = 20.dp
    val s6 = 24.dp
    val s8 = 32.dp
    val s10 = 40.dp
    val s12 = 48.dp
    val s16 = 64.dp
    val page = 16.dp
}

/** Yarıçap: rozet 6 · satır kapağı 8 · satır/menü 10 · kart 14 · büyük kart/diyalog 20 · vitrin 28.
 *  İç içe kural: dış = iç + dolgu (Kitaplık kartı 8 + 12 = 20, tabla 16 + 16 = 32). */
object Radius {
    val xs = 6.dp
    val cover = 8.dp
    val sm = 10.dp
    val md = 14.dp
    val lg = 20.dp
    val xl = 28.dp
}

private fun body(size: Int, weight: FontWeight = FontWeight.Normal, line: Float = 1.4f) =
    TextStyle(fontFamily = VynzFonts.Body, fontSize = size.sp, fontWeight = weight, lineHeight = (size * line).sp)

private fun display(size: Int, weight: FontWeight = FontWeight.Bold) =
    TextStyle(fontFamily = VynzFonts.Display, fontSize = size.sp, fontWeight = weight, lineHeight = (size * 1.25f).sp, letterSpacing = (-0.02).em)

/** Ölçek 12·13·14·16·20·24·28·34; en küçük yazı 12 sp. */
private val typography = Typography(
    displayLarge = display(34),
    displayMedium = display(34),
    displaySmall = display(28),
    headlineLarge = display(28),
    headlineMedium = display(24),
    headlineSmall = display(20),
    titleLarge = display(20),
    titleMedium = display(16, FontWeight.SemiBold),
    titleSmall = display(14, FontWeight.SemiBold),
    bodyLarge = body(16, FontWeight.Medium),
    bodyMedium = body(14),
    bodySmall = body(12),
    labelLarge = body(14, FontWeight.SemiBold),
    labelMedium = body(12, FontWeight.SemiBold),
    labelSmall = body(12, FontWeight.Medium),
)

@Composable
fun VynzTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = scheme, typography = typography) {
        // Scaffold/Surface yok: varsayılan yazı rengi ve stili burada verilir.
        CompositionLocalProvider(
            LocalContentColor provides VynzColors.Text,
            LocalTextStyle provides typography.bodyMedium,
            content = content,
        )
    }
}
