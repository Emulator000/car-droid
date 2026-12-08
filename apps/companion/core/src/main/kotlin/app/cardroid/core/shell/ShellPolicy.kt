// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import kotlin.math.roundToInt

/** An app running on the car, for the sidebar. */
data class Running(val slot: Int, val pkg: String, val navigation: Boolean, val visible: Boolean)

/**
 * What the car's app area shows, decided as Android Auto would: a navigation app stays on the
 * driver's side beside whatever app is opened, any other app replaces the one in front (it
 * stays in the sidebar), Home shows the launcher, and the user can split, join and float. A split
 * the user turned off stays off, for navigation too, until they split again. In an app area too
 * narrow for two apps (inside Android Auto, beside its media card) a split shows the app in front
 * alone, and comes back once the area is wide enough. Full screen hides the sidebar and keeps what
 * goes with the app: the other app of a split beside it, a floating window over it.
 */
class ShellPolicy(private var geometry: Geometry) {
    private class App(val slot: Int, val pkg: String, val navigation: Boolean)

    private val apps = mutableListOf<App>() // most recently in front first
    private var nextSlot = 1

    /** False once the user joined a split: apps then open alone until they split again. */
    private var paired = true

    /**
     * The split size the user dragged to, as the driver's share with navigation (if any) on the
     * driver's side; null until then, when a split starts at Android Auto's sizes. New splits take
     * it, mirrored when navigation sits on the other side. The caller keeps it between sessions.
     */
    var savedShare: Float? = null

    /** The area the user's choices make, a split included even where it does not fit. */
    private var wanted: Area = Area.Launcher

    /** What the app area shows: [wanted], with a split that does not fit as its app in front. */
    val area: Area
        get() = when (val a = wanted) {
            is Area.Split -> when {
                fits(a) -> a
                a.fullscreen -> Area.Fullscreen(frontOf(a.driver, a.other))
                else -> Area.Single(frontOf(a.driver, a.other))
            }
            else -> a
        }

    /** The app area holds two apps side by side. */
    fun splitFits(): Boolean = geometry.appArea.width >= geometry.dp(MIN_SPLIT_DP)

