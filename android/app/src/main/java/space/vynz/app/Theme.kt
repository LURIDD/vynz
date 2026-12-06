package space.vynz.app

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

/** Masaüstü ui/theme.slint renkleri (koyu tema). */
object VynzColors {
    val Outer = Color(0xFF050507)
    val Canvas = Color(0xFF090A0D)
    val Floating = Color(0xFF13151C)
    val Drawer = Color(0xFF101218)
    val Raised = Color(0xFF1A1C24)
    val Text = Color(0xFFF5F6F8)
    val TextSecondary = Color(0xA3F5F6F8)
    val TextMuted = Color(0x61F5F6F8)
    val Live = Color(0xFFA78BFA)
    val LiveBg = Color(0x24A78BFA)
    val Border = Color(0x14FFFFFF)
}

private val scheme = darkColorScheme(
    primary = VynzColors.Live,
    onPrimary = VynzColors.Canvas,
    primaryContainer = VynzColors.LiveBg,
    onPrimaryContainer = VynzColors.Text,
    secondaryContainer = VynzColors.LiveBg,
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

@Composable
fun VynzTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = scheme, content = content)
}
