// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

/** An app running on the car, for the sidebar. */
data class Running(val slot: Int, val pkg: String, val navigation: Boolean, val visible: Boolean)

/**
 * What the car's app area shows, decided as Android Auto would: a navigation app stays on the
 * driver's side beside whatever app is opened, any other app replaces the one in front (it
 * stays in the sidebar), Home shows the launcher, and the user can split, join and float. A split
 * the user turned off stays off, for navigation too, until they split again.
 */
class ShellPolicy(private var geometry: Geometry) {
    private class App(val slot: Int, val pkg: String, val navigation: Boolean)

    private val apps = mutableListOf<App>() // most recently in front first
    private var nextSlot = 1

    /** False once the user joined a split: apps then open alone until they split again. */
    private var paired = true

    var area: Area = Area.Launcher
        private set

    /** What a full-screen app covers, shown again when it leaves full screen. */
    private var underFullscreen: Area? = null

    fun running(): List<Running> {
        val shown = shownSlots()
        val (unordered, hidden) = apps.partition { it.slot in shown }
        // As they sit on the screen, from the left (the rail lists them so).
        val visible = when (val a = area) {
            is Area.Split -> {
                val bySide = if (geometry.side == Side.LEFT) listOf(a.driver, a.other) else listOf(a.other, a.driver)
                unordered.sortedBy { bySide.indexOf(it.slot) }
            }
            else -> unordered
        }
        return (visible + hidden).map { Running(it.slot, it.pkg, it.navigation, it.slot in shown) }
    }

    /** Shows [pkg] (started on a new slot, or the one it runs on); returns its slot. */
    fun open(pkg: String, navigation: Boolean): Int {
        leaveFullscreen()
        val app = apps.firstOrNull { it.pkg == pkg } ?: App(nextSlot++, pkg, navigation)
        apps.remove(app)
        apps.add(0, app)
        val shown = area as? Area.Split
        if (shown != null) {
            // The split holds the last two apps opened: a new one takes the place of the one
            // opened longer ago, the other stays where it is; one already on show changes nothing.
            if (app.slot != shown.driver && app.slot != shown.other) {
                val driverOlder = apps.indexOfFirst { it.slot == shown.driver } > apps.indexOfFirst { it.slot == shown.other }
                area = if (driverOlder) split(app, app(shown.other)) else split(app(shown.driver), app)
            }
            return app.slot
        }
        if (navigation) {
            // Beside the app in front, unless the user turned the split off.
            val partner = shownApps().firstOrNull { !it.navigation }
            area = if (partner != null && paired) split(app, partner) else Area.Single(app.slot)
        } else {
            val nav = apps.firstOrNull { it.navigation }
            area = if (nav != null && paired) split(nav, app) else Area.Single(app.slot)
        }
        return app.slot
    }

    /**
     * A rail tap on an app already in the split: the two sides swap, the split stays (the tapped
     * app goes to the driver's side when it was on the other, and back). False when [slot] is not
     * in a split: the caller opens it as usual.
     */
    fun swap(slot: Int): Boolean {
        val a = area as? Area.Split ?: return false
        if (slot != a.driver && slot != a.other) return false
        area = split(app(a.other), app(a.driver))
        return true
    }

    /** The app in front: the one on show opened last (Back goes to it), null on the launcher. */
    fun front(): Int? {
        val shown = shownSlots()
        return apps.firstOrNull { it.slot in shown }?.slot
    }

    fun home() {
        underFullscreen = null
        area = Area.Launcher
    }

    /** The app on [slot] goes full screen (a video), or back to where it was. */
    fun fullscreen(slot: Int, on: Boolean) {
        val a = area
        if (on) {
            if (a is Area.Fullscreen || slot !in shownSlots()) return
            underFullscreen = a
            area = Area.Fullscreen(slot)
        } else if (a is Area.Fullscreen && a.app == slot) {
            leaveFullscreen()
        }
    }

    /**
     * The app the sidebar's full-screen button takes: the one shown, beside navigation the
     * other one, under a floating window the one below; none on the launcher.
     */
    fun fullscreenCandidate(): Int? = when (val a = area) {
        Area.Launcher -> null
        is Area.Single -> a.app
        is Area.Fullscreen -> a.app
        is Area.Floating -> a.base
        is Area.Split -> {
            val d = app(a.driver)
            val o = app(a.other)
            when {
                d.navigation && !o.navigation -> o.slot
                o.navigation && !d.navigation -> d.slot
                else -> frontOf(a.driver, a.other)
            }
        }
    }

    private fun leaveFullscreen() {
        val a = area as? Area.Fullscreen ?: return
        area = underFullscreen ?: Area.Single(a.app)
        underFullscreen = null
    }

    /** The app on [slot] closed (its display went empty). */
    /** Every app closed: only the launcher, no split waiting. */
    fun closeAll() {
        apps.clear()
        paired = false
        underFullscreen = null
        area = Area.Launcher
    }

