// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import app.cardroid.core.side.SideMsg
import kotlin.math.min
import kotlin.math.roundToInt

/*
 * Android Auto's map in the launcher, touched: Android Auto gives a navigation app the car's
 * touches through its own channel, never through Android's input, so a touch on the map's window
 * goes to the key, which hands it to Android Auto as the car's own (it draws behind the mirror).
 * For that the touch moves from the window to the same spot of Android Auto's picture.
 *
 * Android Auto can be told part of its screen is covered (content insets): it then lays itself
 * out in the part left, its rail moving to the bottom, and gives the navigation app a display of
 * that size. Maps shows its card there, as in Android Auto's own split: no drag, no zoom buttons,
 * a touch asks for the full map. So the launcher narrows Android Auto only for a small window and
 * gives the map the whole app area when touched (androidAutoViewFor). On a 1280x720 car:
 * wide, the rail is 80x720 on the left and Maps' display 1190x700 at (80, 10); narrowed to 781,
 * the rail is 781x80 at the bottom and Maps' display 761x630 at (10, 10). A 10-pixel gutter sits
 * on every side of the map that does not touch the rail.
 */

/** Android Auto's rail (its "GhFacetBar" display): upright beside the apps, or lying under them. */
data class Rail(val width: Int, val height: Int) {
    val upright: Boolean get() = height >= width
}

/** Android Auto's rail, from `dumpsys display`. */
fun androidAutoRailOf(dump: String): Rail? =
    Regex("DisplayDeviceInfo\\{\"GhFacetBar\": uniqueId=\"[^\"]*\", (\\d+) x (\\d+)")
        .find(dump)?.groupValues?.let { Rail(it[1].toInt(), it[2].toInt()) }

/**
 * The display Android Auto draws its keyboard on while one types (1190x300 under a 1190x700 map,
 * 880x300 under a 1080x630 one), shown at its own size over the map's bottom, centred across it.
 */
const val ANDROID_AUTO_KEYBOARD = "TouchInputMethod"



/**
 * Where Android Auto's picture ([videoW]x[videoH], the car's) has a navigation app's display
 * ([mapW]x[mapH]), given its [rail]: beside an upright rail on the driver's [side], centred top to
 * bottom; over a rail lying at the bottom, with the gutter on the other sides.
 */
fun androidAutoMapOrigin(videoW: Int, videoH: Int, mapW: Int, mapH: Int, rail: Rail, side: Side): Pair<Int, Int> {
    val origin = if (rail.upright) {
        val x = if (side == Side.LEFT) rail.width else videoW - rail.width - mapW
        x to (videoH - mapH) / 2
    } else {
        // The rail lies under the part Android Auto still has, which starts on the driver's side.
        val start = if (side == Side.LEFT) 0 else videoW - rail.width
        start + (rail.width - mapW) / 2 to videoH - rail.height - mapH
    }
    return origin.first.coerceAtLeast(0) to origin.second.coerceAtLeast(0)
}

/** [touch], in the map window's pixels ([fit] says what part of the map shows), on Android Auto's picture. */
fun androidAutoTouch(touch: SideMsg.Touch, fit: Fit, origin: Pair<Int, Int>): SideMsg.Touch =
    touch.copy(
        pointers = touch.pointers.map { p ->
            val (x, y) = fit.toSource(p.x, p.y)
            p.copy(x = origin.first + x, y = origin.second + y)
        },
    )

/** A part of the map's picture, in its pixels: what a window shows of it. */
data class View(val left: Double, val top: Double, val right: Double, val bottom: Double)

/** The part of the picture this fit shows. */
fun Fit.view() = View(left, top, left + boxW / scale, top + boxH / scale)

/**
 * Where Android Auto's keyboard ([w]x[h]) is drawn over the map's picture: from ([left], [top]),
 * [scale]d, in the map's pixels.
 */
data class KeyboardPlace(val left: Double, val top: Double, val scale: Double, val w: Int, val h: Int) {
    fun contains(x: Double, y: Double) = x >= left && x < left + w * scale && y >= top && y < top + h * scale

    /** A point of the map's picture on the drawn keyboard, in the keyboard's own pixels. */
    fun toKeyboard(x: Double, y: Double): Pair<Int, Int> =
        ((x - left) / scale).roundToInt().coerceIn(0, w - 1) to ((y - top) / scale).roundToInt().coerceIn(0, h - 1)
}

/**
 * Android Auto's keyboard ([kbW]x[kbH]) over the part of the map a window shows ([view]): on its
 * bottom, centred across it, at its own size, shrunk to the part's width when wider (the split
 * shows only the driver's side of the map, and every key must show).
 */
fun keyboardPlace(kbW: Int, kbH: Int, view: View): KeyboardPlace {
    val viewW = view.right - view.left
    val scale = min(1.0, viewW / kbW)
    return KeyboardPlace(view.left + (viewW - kbW * scale) / 2, view.bottom - kbH * scale, scale, kbW, kbH)
}

/**
 * A point of Android Auto's keyboard ([key], in its pixels) on Android Auto's picture: the
 * keyboard sits on the map's bottom, centred across it ([mapOrigin], [mapW]x[mapH]).
 */
fun androidAutoKeyboardSpot(key: Pair<Int, Int>, mapOrigin: Pair<Int, Int>, mapW: Int, mapH: Int, kbW: Int, kbH: Int): Pair<Int, Int> =
    mapOrigin.first + (mapW - kbW) / 2 + key.first to mapOrigin.second + mapH - kbH + key.second

/** A cut narrower than this (in the map's pixels) is not worth narrowing Android Auto for. */
private const val CUT_SLACK = 16

/**
 * The part of Android Auto's picture ([videoW]x[videoH]) to leave uncovered for a small map window
 * of [paneW]x[paneH] (half of a split, the floating window), from the window alone (never from
 * the map's current size, which follows it). Narrowed, Android Auto lays its rail at the bottom
 * ([railH] high) and gives the map the rows above it less a [gutter] (none at 800x480, 10 pixels
 * at 1280x720) and the part's width less two gutters: the part is as wide as a map of the
 * window's shape needs, on the driver's [side], so the map fills the window with nothing cut.
 * Maps shows its card there (as in Android Auto's own split): no drag, a touch asks for the full
 * map, which the launcher gives it. A part as wide as the screen covers nothing. With Android
 * Auto's [dashboard] on nothing is covered: narrowed with it, the map took no gesture at all.
 */
fun androidAutoViewFor(
    paneW: Int,
    paneH: Int,
    videoW: Int,
    videoH: Int,
    side: Side,
    dashboard: Boolean,
    railH: Int,
    gutter: Int = 0,
): SideMsg.AndroidAutoView {
    val whole = SideMsg.AndroidAutoView(0, 0, videoW, videoH)
    if (dashboard || paneW <= 0 || paneH <= 0) return whole
    val mapH = videoH - railH - gutter
    val width = (mapH.toDouble() * paneW / paneH).roundToInt() + 2 * gutter
    if (width >= videoW - CUT_SLACK) return whole
    return if (side == Side.LEFT) {
        SideMsg.AndroidAutoView(0, 0, width, videoH)
    } else {
        SideMsg.AndroidAutoView(videoW - width, 0, videoW, videoH)
    }
}
