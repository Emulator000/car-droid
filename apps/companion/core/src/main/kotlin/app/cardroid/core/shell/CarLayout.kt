// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.TouchKind
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.roundToInt

/** A rectangle in the car screen's pixels, right and bottom exclusive. */
data class Box(val left: Int, val top: Int, val right: Int, val bottom: Int) {
    val width get() = right - left
    val height get() = bottom - top

    fun contains(x: Int, y: Int) = x in left until right && y in top until bottom
}

/** Which side of the car screen the driver sits on: the sidebar goes there. */
enum class Side { LEFT, RIGHT }

/** The sidebar's width on a key: the clock and the phone's status sit in it too. */
const val RAIL_DP = 88

/**
 * The sidebar's width inside Android Auto, whose bar already shows the clock and the phone's
 * status: the buttons only, at their full touch size.
 */
const val COMPACT_RAIL_DP = 64

/**
 * The car screen the shell lays out: its size and density (from the key's offer) and the
 * driver's side. The rail stands on the driver's side, [railDp] wide, or lies at the bottom,
 * [bottomRailPx] high, where Android Auto keeps its own on that screen. Apps fill the rest, as in
 * Android Auto: no margins round them, an 8 dp gap between two of them.
 */
data class Geometry(
    val width: Int,
    val height: Int,
    val densityDpi: Int,
    val side: Side,
    val railDp: Int = RAIL_DP,
    val bottomRailPx: Int = 0,
) {
    fun dp(n: Int) = (n * densityDpi + 80) / 160

    val railAtBottom get() = bottomRailPx > 0
    val railPx get() = if (railAtBottom) bottomRailPx else dp(railDp)
    val gapPx get() = dp(8)
    // A finger on the move hits it: the floating window's handle, dragged or tapped (to the next corner).
    val handlePx get() = dp(32)

    val rail
        get() = when {
            railAtBottom -> Box(0, height - bottomRailPx, width, height)
            side == Side.LEFT -> Box(0, 0, railPx, height)
            else -> Box(width - railPx, 0, width, height)
        }

    val appArea
        get() = when {
            railAtBottom -> Box(0, 0, width, height - bottomRailPx)
            side == Side.LEFT -> Box(railPx, 0, width, height)
            else -> Box(0, 0, width - railPx, height)
        }

    /** A floating window: a third of the app area wide, half of it high. */
    val floatingWidth get() = appArea.width / 3
    val floatingHeight get() = appArea.height / 2

    /** The screen [area] is laid out on: a full-screen split's takes the rail's place too. */
    fun forArea(area: Area): Geometry = if (area is Area.Split && area.fullscreen) copy(railDp = 0, bottomRailPx = 0) else this
}

/** Android Auto's rail lying at the bottom, in dp, when its height was never read on a screen. */
const val ANDROID_AUTO_BOTTOM_RAIL_DP = 80

/**
 * How high Car Droid's rail lies at the bottom of a [width]x[height] car screen ([densityDpi]),
 * 0 when it stands on the driver's side: where Android Auto keeps its own ([androidAutoRail], its
 * rail as its own layout names it, read while Android Auto is not narrowed). Not read yet: a
 * guess from the screen's shape, Android Auto laying its rail at the bottom of screens under
 * about 1.7:1 (800x480 is 1.67, its rail at the bottom; 1280x720 is 1.78, its rail on the side).
 */
fun bottomRailFor(width: Int, height: Int, densityDpi: Int, androidAutoRail: Bounds?): Int = when {
    androidAutoRail != null -> if (androidAutoRail.width > androidAutoRail.height) androidAutoRail.height else 0
    width * 10 < height * 17 -> (ANDROID_AUTO_BOTTOM_RAIL_DP * densityDpi + 80) / 160
    else -> 0
}

/** What the app area shows; apps are the shell's slots, each with a display of its own. */
sealed interface Area {
    data object Launcher : Area

    data class Single(val app: Int) : Area

    /**
     * Two apps side by side, [driver] on the driver's side with [share] of the width; [fullscreen]
     * over the whole car screen, the sidebar hidden (a film beside navigation).
     */
    data class Split(val driver: Int, val other: Int, val share: Float, val fullscreen: Boolean = false) : Area

    /** [floating] drawn small over [base], its top-left corner at [x], [y]. */
    data class Floating(val base: Int, val floating: Int, val x: Int, val y: Int) : Area

    /**
     * One app over the whole car screen, the sidebar hidden (a full-screen video), with the
     * window that floated over it still floating ([floating] at [x], [y]; navigation over a film).
     */
    data class Fullscreen(val app: Int, val floating: Int? = null, val x: Int = 0, val y: Int = 0) : Area
}

