// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import kotlin.math.max
import kotlin.math.roundToInt

/**
 * How a picture of fixed size ([srcW]x[srcH], another app's car screen mirrored into the shell)
 * fills a place: scaled by [scale], the part from ([left], [top]) in the picture's pixels shows.
 */
data class Fit(val srcW: Int, val srcH: Int, val boxW: Int, val boxH: Int, val scale: Double, val left: Double, val top: Double) {
    /** A point of the place, in the picture's pixels (for its touches). */
    fun toSource(x: Int, y: Int): Pair<Int, Int> =
        (left + x / scale).roundToInt().coerceIn(0, srcW - 1) to (top + y / scale).roundToInt().coerceIn(0, srcH - 1)

    /** The shown part as texture coordinates: left, top, right, bottom in 0..1. */
    fun crop(): FloatArray {
        val w = boxW / scale
        val h = boxH / scale
        return floatArrayOf((left / srcW).toFloat(), (top / srcH).toFloat(), ((left + w) / srcW).toFloat(), ((top + h) / srcH).toFloat())
    }
}

/**
 * This fit of a part of a bigger picture ([part], in that picture's pixels), as a fit of the
 * whole picture ([srcW]x[srcH]): touches and the crop then speak of the whole picture.
 */
fun Fit.within(part: Bounds, srcW: Int, srcH: Int) = Fit(srcW, srcH, boxW, boxH, scale, left + part.left, top + part.top)

/**
 * The picture fills the place without being squeezed: scaled to cover it, what does not fit cut
 * off. [alignX] says where the cut falls across: 0.5 evenly on both sides, 0.0 all on the right
 * (the left edge stays), 1.0 all on the left. Android Auto keeps its turn card on the driver's
 * side, so a narrow place keeps that side of the map.
 */
fun fillFit(srcW: Int, srcH: Int, boxW: Int, boxH: Int, alignX: Double = 0.5): Fit {
    val scale = max(boxW.toDouble() / srcW, boxH.toDouble() / srcH)
    val left = (srcW - boxW / scale) * alignX.coerceIn(0.0, 1.0)
    val top = (srcH - boxH / scale) / 2
    return Fit(srcW, srcH, boxW, boxH, scale, left, top)
}
