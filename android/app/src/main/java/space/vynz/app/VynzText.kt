package space.vynz.app

import androidx.compose.foundation.layout.padding
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.takeOrElse
import androidx.compose.ui.layout.layout
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.material3.Text as MaterialText

/** Harfleri birbirine bağlanan yazı (Arapça, Farsça, Urduca, Süryanice) içeriyor mu? */
internal fun isJoinedScript(s: CharSequence): Boolean =
    s.any { it in '\u0600'..'\u08FF' || it in '\uFB50'..'\uFDFF' || it in '\uFE70'..'\uFEFF' }

/**
 * Uygulamanın yazı bileşeni; Material `Text` ile aynıdır, tek farkı yarı saydam bitişik yazıdır.
 * Komşu Arapça harfler birleşim yerinde üst üste çizilir, yarı saydam renkte oralar parlak nokta
 * olur. Böyle yazı opak çizilip bütün olarak soldurulur.
 */
@Composable
fun Text(
    text: String,
    modifier: Modifier = Modifier,
    color: Color = Color.Unspecified,
    fontSize: TextUnit = TextUnit.Unspecified,
    fontWeight: FontWeight? = null,
    fontFamily: FontFamily? = null,
    letterSpacing: TextUnit = TextUnit.Unspecified,
    textAlign: TextAlign? = null,
    lineHeight: TextUnit = TextUnit.Unspecified,
    overflow: TextOverflow = TextOverflow.Clip,
    maxLines: Int = Int.MAX_VALUE,
    minLines: Int = 1,
    onTextLayout: ((TextLayoutResult) -> Unit)? = null,
    style: TextStyle = LocalTextStyle.current,
) {
    val joined = remember(text) { isJoinedScript(text) }
    val shown = if (joined) color.takeOrElse { style.color.takeOrElse { LocalContentColor.current } } else color
    val fade = joined && shown.alpha < 1f
    MaterialText(
        text = text,
        modifier = if (fade) modifier.fadeWhole { shown.alpha } else modifier,
        color = if (fade) shown.copy(alpha = 1f) else color,
        fontSize = fontSize,
        fontWeight = fontWeight,
        fontFamily = fontFamily,
        letterSpacing = letterSpacing,
        textAlign = textAlign,
        lineHeight = lineHeight,
        overflow = overflow,
        maxLines = maxLines,
        minLines = minLines,
        onTextLayout = onTextLayout,
        style = style,
    )
}

/** Biçimli yazı olduğu gibi Material'a gider. */
@Composable
fun Text(
    text: AnnotatedString,
    modifier: Modifier = Modifier,
    color: Color = Color.Unspecified,
    fontSize: TextUnit = TextUnit.Unspecified,
    fontWeight: FontWeight? = null,
    fontFamily: FontFamily? = null,
    letterSpacing: TextUnit = TextUnit.Unspecified,
    textAlign: TextAlign? = null,
    lineHeight: TextUnit = TextUnit.Unspecified,
    overflow: TextOverflow = TextOverflow.Clip,
    maxLines: Int = Int.MAX_VALUE,
    minLines: Int = 1,
    style: TextStyle = LocalTextStyle.current,
) = MaterialText(
    text = text,
    modifier = modifier,
    color = color,
    fontSize = fontSize,
    fontWeight = fontWeight,
    fontFamily = fontFamily,
    letterSpacing = letterSpacing,
    textAlign = textAlign,
    lineHeight = lineHeight,
    overflow = overflow,
    maxLines = maxLines,
    minLines = minLines,
    style = style,
)

/** Parlamanın yazıdan taşabileceği pay (blurRadius 22 px için kırpılmayacak güvenlik payı). */
internal val GLOW_PAD = 24.dp

/** İçeriği opak çizip tek parça olarak soldurur; tampon parlama payı kadar geniş, kenarda kırpmaz. */
internal fun Modifier.fadeWhole(alpha: () -> Float): Modifier =
    bleed(GLOW_PAD).graphicsLayer { this.alpha = alpha() }.padding(GLOW_PAD)

/**
 * Çizim alanını her yandan `pad` kadar genişletir, yerleşimdeki boyutu değiştirmez: içerik
 * `pad` dolgusuyla ölçülür, kutu dolgusuz boyutta bildirilir ve `-pad` konumuna yerleştirilir.
 */
internal fun Modifier.bleed(pad: Dp): Modifier = layout { m, c ->
    val p = pad.roundToPx()
    val inner = c.copy(
        minWidth = c.minWidth + 2 * p,
        maxWidth = if (c.hasBoundedWidth) c.maxWidth + 2 * p else c.maxWidth,
        minHeight = c.minHeight + 2 * p,
        maxHeight = if (c.hasBoundedHeight) c.maxHeight + 2 * p else c.maxHeight,
    )
    val pl = m.measure(inner)
    layout(pl.width - 2 * p, pl.height - 2 * p) { pl.place(-p, -p) }
}