/** [this] area covers the whole car screen, the sidebar hidden: one app, or a split. */
val Area.isFullscreen: Boolean
    get() = this is Area.Fullscreen || (this is Area.Split && fullscreen)

/** The app in a floating window in [this] area, over another or over a full-screen one. */
val Area.floatingSlot: Int?
    get() = when (this) {
        is Area.Floating -> floating
        is Area.Fullscreen -> floating
        else -> null
    }

/**
 * Whether the app on [slot] has a small window in [area]: half of a split, or the floating
 * window. Android Auto's map shows there as its card (it does not drag); touched, it expands.
 */
fun smallWindow(area: Area, slot: Int): Boolean = when (area) {
    is Area.Split -> slot == area.driver || slot == area.other
    is Area.Floating -> slot == area.floating
    is Area.Fullscreen -> slot == area.floating
    Area.Launcher, is Area.Single -> false
}

/** What a layer of the car picture shows: the shell (sidebar and launcher), an app, or the floating window's handle. */
sealed interface Target {
    data object Shell : Target

    data class App(val slot: Int) : Target

    data object Handle : Target

    /** The gap between a split's two apps, a little wider than it: dragged, it resizes them; tapped, it shows the arrows. */
    data object Divider : Target

    /** A round arrow beside the split's grip, shown by a tap on it: a tap moves the divider a step to the [left] (else right). */
    data class SplitArrow(val left: Boolean) : Target
}

data class Layer(val target: Target, val box: Box)

/**
 * The car picture's layers, bottom first: the shell over the whole screen, then the apps; with
 * [splitArrows] a split's arrows on top, each where the divider can still go its way. While the
 * shell asks the driver to choose between Android Auto and Car Droid ([chooser]) it shows alone:
 * the apps of an earlier drive would cover the choice and take its taps.
 */
fun layers(g: Geometry, area: Area, splitArrows: Boolean = false, chooser: Boolean = false): List<Layer> {
    val out = mutableListOf(Layer(Target.Shell, Box(0, 0, g.width, g.height)))
    if (chooser) return out
    val a = g.appArea
    when (area) {
        Area.Launcher -> Unit
        is Area.Fullscreen -> {
            out += Layer(Target.App(area.app), Box(0, 0, g.width, g.height))
            area.floating?.let { floatingLayers(g, it, area.x, area.y, out) }
        }
        is Area.Single -> out += Layer(Target.App(area.app), a)
        is Area.Split -> splitLayers(g.forArea(area), area, splitArrows, out)
        is Area.Floating -> {
            out += Layer(Target.App(area.base), a)
            floatingLayers(g, area.floating, area.x, area.y, out)
        }
    }
    return out
}

/** A split's two apps, the divider between them and, with [splitArrows], its arrows. */
private fun splitLayers(g: Geometry, area: Area.Split, splitArrows: Boolean, out: MutableList<Layer>) {
    val a = g.appArea
    val driverWidth = ((a.width - g.gapPx) * area.share).roundToInt()
    val driver: Box
    val other: Box
    if (g.side == Side.LEFT) {
        driver = Box(a.left, a.top, a.left + driverWidth, a.bottom)
        other = Box(driver.right + g.gapPx, a.top, a.right, a.bottom)
    } else {
        driver = Box(a.right - driverWidth, a.top, a.right, a.bottom)
        other = Box(a.left, a.top, driver.left - g.gapPx, a.bottom)
    }
    out += Layer(Target.App(area.driver), driver)
    out += Layer(Target.App(area.other), other)
    // Over both apps' near edges, so a finger finds it although the gap itself is narrow.
    val gapLeft = minOf(driver.right, other.right)
    val reach = g.dp(DIVIDER_REACH_DP)
    out += Layer(Target.Divider, Box(gapLeft - reach, a.top, gapLeft + g.gapPx + reach, a.bottom))
    if (!splitArrows) return
    val size = g.dp(SPLIT_ARROW_DP)
    val space = g.dp(SPLIT_ARROW_SPACE_DP)
    val top = a.top + (a.height - size) / 2
    for (left in listOf(true, false)) {
        if (splitShareMoved(g, area.share, left) == area.share) continue
        val x = if (left) gapLeft - space - size else gapLeft + g.gapPx + space
        out += Layer(Target.SplitArrow(left), Box(x, top, x + size, top + size))
    }
}