    fun closed(slot: Int) {
        apps.removeAll { it.slot == slot }
        leaveFullscreen()
        area = when (val a = area) {
            is Area.Single -> if (a.app == slot) Area.Launcher else a
            is Area.Split -> when (slot) {
                a.driver -> Area.Single(a.other)
                a.other -> Area.Single(a.driver)
                else -> a
            }
            is Area.Floating -> when (slot) {
                a.base -> Area.Single(a.floating)
                a.floating -> Area.Single(a.base)
                else -> a
            }
            Area.Launcher, is Area.Fullscreen -> a
        }
    }

    /** Splits the app in front with another one (navigation first, else the previous app), or joins a split. */
    fun toggleSplit() {
        when (val a = area) {
            is Area.Split -> {
                paired = false
                // The app on the left stays (the first on the rail), whichever was opened last; it
                // is the app in front now, the first a later split pairs with.
                val stays = app(if (geometry.side == Side.LEFT) a.driver else a.other)
                apps.remove(stays)
                apps.add(0, stays)
                area = Area.Single(stays.slot)
            }
            is Area.Floating -> area = split(app(a.floating), app(a.base))
            is Area.Single -> {
                val front = app(a.app)
                val partner = (if (front.navigation) null else apps.firstOrNull { it.navigation })
                    ?: apps.firstOrNull { it !== front }
                    ?: return
                paired = true
                // Navigation keeps the driver's side, as when it opens beside an app.
                area = if (front.navigation) split(front, partner) else split(partner, front)
            }
            Area.Launcher, is Area.Fullscreen -> Unit
        }
    }

    /**
     * The app on [slot], in a small window (half of the split, the floating window), takes the
     * whole app area, as Android Auto's map card opens the full map when touched; the split
     * button gives the split back. Anything else changes nothing.
     */
    fun expand(slot: Int) {
        if (!smallWindow(area, slot)) return
        area = Area.Single(slot)
    }

    /** Floats the navigation app over the other one, or docks it back beside it. */
    fun toggleFloat() {
        area = when (val a = area) {
            is Area.Floating -> split(app(a.floating), app(a.base))
            is Area.Split -> {
                val d = app(a.driver)
                val o = app(a.other)
                when {
                    d.navigation && !o.navigation -> floating(o, d)
                    o.navigation && !d.navigation -> floating(d, o)
                    else -> a
                }
            }
            is Area.Single -> {
                val base = app(a.app)
                val nav = apps.firstOrNull { it.navigation }
                if (!base.navigation && nav != null) floating(base, nav) else a
            }
            Area.Launcher, is Area.Fullscreen -> a
        }
    }

    /** Drags the floating window, kept inside the app area. */
    fun moveFloating(dx: Int, dy: Int) {
        val a = area as? Area.Floating ?: return
        val (x, y) = clampFloating(geometry, a.x + dx, a.y + dy)
        area = a.copy(x = x, y = y)
    }

    /** A new car screen size: a floating window stays inside it. */
    fun resize(g: Geometry) {
        geometry = g
        val a = area as? Area.Floating ?: return
        val (x, y) = clampFloating(g, a.x, a.y)
        area = a.copy(x = x, y = y)
    }

    private fun app(slot: Int) = apps.first { it.slot == slot }

    private fun frontOf(a: Int, b: Int) = apps.first { it.slot == a || it.slot == b }.slot

    /** [driver] on the driver's side: 40% for navigation, half otherwise. */
    private fun split(driver: App, other: App) = Area.Split(
        driver.slot,
        other.slot,
        // Navigation keeps its larger side on either side of the split.
        when {
            driver.navigation -> NAVIGATION_SHARE
            other.navigation -> BESIDE_NAVIGATION_SHARE
            else -> 0.5f
        },
    )

    private fun floating(base: App, floating: App): Area {
        val (x, y) = floatingStart(geometry)
        return Area.Floating(base.slot, floating.slot, x, y)
    }

    private fun shownSlots(): Set<Int> = when (val a = area) {
        Area.Launcher -> emptySet()
        is Area.Single -> setOf(a.app)
        is Area.Split -> setOf(a.driver, a.other)
        is Area.Floating -> setOf(a.base, a.floating)
        is Area.Fullscreen -> setOf(a.app)
    }

    private fun shownApps() = apps.filter { it.slot in shownSlots() }

    companion object {
        /**
         * Navigation's share of a split: the larger side, about as wide as Android Auto's own
         * map card in its split (770 of 1280), which the window shows; a phone app lays itself
         * out for the narrower side.
         */
        const val NAVIGATION_SHARE = 0.66f

        /** The driver's side when navigation sits on the other one (it keeps its larger side). */
        const val BESIDE_NAVIGATION_SHARE = 0.34f
    }
}
