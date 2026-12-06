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
    val TextMuted = Color(0x61F5F6F8)
    val OnPrimary = Canvas
    val Live = Color(0xFFA78BFA)
    val LiveBg = Color(0x26A78BFA)
    val Border = Color(0x14FFFFFF)
    val BorderStrong = Color(0x24FFFFFF)
    val Surface1 = Color(0x0DFFFFFF)
    val Surface2 = Color(0x14FFFFFF)
    val Surface3 = Color(0x20FFFFFF)
}

private fun variable(res: Int, weight: Int, style: FontStyle = FontStyle.Normal) =
    Font(res, FontWeight(weight), style, variationSettings = FontVariation.Settings(FontVariation.weight(weight)))

private fun family(res: Int, weights: IntRange = 200..800) =
    FontFamily((weights step 100).map { variable(res, it) })

object VynzFonts {
    /** Başlıklar: Plus Jakarta Sans */
    val Display = family(R.font.plus_jakarta_sans)
    /** Gövde: Manrope */
    val Body = family(R.font.manrope)
    /** Süreler: JetBrains Mono */
    val Mono = family(R.font.jetbrains_mono, 100..800)
    /** Sözlerde "Editoryal" stil: Newsreader */
    val Serif = FontFamily(
        (200..800 step 100).map { variable(R.font.newsreader, it) } +
            (200..800 step 100).map { variable(R.font.newsreader_italic, it, FontStyle.Italic) },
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

private fun body(size: Int, weight: FontWeight = FontWeight.Normal, line: Float = 1.4f) =
    TextStyle(fontFamily = VynzFonts.Body, fontSize = size.sp, fontWeight = weight, lineHeight = (size * line).sp)

private fun display(size: Int, weight: FontWeight = FontWeight.Bold) =
    TextStyle(fontFamily = VynzFonts.Display, fontSize = size.sp, fontWeight = weight, lineHeight = (size * 1.25f).sp, letterSpacing = (-0.02).em)

/** En küçük yazı 12 sp. */
private val typography = Typography(
    displayLarge = display(40),
    displayMedium = display(34),
    displaySmall = display(28),
    headlineLarge = display(26),
    headlineMedium = display(24),
    headlineSmall = display(21),
    titleLarge = display(18),
    titleMedium = display(16, FontWeight.SemiBold),
    titleSmall = display(14, FontWeight.SemiBold),
    bodyLarge = body(15, FontWeight.Medium),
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