/** A floating window and its handle above it, kept inside the app area. */
private fun floatingLayers(g: Geometry, slot: Int, x0: Int, y0: Int, out: MutableList<Layer>) {
    val (x, y) = clampFloating(g, x0, y0)
    val box = Box(x, y, x + g.floatingWidth, y + g.floatingHeight)
    out += Layer(Target.App(slot), box)
    out += Layer(Target.Handle, Box(box.left, box.top - g.handlePx, box.right, box.top))
}

/**
 * The floating window's four places, in the order a tap on its handle goes through them: the
 * driver's side at the bottom (where it starts) and at the top, then the other side at the top
 * and at the bottom. Inside Android Auto a drag reaches Car Droid without its starting point, so
 * the window moves by taps there.
 */
fun floatingCorners(g: Geometry): List<Pair<Int, Int>> {
    val a = g.appArea
    val driverX = if (g.side == Side.LEFT) a.left + g.gapPx else a.right - g.floatingWidth - g.gapPx
    val otherX = if (g.side == Side.LEFT) a.right - g.floatingWidth - g.gapPx else a.left + g.gapPx
    val bottom = a.bottom - g.floatingHeight - g.gapPx
    val top = a.top + g.handlePx + g.gapPx
    return listOf(driverX to bottom, driverX to top, otherX to top, otherX to bottom).map { (x, y) -> clampFloating(g, x, y) }
}

/** The corner after the one nearest the floating window at [x], [y]. */
fun nextFloatingCorner(g: Geometry, x: Int, y: Int): Pair<Int, Int> {
    val corners = floatingCorners(g)
    val (cx, cy) = clampFloating(g, x, y)
    val nearest = corners.indices.minBy { i -> val (px, py) = corners[i]; abs(px - cx).toLong() + abs(py - cy) }
    return corners[(nearest + 1) % corners.size]
}

/**
 * How far the split's divider reaches over each app, in dp: with the gap about 56 dp to aim at,
 * enough for a finger on the move (Android asks 48 dp of any touch target).
 */
const val DIVIDER_REACH_DP = 24

/** The narrowest an app of a split can be dragged to, in dp. */
const val MIN_PANE_DP = 160

/**
 * The driver's share of a split whose divider is dragged to the car's [x]: each app keeps at least
 * [MIN_PANE_DP] (the split then barely changes where that is all there is).
 */
fun splitShareAt(g: Geometry, x: Int): Float {
    val a = g.appArea
    val width = a.width - g.gapPx
    if (width <= 0) return 0.5f
    val driverWidth = if (g.side == Side.LEFT) x - a.left - g.gapPx / 2 else a.right - x - g.gapPx / 2
    val least = minOf(g.dp(MIN_PANE_DP), width / 2)
    return driverWidth.coerceIn(least, width - least).toFloat() / width
}

/** The split's arrows: their size (a round button a finger finds) and their distance from the gap, in dp. */
const val SPLIT_ARROW_DP = 56
const val SPLIT_ARROW_SPACE_DP = 8

/** How far a tap on a split's arrow moves its divider: a tenth of the width. */
const val SPLIT_STEP = 0.1f

/**
 * The driver's share of a split after a tap on its arrow to the [left] (else to the right): the
 * divider moves to the next tenth of the width that way, each app keeping at least [MIN_PANE_DP];
 * [share] itself when it can go no further. Inside Android Auto a drag reaches Car Droid without
 * its starting point (it starts at the last tap), so the divider moves by taps there.
 */
fun splitShareMoved(g: Geometry, share: Float, left: Boolean): Float {
    val width = g.appArea.width - g.gapPx
    if (width <= 0) return share
    val least = minOf(g.dp(MIN_PANE_DP), width / 2).toFloat() / width
    // The left app's share: the arrows go left and right on the screen, whichever side the driver's is.
    val leftShare = if (g.side == Side.LEFT) share else 1 - share
    val slack = 0.01f
    val tenth = if (left) ceil((leftShare - slack) / SPLIT_STEP) - 1 else floor((leftShare + slack) / SPLIT_STEP) + 1
    val moved = (tenth * SPLIT_STEP).coerceIn(least, 1 - least)
    if (abs(moved - leftShare) < 0.001f) return share
    return if (g.side == Side.LEFT) moved else 1 - moved
}

/** Where a new floating window goes: the driver's side, at the bottom. */
fun floatingStart(g: Geometry): Pair<Int, Int> {
    val a = g.appArea
    val x = if (g.side == Side.LEFT) a.left + g.gapPx else a.right - g.floatingWidth - g.gapPx
    return x to a.bottom - g.floatingHeight - g.gapPx
}