    /** [split] holds two apps side by side where it lies: the app area, or the whole screen full screen. */
    private fun fits(split: Area.Split) = geometry.forArea(split).appArea.width >= geometry.dp(MIN_SPLIT_DP)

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
        val shown = wanted as? Area.Split
        if (shown != null) {
            // The split holds the last two apps opened: a new one takes the place of the one
            // opened longer ago, the other stays where it is; one already on show changes nothing.
            if (app.slot != shown.driver && app.slot != shown.other) {
                val driverOlder = apps.indexOfFirst { it.slot == shown.driver } > apps.indexOfFirst { it.slot == shown.other }
                wanted = if (driverOlder) split(app, app(shown.other)) else split(app(shown.driver), app)
            }
            return app.slot
        }
        if (navigation) {
            // Beside the app in front, unless the user turned the split off.
            val partner = shownApps().firstOrNull { !it.navigation }
            wanted = if (partner != null && paired) split(app, partner) else Area.Single(app.slot)
        } else {
            val nav = apps.firstOrNull { it.navigation }
            wanted = if (nav != null && paired) split(nav, app) else Area.Single(app.slot)
        }
        return app.slot
    }

    /**
     * A rail tap on an app already in the split: the two sides swap, the split stays (the tapped
     * app goes to the driver's side when it was on the other, and back). False when [slot] is not
     * in a split on show (one too narrow shows a single app): the caller opens it as usual.
     */
    fun swap(slot: Int): Boolean {
        val a = area as? Area.Split ?: return false
        if (slot != a.driver && slot != a.other) return false
        // Mirrored: each app keeps its width on its new side.
        wanted = a.copy(driver = a.other, other = a.driver, share = mirror(a.share))
        return true
    }

    /**
     * A saved layout: the apps on [driver] and [other], both open, side by side with [share] of the
     * width on the driver's side, even after the user turned splitting off. The one to watch (not
     * navigation) comes in front, shown alone where two do not fit. False when either is not open.
     */
    fun arrange(driver: Int, other: Int, share: Float): Boolean {
        if (driver == other) return false
        val d = apps.firstOrNull { it.slot == driver } ?: return false
        val o = apps.firstOrNull { it.slot == other } ?: return false
        underFullscreen = null
        val (front, behind) = if (o.navigation && !d.navigation) d to o else o to d
        apps.remove(front)
        apps.remove(behind)
        apps.addAll(0, listOf(front, behind))
        paired = true
        wanted = Area.Split(driver, other, share.coerceIn(MIN_LAYOUT_SHARE, 1f - MIN_LAYOUT_SHARE))
        return true
    }

    /** The app in front: the one on show opened last (Back goes to it), null on the launcher. */
    fun front(): Int? {
        val shown = shownSlots()
        return apps.firstOrNull { it.slot in shown }?.slot
    }

    fun home() {
        underFullscreen = null
        wanted = Area.Launcher
    }

    /**
     * The app on [slot] goes full screen (a video), or back to where it was. In a split the other
     * app stays beside it (navigation beside a film), the two over the whole screen.
     */
    fun fullscreen(slot: Int, on: Boolean) {
        val a = wanted
        if (on) {
            if (area.isFullscreen || slot !in shownSlots()) return
            if (a is Area.Split) {
                wanted = a.copy(fullscreen = true)
                return
            }
            underFullscreen = a
            // The app under a floating window goes full screen with the window still over it.
            wanted = if (a is Area.Floating && a.base == slot) Area.Fullscreen(slot, a.floating, a.x, a.y) else Area.Fullscreen(slot)
        } else if ((a is Area.Fullscreen && a.app == slot) || (a is Area.Split && (slot == a.driver || slot == a.other))) {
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
        val split = wanted as? Area.Split
        if (split != null) {
            wanted = split.copy(fullscreen = false)
            return
        }
        val a = wanted as? Area.Fullscreen ?: return
        // The floating window comes back where it was moved to meanwhile.
        val under = underFullscreen
        wanted = if (under is Area.Floating && a.floating == under.floating) under.copy(x = a.x, y = a.y) else under ?: Area.Single(a.app)
        underFullscreen = null
    }

    /** Every app closed: only the launcher, no split waiting. */
    fun closeAll() {
        apps.clear()
        paired = false
        underFullscreen = null
        wanted = Area.Launcher
    }

    /** The app on [slot] closed (its display went empty). */
    fun closed(slot: Int) {
        apps.removeAll { it.slot == slot }
        val full = wanted
        if (full is Area.Fullscreen && full.floating == slot) {
            // The window over a full-screen app closed: the app stays full screen, alone.
            wanted = Area.Fullscreen(full.app)
            underFullscreen = Area.Single(full.app)
            return
        }
        leaveFullscreen()
        wanted = when (val a = wanted) {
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

    /**
     * Splits the app in front with another one (navigation first, else the previous app), or joins a
     * split. Nothing where two apps do not fit side by side.
     */
    fun toggleSplit() {
        if (!splitFits()) return
        when (val a = wanted) {
            is Area.Split -> {
                paired = false
                // The app on the left stays (the first on the rail), whichever was opened last; it
                // is the app in front now, the first a later split pairs with.
                val stays = app(if (geometry.side == Side.LEFT) a.driver else a.other)
                apps.remove(stays)
                apps.add(0, stays)
                wanted = Area.Single(stays.slot)
            }
            is Area.Floating -> wanted = split(app(a.floating), app(a.base))
            is Area.Single -> {
                val front = app(a.app)
                val partner = (if (front.navigation) null else apps.firstOrNull { it.navigation })
                    ?: apps.firstOrNull { it !== front }
                    ?: return
                paired = true
                // Navigation keeps the driver's side, as when it opens beside an app.
                wanted = if (front.navigation) split(front, partner) else split(partner, front)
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
        wanted = Area.Single(slot)
    }

    /** Floats the navigation app over the other one, or docks it back beside it. */
    fun toggleFloat() {
        wanted = when (val a = wanted) {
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

    /** The split's driver side takes [share] of the width (its divider dragged), remembered for new splits. */
    fun resizeSplit(share: Float) {
        val a = wanted as? Area.Split ?: return
        wanted = a.copy(share = share)
        savedShare = if (navigationOnlyOther(app(a.driver), app(a.other))) mirror(share) else share
    }

    /** A tap on the split's arrow to the [left] (else right): the divider a step that way ([splitShareMoved]), remembered as a drag's is. */
    fun moveSplit(left: Boolean) {
        val a = wanted as? Area.Split ?: return
        resizeSplit(splitShareMoved(geometry.forArea(a), a.share, left))
    }

    /** Drags the floating window, kept inside the app area. */
    fun moveFloating(dx: Int, dy: Int) {
        when (val a = wanted) {
            is Area.Floating -> clampFloating(geometry, a.x + dx, a.y + dy).let { (x, y) -> wanted = a.copy(x = x, y = y) }
            is Area.Fullscreen -> if (a.floating != null) clampFloating(geometry, a.x + dx, a.y + dy).let { (x, y) -> wanted = a.copy(x = x, y = y) }
            else -> Unit
        }
    }

    /** The floating window to its next corner (a tap on its handle; see [nextFloatingCorner]). */
    fun nextFloatingCorner() {
        when (val a = wanted) {
            is Area.Floating -> nextFloatingCorner(geometry, a.x, a.y).let { (x, y) -> wanted = a.copy(x = x, y = y) }
            is Area.Fullscreen -> if (a.floating != null) nextFloatingCorner(geometry, a.x, a.y).let { (x, y) -> wanted = a.copy(x = x, y = y) }
            else -> Unit
        }
    }

    /**
     * A new car screen size: a floating window stays inside it, a split shows its app in front
     * alone while the area is too narrow for two ([area]).
     */
    fun resize(g: Geometry) {
        geometry = g
        when (val a = wanted) {
            is Area.Floating -> clampFloating(g, a.x, a.y).let { (x, y) -> wanted = a.copy(x = x, y = y) }
            is Area.Fullscreen -> if (a.floating != null) clampFloating(g, a.x, a.y).let { (x, y) -> wanted = a.copy(x = x, y = y) }
            else -> Unit
        }
    }

    private fun app(slot: Int) = apps.first { it.slot == slot }

    private fun frontOf(a: Int, b: Int) = apps.first { it.slot == a || it.slot == b }.slot

    /**
     * [driver] on the driver's side: the size the user dragged to, else navigation's larger side,
     * else half. Navigation keeps its size on either side of the split.
     */
    private fun split(driver: App, other: App): Area.Split {
        val saved = savedShare
        val share = when {
            saved != null -> if (navigationOnlyOther(driver, other)) mirror(saved) else saved
            driver.navigation -> NAVIGATION_SHARE
            other.navigation -> BESIDE_NAVIGATION_SHARE
            else -> 0.5f
        }
        return Area.Split(driver.slot, other.slot, share)
    }

    /** The other side's share, rounded so a mirrored default is the other default exactly. */
    private fun mirror(share: Float) = (1f - share).let { (it * 10_000).roundToInt() / 10_000f }

    /** Navigation on the other side only: its size, saved for the driver's side, is mirrored. */
    private fun navigationOnlyOther(driver: App, other: App) = other.navigation && !driver.navigation

    private fun floating(base: App, floating: App): Area {
        val (x, y) = floatingStart(geometry)
        return Area.Floating(base.slot, floating.slot, x, y)
    }

    private fun shownSlots(): Set<Int> = when (val a = area) {
        Area.Launcher -> emptySet()
        is Area.Single -> setOf(a.app)
        is Area.Split -> setOf(a.driver, a.other)
        is Area.Floating -> setOf(a.base, a.floating)
        is Area.Fullscreen -> setOfNotNull(a.app, a.floating)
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

        /**
         * The narrowest app area for a split: the narrower side then still gets about 160 dp. Android
         * Auto's own split leaves Car Droid less than this beside its media card on most screens.
         */
        const val MIN_SPLIT_DP = 480

        /** The narrowest side a saved layout opens with; a drag keeps each app wider still ([MIN_PANE_DP]). */
        const val MIN_LAYOUT_SHARE = 0.1f
    }
}
