// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.ui

import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.cardroid.core.brand.BrandTokens

// The brand's pieces: the monogram, the corner shapes and the pill.

private val monogramC: Path by lazy { PathParser().parsePathString(BrandTokens.Mark.c).toPath() }
private val monogramD: Path by lazy { PathParser().parsePathString(BrandTokens.Mark.d).toPath() }

/** Draws the monogram filling a square of [side] at [topLeft]: the C in [c], the D in [d]. */
fun DrawScope.drawMonogram(topLeft: Offset, side: Float, c: Color, d: Color) {
    translate(topLeft.x, topLeft.y) {
        scale(side / 100f, side / 100f, pivot = Offset.Zero) {
            drawPath(monogramC, c)
            drawPath(monogramD, d)
        }
    }
}

/** The mark: the CD monogram in the brand's two accents, [size] square. */
@Composable
fun Monogram(size: Dp, modifier: Modifier = Modifier, c: Color = LocalBrand.current.shape1, d: Color = LocalBrand.current.shape2) {
    Canvas(modifier.size(size)) { drawMonogram(Offset.Zero, this.size.minDimension, c, d) }
}

/** The mark and the name, side by side: the brand's lockup, never mirrored (Arabic included). */
@Composable
fun Wordmark(modifier: Modifier = Modifier, markSize: Dp = 36.dp, color: Color = LocalBrand.current.onField) {
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Monogram(markSize)
            Text("Car Droid", style = MaterialTheme.typography.titleLarge, color = color)
        }
    }
}

/** A half-disc hanging from [top]: a bar [width] wide down to [bottom], closed by a semicircle. */
private fun dropPath(left: Float, top: Float, width: Float, bottom: Float) = Path().apply {
    moveTo(left, top)
    lineTo(left + width, top)
    lineTo(left + width, bottom)
    arcTo(Rect(left, bottom - width / 2f, left + width, bottom + width / 2f), 0f, 180f, false)
    close()
}

/**
 * The field's corner shapes, as on the key's screens: a disc in accent 2 partly off the top-right
 * corner and a half-disc in accent 1 hanging from the top edge, sized from the box's width. Read
 * right to left, they sit in the top-left corner, away from where the text starts.
 */
@Composable
fun BoxScope.CornerShapes(scale: Float = 1f) {
    val brand = LocalBrand.current
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    Canvas(Modifier.matchParentSize().clipToBounds()) {
        val w = size.width * scale
        val right = size.width
        scale(if (mirrored) -1f else 1f, 1f, pivot = center) {
            drawCircle(brand.shape2, radius = w * 0.15f, center = Offset(right - w * 0.08f, w * 0.08f))
            drawPath(dropPath(right - w * 0.28f, -w * 0.12f, w * 0.13f, w * 0.085f), brand.shape1)
        }
    }
}

/** A colour field with the corner shapes behind [content]. */
@Composable
fun BrandField(modifier: Modifier = Modifier, shapeScale: Float = 1f, content: @Composable BoxScope.() -> Unit) {
    Box(modifier.background(LocalBrand.current.field)) {
        CornerShapes(shapeScale)
        content()
    }
}

/** A short label in a pill. */
@Composable
fun Pill(text: String, background: Color, color: Color, modifier: Modifier = Modifier) {
    Text(
        text,
        style = MaterialTheme.typography.labelLarge,
        fontWeight = FontWeight.SemiBold,
        color = color,
        modifier = modifier.background(background, RoundedCornerShape(50)).padding(horizontal = 12.dp, vertical = 4.dp),
    )
}
