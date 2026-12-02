// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import kotlin.math.sqrt

/*
 * Finding an app's icon on Android Auto's rail. Android Auto's navigation key opens its
 * navigation app of last use, which is Car Droid itself once the car came to Car Droid through
 * its icon there: Maps then stays stopped and its map blank in the launcher. A tap on Maps' own
 * icon on the rail makes it Android Auto's navigation app again, as a driver's tap would. Android
 * Auto names no icon's app, so the icon is found by its picture: each bright icon along the rail's
 * middle line, as a small grid of colours, against the app's own icon.
 */

/**
 * Every icon along Android Auto's rail, from whether each pixel along its middle line is bright
 * ([bright]): the bright runs at least [minRun] long (an app's icon is about 56 at 800x480 and 68
 * at 1280x720; its clock, the microphone and the layout button are shorter), dark gaps of up to
 * [gap] pixels inside one ignored.
 */
fun iconRuns(bright: BooleanArray, minRun: Int = 40, gap: Int = 2): List<IntRange> {
    val runs = mutableListOf<IntRange>()
    var start = -1
    var last = -1
    fun close() {
        if (start >= 0 && last - start + 1 >= minRun) runs += start..last
    }
    for (i in bright.indices) {
        if (!bright[i]) continue
        if (start < 0 || i - last > gap + 1) {
            close()
            start = i
        }
        last = i
    }
    close()
    return runs
}

/**
 * A picture's square from ([left], [top]), [size] wide, as an [n]x[n] grid of its average
 * colours (opaque ARGB, row by row); [pixel] gives an ARGB pixel of the picture.
 */
fun iconGrid(pixel: (Int, Int) -> Int, left: Int, top: Int, size: Int, n: Int): IntArray = IntArray(n * n) { cell ->
    val (cx, cy) = cell % n to cell / n
    val (x0, x1) = left + cx * size / n to left + (cx + 1) * size / n
    val (y0, y1) = top + cy * size / n to top + (cy + 1) * size / n
    var r = 0L
    var g = 0L
    var b = 0L
    var count = 0
    for (y in y0 until maxOf(y1, y0 + 1)) for (x in x0 until maxOf(x1, x0 + 1)) {
        val p = pixel(x, y)
        r += (p shr 16) and 0xff
        g += (p shr 8) and 0xff
        b += p and 0xff
        count++
    }
    (0xff shl 24) or ((r / count).toInt() shl 16) or ((g / count).toInt() shl 8) or (b / count).toInt()
}

/**
 * How far apart two icons' grids of the same size are: the mean colour distance (0 to 441) over
 * the cells of their middle (within 0.3 of the grid from its centre), where the app's own picture
 * is, whatever frame or mask Android Auto or the launcher draws round it.
 */
fun iconDistance(a: IntArray, b: IntArray): Double {
    val n = sqrt(a.size.toDouble()).toInt()
    val centre = (n - 1) / 2.0
    val radius = 0.3 * n
    var sum = 0.0
    var count = 0
    for (cell in a.indices) {
        val (cx, cy) = cell % n to cell / n
        if ((cx - centre) * (cx - centre) + (cy - centre) * (cy - centre) > radius * radius) continue
        val dr = ((a[cell] shr 16) and 0xff) - ((b[cell] shr 16) and 0xff)
        val dg = ((a[cell] shr 8) and 0xff) - ((b[cell] shr 8) and 0xff)
        val db = (a[cell] and 0xff) - (b[cell] and 0xff)
        sum += sqrt((dr * dr + dg * dg + db * db).toDouble())
        count++
    }
    return if (count == 0) Double.MAX_VALUE else sum / count
}

/** The icon among [icons] (grids) closest to [target], if any is within [max]. */
fun closestIcon(icons: List<IntArray>, target: IntArray, max: Double = ICON_MATCH): Int? =
    icons.indices
        .filter { icons[it].size == target.size }
        .minByOrNull { iconDistance(icons[it], target) }
        ?.takeIf { iconDistance(icons[it], target) <= max }

/**
 * The largest mean colour distance at which a rail's icon is still the app's: on an 800x480
 * rail Maps' own icon measures about 51 against its launcher icon, the next icon 174.
 */
const val ICON_MATCH = 100.0
