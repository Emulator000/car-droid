// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

/*
 * Android Auto's own layout, read from its dump (`dumpsys activity service
 * com.google.android.projection.gearhead`): its regions (where each kind of window goes, with
 * padding) and its focusable windows (which window takes the touches where). The launcher's
 * window shows the navigation app's display, but Android Auto may put its own windows over the
 * map (its dashboard cards, its keyboard, its app launcher): touches there reach them, not the
 * map. Read from Android Auto itself, the map, the keyboard and the dashboard are placed exactly,
 * whatever its layout (wide, narrowed, right-hand drive).
 */

/** A rectangle, left and top included, right and bottom not. */
data class Bounds(val left: Int, val top: Int, val right: Int, val bottom: Int) {
    val width: Int get() = right - left
    val height: Int get() = bottom - top

    fun overlaps(o: Bounds) = left < o.right && o.left < right && top < o.bottom && o.top < bottom

    /** This rectangle in the coordinates of one whose corner is [origin]. */
    fun relativeTo(origin: Bounds) = Bounds(left - origin.left, top - origin.top, right - origin.left, bottom - origin.top)
}

/**
 * What the launcher needs of Android Auto's layout: the navigation app's display on its picture
 * ([map]); its keyboard and its dashboard as they lie over the map, in the map's pixels; and
 * whether another of its windows takes the touches over part of the map ([mapCovered]).
 */
data class AndroidAutoLayout(
    val map: Bounds,
    val keyboardOnMap: Bounds?,
    val dashboardOnMap: Bounds?,
    val mapCovered: Boolean,
    /**
     * The map's card, in the map's pixels: where the navigation app's window takes the touches,
     * less Android Auto's own windows beside it. Android Auto's split (its dashboard beside the
     * map) shows only this part, and the navigation app keeps its controls in it.
     */
    val card: Bounds,
    /** Android Auto's rail on its picture, when its layout names it. */
    val rail: Bounds? = null,
)

private val RECT = Regex("""Rect\((-?\d+), (-?\d+) - (-?\d+), (-?\d+)\)""")
private val REGION = Regex("""([A-Z_]+)=RegionInfo\{bounds=(Rect\([^)]*\)), padding=(Rect\([^)]*\))""")
private val FOCUSABLE = Regex("""\(([^,()]+), (Rect\([^)]*\))\)""")

private fun rect(s: String): Bounds? = RECT.find(s)?.groupValues?.let { Bounds(it[1].toInt(), it[2].toInt(), it[3].toInt(), it[4].toInt()) }

/** A region's room for its window: its bounds less its padding (given as left, top, right, bottom). */
private fun inner(bounds: Bounds, padding: Bounds) =
    Bounds(bounds.left + padding.left, bounds.top + padding.top, bounds.right - padding.right, bounds.bottom - padding.bottom)

/**
 * Android Auto's rail as its dump names it (its `RAIL` region), whatever it shows (no map
 * needed): standing on the side or lying at the bottom, where Car Droid's goes too.
 */
fun androidAutoRailIn(dump: String): Bounds? {
    val regionLine = dump.lineSequence().firstOrNull { "regionInfoMap:" in it } ?: return null
    return REGION.findAll(regionLine).firstOrNull { it.groupValues[1] == "RAIL" }?.let { rect(it.groupValues[2]) }
}

/** Android Auto's layout from its dump; null when the dump has no regions. */
fun parseAndroidAutoLayout(dump: String): AndroidAutoLayout? {
    val regionLine = dump.lineSequence().firstOrNull { "regionInfoMap:" in it } ?: return null
    val regions = REGION.findAll(regionLine).associate { m ->
        m.groupValues[1] to inner(rect(m.groupValues[2])!!, rect(m.groupValues[3])!!)
    }
    val map = regions["MAP"] ?: return null
    val focusable = dump.lineSequence().firstOrNull { "Focusable windows:" in it }
        ?.let { line -> FOCUSABLE.findAll(line).mapNotNull { m -> rect(m.groupValues[2])?.let { m.groupValues[1].trim() to it } }.toList() }
        .orEmpty()
    val dashboardShown = focusable.any { (name, _) -> name.endsWith(":Dashboard") }
    // Android Auto's own windows over the map, other than its rail and its dashboard: a cover.
    val covered = focusable.any { (name, r) ->
        name.startsWith("com.google.android.projection.gearhead:") && !name.endsWith(":GhFacetBar") &&
            !name.endsWith(":Dashboard") && r.overlaps(map)
    } || focusable.any { (name, r) -> name.startsWith("Gh") && r.overlaps(map) }
    // The navigation app's own window (not one of Android Auto's), cut where Android Auto's
    // windows lie beside it.
    val nav = focusable.firstOrNull { (name, _) ->
        !name.startsWith("com.google.android.projection.gearhead:") && !name.startsWith("Gh")
    }?.second
    // Only its width: while one types Android Auto ends the window above its keyboard, which the
    // launcher draws over the card's bottom anyway.
    var card = nav?.let { Bounds(maxOf(it.left, map.left), map.top, minOf(it.right, map.right), map.bottom) } ?: map
    // Only beside it (Android Auto's dashboard column): its keyboard lies over the map's bottom
    // while one types and does not make the card shorter.
    for ((name, r) in focusable) {
        if (!name.startsWith("com.google.android.projection.gearhead:") || !r.overlaps(card)) continue
        if (r.left > card.left && r.top <= card.top && r.bottom >= card.bottom) card = card.copy(right = minOf(card.right, r.left))
    }
    return AndroidAutoLayout(
        rail = regions["RAIL"],
        card = card.relativeTo(map),
        map = map,
        keyboardOnMap = regions["MAP_IME"]?.relativeTo(map),
        dashboardOnMap = regions["DASHBOARD"]?.takeIf { dashboardShown }?.relativeTo(map),
        mapCovered = covered,
    )
}

/**
 * The middle of the first app icon along Android Auto's rail, from whether each pixel along its
 * middle line is bright ([bright]): the first bright run at least [minRun] long (an icon is 68;
 * the clock, a badge, the microphone and the launcher button are much shorter), dark gaps of up
 * to [gap] pixels inside it ignored. The navigation app is always the first icon (its
 * "hotseat_one").
 */
fun firstIconCenter(bright: BooleanArray, minRun: Int = 48, gap: Int = 2): Int? {
    var start = -1
    var lastBright = -1
    for (i in bright.indices) {
        if (!bright[i]) continue
        if (start < 0 || i - lastBright > gap + 1) {
            if (start >= 0 && lastBright - start + 1 >= minRun) return (start + lastBright) / 2
            start = i
        }
        lastBright = i
    }
    return if (start >= 0 && lastBright - start + 1 >= minRun) (start + lastBright) / 2 else null
}

/**
 * The middle of Android Auto's layout button (its split on or off) along its rail: the last
 * control down an [upright] rail (clock at the top), the first one along a rail lying at the
 * bottom (clock at the right end).
 */
fun layoutButtonCenter(bright: BooleanArray, upright: Boolean): Int? =
    if (upright) firstIconCenter(bright.reversedArray(), minRun = 16)?.let { bright.size - 1 - it }
    else firstIconCenter(bright, minRun = 16)