/** Keeps a floating window (and its handle above it) inside the app area. */
fun clampFloating(g: Geometry, x: Int, y: Int): Pair<Int, Int> {
    val a = g.appArea
    return x.coerceIn(a.left, a.right - g.floatingWidth) to y.coerceIn(a.top + g.handlePx, a.bottom - g.floatingHeight)
}

/**
 * The layers a car touch may reach: all of them, or while the picture is paused for driving only
 * the shell, which draws the paused card over everything (the apps under it get no taps).
 */
fun touchable(layers: List<Layer>, paused: Boolean): List<Layer> =
    if (paused) layers.filter { it.target == Target.Shell } else layers

/** A car touch on its way to a layer, in that layer's coordinates (the handle's in the car's). */
data class Routed(val target: Target, val touch: SideMsg.Touch)

/**
 * Sends each car gesture to the layer its first finger landed on, the topmost there, for the
 * whole gesture: a finger sliding over another app stays with the one it began on, clamped to
 * its edges.
 */
class TouchRouter {
    private var target: Target? = null

    fun route(touch: SideMsg.Touch, layers: List<Layer>): Routed? {
        if (touch.kind == TouchKind.Down) {
            val first = touch.pointers.firstOrNull() ?: return null
            target = layers.lastOrNull { it.box.contains(first.x, first.y) }?.target
        }
        val t = target ?: return null
        if (touch.kind == TouchKind.Up) target = null
        if (t == Target.Handle || t == Target.Divider || t is Target.SplitArrow) return Routed(t, touch)
        val box = layers.firstOrNull { it.target == t }?.box ?: return null
        val local = touch.pointers.map {
            it.copy(x = (it.x - box.left).coerceIn(0, box.width - 1), y = (it.y - box.top).coerceIn(0, box.height - 1))
        }
        return Routed(t, touch.copy(pointers = local))
    }
}

/**
 * The rail's arrow last tapped, while no other tap on the rail came after it ([arrow], where the
 * arrow was), and the middle of the rail's part that scrolls ([spot]), in the car screen's pixels.
 */
data class RailDrag(val arrow: Box, val spot: Pair<Int, Int>)

/**
 * Where a drag starts inside Android Auto, which tells how far a finger moved but never where it
 * went down ([app.cardroid.core.auto.SurfaceGestures]). At the last tap [tap] while that lies on
 * an app, the launcher, the split's grip or the floating window's bar: a driver taps an app, then
 * scrolls it. After a tap on the rail's arrow ([rail]), on the rail's part that scrolls: a driver
 * taps the arrow, then swipes the rail on. After a tap elsewhere on the rail or on a split arrow,
 * buttons a drag does nothing with (Home, say, which brings the launcher), or before any tap: in
 * the middle of the app in front [front]. With no app on show, on the launcher's own [spot] (the
 * middle of its apps, which side by side are one half of it), else in the middle of the app area.
 */
fun dragStart(
    g: Geometry,
    layers: List<Layer>,
    front: Int?,
    tap: Pair<Int, Int>?,
    spot: Pair<Int, Int>? = null,
    rail: RailDrag? = null,
): Pair<Int, Int> {
    if (tap != null) {
        val (x, y) = tap
        if (rail != null && rail.arrow.contains(x, y)) return rail.spot
        when (layers.lastOrNull { it.box.contains(x, y) }?.target) {
            is Target.App, Target.Handle, Target.Divider -> return tap
            Target.Shell -> if (g.appArea.contains(x, y)) return tap
            is Target.SplitArrow, null -> Unit
        }
    }
    val box = front?.let { slot -> layers.lastOrNull { it.target == Target.App(slot) }?.box }
    if (box == null && spot != null && g.appArea.contains(spot.first, spot.second)) return spot
    val b = box ?: g.appArea
    return (b.left + b.right) / 2 to (b.top + b.bottom) / 2
}

/**
 * The density that makes a [width]x[height] display count as a large screen (10.5 inches
 * across), so Chrome asks websites for their desktop versions there, as it does on any large
 * screen: never denser than the car's [carDpi], never under 96 dpi (pages stay readable).
 */
fun largeScreenDpi(width: Int, height: Int, carDpi: Int): Int {
    val across = kotlin.math.sqrt(width.toDouble() * width + height.toDouble() * height)
    return (across / LARGE_SCREEN_INCHES).toInt().coerceIn(MIN_PAGE_DPI, carDpi)
}

private const val LARGE_SCREEN_INCHES = 10.5
private const val MIN_PAGE_DPI = 96
