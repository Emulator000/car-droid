// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import app.cardroid.debug.AppLog
import android.content.Context
import android.content.pm.ApplicationInfo
import android.graphics.Paint
import android.graphics.Path
import android.os.Handler
import android.os.SystemClock
import android.view.KeyEvent
import android.view.Surface
import app.cardroid.ICarDisplay
import app.cardroid.ICarDisplayListener
import app.cardroid.R
import app.cardroid.core.display.DisplaySpec
import app.cardroid.core.display.toMotion
import app.cardroid.core.shell.Area
import app.cardroid.core.shell.AndroidAutoLayout
import app.cardroid.core.shell.Bounds
import app.cardroid.core.shell.Fit
import app.cardroid.core.shell.parseAndroidAutoLayout
import app.cardroid.core.shell.androidAutoMapOrigin
import app.cardroid.core.shell.androidAutoTouch
import app.cardroid.core.shell.KeyboardPlace
import app.cardroid.core.shell.androidAutoKeyboardSpot
import app.cardroid.core.shell.androidAutoViewFor
import app.cardroid.core.shell.keyboardPlace
import app.cardroid.core.shell.view
import app.cardroid.core.shell.Rail
import app.cardroid.core.shell.Box
import app.cardroid.core.shell.fillFit
import app.cardroid.core.shell.fillsItsPlace
import app.cardroid.core.shell.largeScreenDpi
import app.cardroid.core.shell.Geometry
import app.cardroid.core.shell.Layer
import app.cardroid.core.shell.OwnFullscreen
import app.cardroid.core.shell.ShellPolicy
import app.cardroid.core.shell.Side
import app.cardroid.core.shell.Target
import app.cardroid.core.shell.TouchRouter
import app.cardroid.core.shell.floatingSlot
import app.cardroid.core.shell.isFullscreen
import app.cardroid.core.shell.SavedLayout
import app.cardroid.core.sites.shippedSites
import app.cardroid.core.shell.layers
import app.cardroid.core.shell.touchable
import app.cardroid.core.shell.splitShareAt
import app.cardroid.core.shell.SPLIT_ARROW_DP
import app.cardroid.core.brand.BrandTokens
import app.cardroid.core.shell.ANDROID_AUTO_BOTTOM_RAIL_DP
import app.cardroid.core.shell.androidAutoRailIn
import app.cardroid.core.shell.bottomRailFor
import app.cardroid.core.shell.smallWindow
import app.cardroid.core.shell.closestIcon
import app.cardroid.core.shell.iconDistance
import app.cardroid.core.shell.iconGrid
import androidx.core.content.edit
import androidx.core.graphics.drawable.toBitmap
import app.cardroid.core.side.SideMsg
import app.cardroid.core.sites.Engine
import app.cardroid.core.sites.StreamingSite
import androidx.browser.customtabs.CustomTabsClient
import androidx.browser.customtabs.CustomTabsIntent
import app.cardroid.browser.SiteEngine
import app.cardroid.core.side.TouchKind
import kotlin.math.abs

/**
 * The car shell on the phone: the shell's own display (sidebar and launcher), one display per
 * app on the car, the [ShellPolicy] deciding what the app area shows, and the [Compositor]
 * drawing it all into the encoder. Every call comes on the car display service's thread
 * ([handler]); the helper's reports are moved onto it.
 */
class CarShell(
    private val context: Context,
    private val helper: ICarDisplay,
    spec: DisplaySpec,
    output: Surface,
    private val handler: Handler,
    /** The encoder's frame rate, which the compositor follows. */
    fps: Int,
    /** Performance mode: Android Auto's map captured as fast as the phone can. */
    private val performance: Boolean,
    private val onAndroidAuto: () -> Unit,
    /** A message for the key: the touches on Android Auto's map, for Android Auto behind the mirror. */
    private val toKey: (app.cardroid.core.side.SideMsg) -> Unit,
    /**
     * Car Droid inside Android Auto (no key of ours): the picture goes into Android Auto's map
     * surface of [outputSize], the layout at [content] in it. There Android Auto's own map and
     * its rail are one tap away, so the launcher offers neither.
     */
    private val insideAndroidAuto: Boolean = false,
    outputSize: Pair<Int, Int> = spec.width to spec.height,
    content: Box = Box(0, 0, spec.width, spec.height),
) {
    /**
     * An app's place: its display. For a car screen, the display shows the navigation app's own
     * Android Auto display ([source], [srcW]x[srcH]) and the touches go to that source.
     */
    private class Slot(
        val pkg: String,
        val displayId: Int,
        val surface: Surface,
        var width: Int,
        var height: Int,
        val source: Int = -1,
        val srcW: Int = 0,
        val srcH: Int = 0,
        /** Android Auto's rail, to place a touch on its picture (null: unknown). */
        val rail: Rail? = null,
        /** Fixed for the display's life: a density change makes apps leave full screen. */
        val density: Int = 160,
    ) {
        /** The package actually drawing here, when not [pkg] itself (a service in a Chrome tab). */
        var drawnBy: String? = null
    }

    // Inside Android Auto the rail is narrower: its bar shows the clock and the phone's status.
    // On a key it goes where Android Auto keeps its own (at the bottom of an 800x480 screen), as
    // remembered for this screen or guessed from its shape until Android Auto's is read.
    private var geometry = Geometry(
        spec.width, spec.height, spec.densityDpi, Side.LEFT,
        railDp = if (insideAndroidAuto) app.cardroid.core.shell.COMPACT_RAIL_DP else app.cardroid.core.shell.RAIL_DP,
        bottomRailPx = if (insideAndroidAuto) 0 else RailPlace.remembered(context, spec.width, spec.height, spec.densityDpi)
            ?: bottomRailFor(spec.width, spec.height, spec.densityDpi, null),
    )

    /** Android Auto's rail was read this session (its place is then known, not guessed). */
    private var railRead = false

    /** How thick Android Auto's rail is (its height lying at the bottom, its width standing). */
    private var androidAutoRailPx = geometry.dp(ANDROID_AUTO_BOTTOM_RAIL_DP)
    private var dpi = spec.densityDpi
    private val compositor = Compositor(output, outputSize.first, outputSize.second, content, fps)
    /** The car moves and the user has not accepted passenger use: only the shell is drawn. */
    private var paused = false
    private val policy = ShellPolicy(geometry).apply { savedShare = SplitSetting.load(context) }
    private val router = TouchRouter()
    private val slots = HashMap<Int, Slot>()
    private val shellSurface = compositor.newSource(SHELL, spec.width, spec.height)
    val shellDisplay = helper.createDisplay(shellSurface, spec.width, spec.height, dpi, false, false)

    /** The split's two arrows side by side, drawn once at the size the car shows them ([drawSplitArrows]). */
    private val arrowSurface = compositor.newSource(ARROWS, 2, 1)
    private var arrowPx = 0

    /** The split's arrows are on show (a tap on its grip); they go after a while unused. */
    private var splitArrows = false
    private val hideSplitArrows = Runnable { if (!released) showSplitArrows(false) }

    /** The picture as a drag inside Android Auto finds it ([dragStart]), for Android Auto's thread. */
    private class DragScene(val geometry: Geometry, val layers: List<Layer>, val front: Int?)

    @Volatile private var dragScene = DragScene(geometry, emptyList(), null)

    private var current: List<Layer> = emptyList()
        set(value) {
            field = value
            sceneChanged()
        }
    private var encoding = false
    private var downTimeMs = 0L
    private var dragFrom: Pair<Int, Int>? = null
    private var dragMoved = 0

    /** Full screen asked by the sidebar's button: the car's Back leaves it. */
    private var sidebarFullscreen = false

    /** Full screen because the app hid its system bars (its own full-screen video). */
    private var appFullscreen = false
    private val prefs by lazy { context.getSharedPreferences(PREFS, Context.MODE_PRIVATE) }
    private val ownFullscreen by lazy { OwnFullscreen(prefs.getStringSet(BACK_CLOSERS, null).orEmpty().toSet()) }
    private val watcher = java.util.concurrent.Executors.newSingleThreadExecutor()

    /** Set by release(): callbacks queued before it find the shell gone and do nothing. */
    @Volatile private var released = false

    /**
     * Once a second while the car shows an app: has the app in front hidden its system bars (a
     * full-screen video)? Then the shell hides its sidebar too, and shows it again after.
     */
    private var ticks = 0

    /** Navigation apps with an Android Auto car screen now, for the launcher's tile. */
    private var carScreens: List<String> = emptyList()

    private fun findCarScreens() {
        // A callback queued before release() may still come: the watcher is gone by then. Inside
        // Android Auto there is no Android Auto picture of ours to follow.
        if (released || insideAndroidAuto) return
        val navs = navigationApps.toList()
        watcher.execute {
            val screens = navs.associateWith { runCatching { helper.carScreenOf(it) }.getOrDefault(IntArray(0)) }
            val found = navs.filter { (screens[it]?.size ?: 0) >= 3 }
            // Android Auto's rail, until read once: only while the launcher has not narrowed it
            // (narrowed, its rail always lies at the bottom).
            val dump = if (found.isEmpty() && railRead) null else runCatching { helper.androidAutoLayout() }.getOrNull()
            val layout = if (found.isEmpty() || dump == null) null else runCatching { parseAndroidAutoLayout(dump) }.getOrNull()
            val rail = dump?.let { androidAutoRailIn(it) }
            handler.post {
                if (rail != null && !narrowed()) followAndroidAutoRail(rail)
                if (found != carScreens) {
                    carScreens = found
                    publish()
                }
                followCarScreens(screens)
                reviveMaps(screens)
                if (layout != androidAutoLayout) {
                    androidAutoLayout = layout
                    AppLog.i(TAG) { "Android Auto's layout: $layout" }
                    // The map's card may have changed (Android Auto's own split on or off).
                    if (slots.values.any { it.source >= 0 }) layout()
                }
                mapAlone()
            }
        }
    }

    /**
     * Android Auto makes a navigation app's display anew when its own screens change (back from
     * Android Auto, a new session): a capture of the old one shows a frozen map. Each car screen on
     * show follows its app's display as it is now ([screens]: id, width, height, rail).
     */
    private fun followCarScreens(screens: Map<String, IntArray>) {
        var moved = false
        for ((slot, s) in slots.toMap()) {
            if (s.source < 0) continue
            val now = screens[s.pkg.removePrefix(CAR_SCREEN)]?.takeIf { it.size >= 3 } ?: continue
            if (now[0] == s.source && now[1] == s.srcW && now[2] == s.srcH && railOf(now) == s.rail) continue
            AppLog.i(TAG) { "${s.pkg}: Android Auto's map moved to display ${now[0]} (${now[1]}x${now[2]}), the capture follows" }
            slots.remove(slot)
            runCatching { helper.releaseDisplay(s.displayId) }
            compositor.releaseSource(slot)
            moved = true
        }
        if (moved) layout()
    }

    /** Whether the launcher has Android Auto narrowed (a map card on show). */
    private fun narrowed() = viewTold?.let { it != SideMsg.AndroidAutoView(0, 0, geometry.width, geometry.height) } ?: false

    /**
     * Car Droid's rail goes where Android Auto keeps its own ([rail], as its layout names it):
     * lying at the bottom, as high; standing, on the driver's side. Remembered for this screen.
     */
    private fun followAndroidAutoRail(rail: Bounds) {
        railRead = true
        androidAutoRailPx = minOf(rail.width, rail.height)
        if (insideAndroidAuto) return
        val bottom = bottomRailFor(geometry.width, geometry.height, geometry.densityDpi, rail)
        RailPlace.remember(context, geometry.width, geometry.height, geometry.densityDpi, bottom)
        if (bottom == geometry.bottomRailPx) return
        AppLog.i(TAG) { "Android Auto's rail at $rail: Car Droid's ${if (bottom > 0) "at the bottom, $bottom high" else "on the side"}" }
        geometry = geometry.copy(bottomRailPx = bottom)
        policy.resize(geometry)
        layout()
    }

    private val immersiveWatch: Runnable = object : Runnable {
        override fun run() {
            handler.postDelayed(this, IMMERSIVE_EVERY_MS)
            if (ticks++ % CAR_SCREEN_EVERY == 0) findCarScreens()
            if (!encoding) return
            val slot = policy.fullscreenCandidate() ?: return
            val s = slots[slot] ?: return
            val watched = s.drawnBy ?: s.pkg
            if (watched == DESKTOP || watched.startsWith("site:") || watched.startsWith(CAR_SCREEN)) return
            watcher.execute {
                val hidden = runCatching { helper.hidesSystemBars(watched, s.displayId) }.getOrDefault(false)
                handler.post { onImmersive(slot, hidden) }
            }
        }
    }

    private fun onImmersive(slot: Int, hidden: Boolean) {
        val full = policy.area.isFullscreen
        val takes = ownFullscreen.takes(slot, hidden)
        if (takes && !full) {
            policy.fullscreen(slot, true)
            appFullscreen = policy.area.isFullscreen
            if (appFullscreen) layout()
        } else if (!hidden && full && appFullscreen && slot == policy.fullscreenCandidate()) {
            policy.fullscreen(slot, false)
            layout()
        }
    }

    private val listener = object : ICarDisplayListener.Stub() {
        override fun onTopActivity(displayId: Int, component: String) = Unit

        override fun onDisplayEmpty(displayId: Int) {
            handler.post { displayEmptied(displayId) }
        }
    }

    private val actions = object : ShellActions {
        override fun open(pkg: String, activity: String) {
            post {
                if (!insideAndroidAuto && CarScreenSetting.inLauncher(context) && isNavigation(pkg)) openNavigation(pkg, "$pkg/$activity")
                else openApp(pkg, "$pkg/$activity")
            }
        }

        override fun openTyped(component: String, action: String, type: String) {
            post { openTypedApp(component, action, type) }
        }

        override fun openSite(site: StreamingSite) {
            post { showSite(site) }
        }

        override fun openCarScreen(pkg: String) {
            post {
                // Android Auto's map inside the launcher is opt-in (it keeps Android Auto drawing in
                // the background); otherwise the tile takes the car to Android Auto's navigation.
                if (CarScreenSetting.inLauncher(context)) showMap(pkg) { openApp(CAR_SCREEN + pkg, null) } else onAndroidAuto()
            }
        }

        override fun desktop() {
            post { openApp(DESKTOP, null) }
        }

        override fun bringBack(slot: Int) {
            post {
                // An app already in the split: the two sides swap, the split stays.
                if (policy.swap(slot)) {
                    AppLog.i(TAG) { "split sides swapped: ${policy.area}" }
                    layout()
                } else {
                    // From the open apps, not from the displays: a map out of view loses its
                    // capture when Android Auto makes its display anew, and comes back with a new one.
                    policy.running().firstOrNull { it.slot == slot }?.let { app ->
                        if (app.pkg.startsWith(CAR_SCREEN)) {
                            showMap(app.pkg.removePrefix(CAR_SCREEN)) { openApp(app.pkg, null) }
                        } else {
                            openApp(app.pkg, null)
                        }
                    }
                }
            }
        }

        override fun home() {
            post { goHome() }
        }

        override fun openLayout(layout: SavedLayout) {
            post { this@CarShell.openLayout(layout) }
        }

        override fun settings() {
            post {
                rememberSplit()
                policy.home()
                settingsOpen = true
                layout()
            }
        }

        override fun back() {
            post {
                key(KeyEvent.KEYCODE_BACK, true)
                key(KeyEvent.KEYCODE_BACK, false)
            }
        }

        override fun close(pkg: String) {
            post {
                Recent.remove(context, pkg)
                val slot = policy.running().firstOrNull { it.pkg == pkg }?.slot
                if (slot != null) {
                    AppLog.i(TAG) { "closing $pkg" }
                    ownFullscreen.gone(slot)
                    policy.closed(slot)
                    slots.remove(slot)?.let { s ->
                        runCatching { helper.releaseDisplay(s.displayId) }
                        compositor.releaseSource(slot)
                    }
                    layout()
                }
                publish()
            }
        }

        override fun closeAll() {
            post {
                AppLog.i(TAG) { "closing every app" }
                Recent.clear(context)
                // Releasing a display destroys what runs on it (FLAG_DESTROY_CONTENT_ON_REMOVAL).
                for ((slot, s) in slots.toMap()) {
                    runCatching { helper.releaseDisplay(s.displayId) }
                    compositor.releaseSource(slot)
                }
                slots.clear()
                policy.closeAll()
                lastSplit = null
                layout()
                publish()
            }
        }

        override fun androidAuto() {
            // Android Auto gets back its own view first: once the car shows it, the key no longer
            // passes the launcher's taps to it.
            post {
                endChooser()
                restoreAndroidAutoView { onAndroidAuto() }
            }
        }

        override fun chooseCarDroid() {
            post {
                endChooser()
                openStartLayout()
            }
        }

        override fun toggleSplit() {
            post {
                policy.toggleSplit()
                layout()
            }
        }

        override fun toggleFloat() {
            post {
                policy.toggleFloat()
                layout()
            }
        }

        override fun fullscreenFromSidebar() {
            post {
                val slot = policy.fullscreenCandidate() ?: return@post
                policy.fullscreen(slot, true)
                sidebarFullscreen = policy.area.isFullscreen
                layout()
            }
        }

        override fun androidAutoTap(x: Int, y: Int, toX: Int, toY: Int) {
            post {
                AppLog.i(TAG) { "test touch for Android Auto from ($x, $y) to ($toX, $toY)" }
                fun at(px: Int, py: Int) = listOf(app.cardroid.core.side.Pointer(0, px, py))
                val start = SystemClock.elapsedRealtimeNanos() / 1_000
                toKey(SideMsg.Touch(start, TouchKind.Down, 0, at(x, y)))
                // A drag moves in steps, as a finger does.
                val steps = if (toX == x && toY == y) 0 else 40
                for (i in 1..steps) {
                    Thread.sleep(16)
                    toKey(SideMsg.Touch(start + i * 16_000L, TouchKind.Move, 0, at(x + (toX - x) * i / steps, y + (toY - y) * i / steps)))
                }
                Thread.sleep(48)
                toKey(SideMsg.Touch(start + (steps + 3) * 16_000L, TouchKind.Up, 0, at(toX, toY)))
            }
        }

        override fun androidAutoWidth(right: Int) {
            post {
                // Held until a test width of 0 lets the launcher tell its own part again.
                testWidth = right.takeIf { it > 0 }
                AppLog.i(TAG) { "test width for Android Auto: ${testWidth ?: "the launcher's own"}" }
                viewTold = null
                tellAndroidAutoView()
            }
        }

        override fun reopenInChrome(displayId: Int, url: String) {
            post {
                val slot = slots.entries.firstOrNull { it.value.displayId == displayId } ?: return@post
                AppLog.i(TAG) { "the car browser hands $url to Chrome's engine" }
                openChromeTab(slot.value, url)
            }
        }

        override fun fullscreen(displayId: Int, on: Boolean) {
            post {
                val slot = slots.entries.firstOrNull { it.value.displayId == displayId }?.key ?: return@post
                policy.fullscreen(slot, on)
                layout()
            }
        }
    }

    /**
     * The displays whose surface the helper holds now. Declared before `init`, which lays the
     * screen out (a property declared after it is not set yet while it runs).
     */
    private val attached = mutableSetOf<Int>()

    /**
     * Looks again, while an app off screen plays, whether it still does (else its display rests).
     * Declared before `init` too, for the same reason.
     */
    private val checkPlaying = Runnable { attachVisible() }

    init {
        check(shellDisplay >= 0) { context.getString(R.string.car_error_display_refused) }
        helper.setListener(listener)
        runCatching { helper.showImeOn(shellDisplay) }
        ShellBus.actions = actions
        startShell()
        layout()
        handler.postDelayed(immersiveWatch, IMMERSIVE_EVERY_MS)
    }

    /** The shell's display group, for the power policy. */
    fun displayGroup() = runCatching { helper.displayGroupOf(shellDisplay) }.getOrDefault(0)

    /** Home: the launcher in the app area; the apps keep running. */
    fun goHome() {
        settingsOpen = false
        rememberSplit()
        policy.home()
        layout()
    }

    /** The split screen on show before Home, which the launcher offers to save as a layout. */
    private var lastSplit: SavedLayout? = null

    private fun rememberSplit() {
        val split = policy.area as? Area.Split ?: return
        val running = policy.running()
        val driver = running.firstOrNull { it.slot == split.driver }?.pkg ?: return
        val other = running.firstOrNull { it.slot == split.other }?.pkg ?: return
        lastSplit = SavedLayout(driver, other, split.share)
    }

    /** A layout opening: its apps start one by one (a map may take a few seconds), then it is laid out. */
    private var pendingLayout: SavedLayout? = null
    private var pendingUntilMs = 0L

    /**
     * A saved layout: each of its apps brought in front where it runs, opened where it does not,
     * then the two side by side at the layout's size ([arrangePending], once both are open).
     */
    private fun openLayout(l: SavedLayout) {
        AppLog.i(TAG) { "layout: ${l.driver} beside ${l.other} at ${l.share}" }
        settingsOpen = false
        pendingLayout = l
        pendingUntilMs = SystemClock.uptimeMillis() + LAYOUT_WAIT_MS
        for (name in listOf(l.driver, l.other)) reopen(name)
        arrangePending()
    }

    /** The same app: Android Auto's map of a navigation app counts as that app (opened on the phone when the map is not there). */
    private fun sameApp(a: String, b: String) = a == b || a.removePrefix(CAR_SCREEN) == b.removePrefix(CAR_SCREEN)

    /** An app of a layout, by its shell name: brought back where it runs, else opened as the launcher would. */
    private fun reopen(name: String) {
        val running = policy.running().firstOrNull { it.pkg == name } ?: policy.running().firstOrNull { sameApp(it.pkg, name) }
        if (running != null) {
            if (running.pkg.startsWith(CAR_SCREEN)) showMap(running.pkg.removePrefix(CAR_SCREEN)) { openApp(running.pkg, null) }
            else openApp(running.pkg, null)
            return
        }
        when {
            name == DESKTOP -> openApp(DESKTOP, null)
            name.startsWith("site:") -> shippedSites().firstOrNull { sitePkg(it.name) == name }?.let { showSite(it) }
                ?: AppLog.w(TAG, "$name is no longer offered: the layout opens without it")
            name.startsWith(CAR_SCREEN) -> {
                val pkg = name.removePrefix(CAR_SCREEN)
                val component = launchComponent(pkg)
                if (!insideAndroidAuto && CarScreenSetting.inLauncher(context)) showMap(pkg) { component?.let { openApp(pkg, it) } }
                else if (component != null) openApp(pkg, component)
            }
            else -> launchComponent(name)?.let { openApp(name, it) } ?: AppLog.w(TAG, "$name is not installed: the layout opens without it")
        }
    }

    private fun launchComponent(pkg: String) =
        runCatching { context.packageManager.getLaunchIntentForPackage(pkg)?.component?.flattenToString() }.getOrNull()

    /** The layout opening, laid out once both its apps are open; given up after [LAYOUT_WAIT_MS]. */
    private fun arrangePending() {
        val l = pendingLayout ?: return
        if (SystemClock.uptimeMillis() > pendingUntilMs) {
            AppLog.w(TAG, "layout: ${l.driver} and ${l.other} did not both open")
            pendingLayout = null
            return
        }
        val running = policy.running()
        fun slotOf(name: String) = (running.firstOrNull { it.pkg == name } ?: running.firstOrNull { sameApp(it.pkg, name) })?.slot
        val driver = slotOf(l.driver) ?: return
        val other = slotOf(l.other) ?: return
        pendingLayout = null
        if (policy.arrange(driver, other, l.share)) {
            AppLog.i(TAG) { "layout on show: ${policy.area}" }
            layout()
        }
    }

    /** The layout chosen to open at start, still to open: once, when the car first shows Car Droid. */
    private var startDue = true

    private fun openStartLayout() {
        // The key's choice first: the layout opens if the driver picks Car Droid.
        if (!startDue || chooser || released) return
        startDue = false
        if (policy.running().isNotEmpty()) return
        val l = LayoutsSetting.startLayout(context) ?: return
        AppLog.i(TAG) { "start layout" }
        openLayout(l)
    }

    /** Car Droid's settings page on show in the launcher's place (the rail's gear). */
    private var settingsOpen = false

    /** The choice on the car is showing: Android Auto or Car Droid. */
    private var chooser = false

    /** With no choice made, Android Auto comes back. */
    private val chooserTimeout = Runnable { if (chooser) actions.androidAuto() }

    /**
     * The choice on the car (the key just welcomed the app, full screen starting): two large
     * tiles over the launcher, Android Auto by itself after [CHOOSER_TIMEOUT_MS].
     */
    fun showChooser() {
        post {
            chooser = true
            handler.removeCallbacks(chooserTimeout)
            handler.postDelayed(chooserTimeout, app.cardroid.core.stream.CHOOSER_TIMEOUT_MS)
            // The apps still open step aside for the choice (layers), and come back after it.
            layout()
        }
    }

    private fun endChooser() {
        if (!chooser) return
        chooser = false
        handler.removeCallbacks(chooserTimeout)
        layout()
    }

    /** The picture goes to [surface] ([w]x[h]) from now on, or nowhere (null): the apps stay. */
    fun setOutput(surface: Surface?, w: Int, h: Int) = compositor.setOutput(surface, w, h)

    /**
     * Another area for the same car screen (inside Android Auto, its own split beside the media
     * card, and back): the shell keeps its apps and their displays, resized, so a video plays on.
     * Built anew, it came back on the launcher and its apps' displays went with the old one. A
     * split too narrow for two apps shows the app in front alone until the area widens.
     */
    fun resize(spec: DisplaySpec, output: Surface, outputSize: Pair<Int, Int>, content: Box) {
        AppLog.i(TAG) { "car screen resized to ${spec.width}x${spec.height} at ${spec.densityDpi} dpi" }
        geometry = geometry.copy(width = spec.width, height = spec.height, densityDpi = spec.densityDpi)
        dpi = spec.densityDpi
        policy.resize(geometry)
        compositor.resizeSource(SHELL, spec.width, spec.height)
        runCatching { helper.resizeDisplay(shellDisplay, spec.width, spec.height, spec.densityDpi) }
            .onFailure { AppLog.w(TAG, "the launcher's display kept its size", it) }
        compositor.setOutput(output, outputSize.first, outputSize.second, content)
        layout()
    }

    /** The output surface refused this shell's picture (Compositor.outputRefused). */
    val outputRefused: Boolean get() = compositor.outputRefused

    /**
     * While the car moves without the user's acceptance of passenger use: the apps keep running
     * and their sound plays, but only the shell is drawn, which shows the paused card.
     */
    fun setPaused(on: Boolean) {
        if (paused == on) return
        paused = on
        if (on && splitArrows) showSplitArrows(false)
        compositor.show(draws(current))
        publish()
    }

    /** The car shows the mirror (draw and encode) or not (every display idle). */
    fun encode(on: Boolean) {
        encoding = on
        attachVisible()
        compositor.run(on)
        // Back from Android Auto: a map on show may be one it stopped drawing.
        if (on) handler.postDelayed({ findCarScreens() }, 500)
        // After whatever the caller does next on this thread (the launcher inside Android Auto).
        if (on && startDue) handler.post { openStartLayout() }
    }

    /** A car touch: to the display under its first finger, or a drag of the floating window. */
    fun touch(t: SideMsg.Touch) {
        val routed = router.route(t, touchable(current, paused)) ?: return
        // A touch anywhere else puts the split's arrows away, and goes on as usual.
        if (splitArrows && t.kind == TouchKind.Down && routed.target != Target.Divider && routed.target !is Target.SplitArrow) {
            showSplitArrows(false)
        }
        when (val target = routed.target) {
            Target.Handle -> drag(routed.touch)
            Target.Divider -> dragDivider(routed.touch)
            is Target.SplitArrow -> tapArrow(target.left, routed.touch)
            Target.Shell -> inject(shellDisplay, routed.touch)
            is Target.App -> slots[target.slot]?.let { s ->
                if (routed.touch.kind == TouchKind.Down) touchedSlot = target.slot
                if (s.source >= 0) mapTouch(target, s, routed.touch) else inject(s.displayId, routed.touch)
            }
        }
    }

    /**
     * A touch on Android Auto's map: Android Auto takes touches only from the car, through its own
     * channel, so the key hands it this one as the car's, on the same spot of its picture (Android
     * Auto draws behind the mirror). The map is captured at full speed meanwhile. Without Android
     * Auto's rail to place it, a tap switches the car to Android Auto instead.
     */
    private fun mapTouch(target: Target.App, s: Slot, touch: SideMsg.Touch) {
        // A small map is Android Auto's card, which does not drag: touched, it opens the full map
        // (as in Android Auto), and the touch that asked for it ends there.
        if (touch.kind == TouchKind.Down && smallWindow(policy.area, target.slot)) {
            AppLog.i(TAG) { "the map's card touched: the full map" }
            expanding = true
            policy.expand(target.slot)
            layout()
            return
        }
        if (expanding) {
            if (touch.kind == TouchKind.Up) expanding = false
            return
        }
        val box = current.firstOrNull { it.target == target }?.box ?: return
        val origin = mapOrigin(s)
        if (origin == null) {
            if (touch.kind == TouchKind.Up) onAndroidAuto()
            return
        }
        val place = mapPlace(s, box)
        val fit = place.fit
        // Into the box the map is drawn in; a touch that starts outside it (beside a centred card)
        // is no one's.
        val dx = place.drawBox.left - box.left
        val dy = place.drawBox.top - box.top
        val touch = touch.copy(pointers = touch.pointers.map { it.copy(x = it.x - dx, y = it.y - dy) })
        if (touch.kind == TouchKind.Down) {
            val first = touch.pointers.firstOrNull()
            touchOutside = first == null || first.x !in 0 until place.drawBox.width || first.y !in 0 until place.drawBox.height
        }
        if (touchOutside) {
            if (touch.kind == TouchKind.Up) touchOutside = false
            return
        }
        // A touch that starts on Android Auto's keyboard (drawn over the map's bottom) stays a
        // keyboard touch until it ends: its points go to the same keys of Android Auto's keyboard.
        if (touch.kind == TouchKind.Down) {
            val kb = runCatching { helper.captureKeyboard(s.displayId) }.getOrDefault(IntArray(0))
            val first = touch.pointers.firstOrNull()
            keyboardTouch = if (kb.size >= 2 && first != null) {
                keyboardPlace(kb[0], kb[1], fit.view()).takeIf { it.contains(fit.left + first.x / fit.scale, fit.top + first.y / fit.scale) }
            } else {
                null
            }
        }
        val keys = keyboardTouch
        val moved = if (keys != null) {
            touch.copy(
                pointers = touch.pointers.map { p ->
                    val key = keys.toKeyboard(fit.left + p.x / fit.scale, fit.top + p.y / fit.scale)
                    // Android Auto puts its keyboard on the bottom of the map's card, centred across it.
                    val card = layoutOf(s)?.card ?: Bounds(0, 0, s.srcW, s.srcH)
                    val (x, y) = androidAutoKeyboardSpot(key, origin.first + card.left to origin.second + card.top, card.width, card.height, keys.w, keys.h)
                    p.copy(x = x, y = y)
                },
            )
        } else {
            androidAutoTouch(touch, fit, origin)
        }
        if (touch.kind == TouchKind.Up) keyboardTouch = null
        if (touch.kind == TouchKind.Down) {
            AppLog.i(TAG) { "map touch at ${touch.pointers.map { it.x to it.y }} of ${box.width}x${box.height} → Android Auto ${moved.pointers.map { it.x to it.y }} (map ${s.srcW}x${s.srcH} at $origin)" }
        }
        toKey(moved)
        runCatching { helper.hurryCapture(s.displayId, MAP_HURRY_MS) }
    }

    /** Android Auto's own layout, as last read, when it is about the map of [s]. */
    private fun layoutOf(s: Slot) = androidAutoLayout?.takeIf { it.map.width == s.srcW && it.map.height == s.srcH }

    /** Where the map of a car screen lands in its window: the fit of its picture, the box it is drawn in. */
    private class MapPlace(val fit: Fit, val drawBox: Box)

    /**
     * Android Auto's map in [box]. Alone on Android Auto's screen: all of it, cut on the driver's
     * side, where its turn card is, when it does not fit. In Android Auto's own split: its map
     * card (where the navigation app keeps its controls and takes the touches) whole, at its own
     * shape, centred in a wider window.
     */
    private fun mapPlace(s: Slot, box: Box): MapPlace {
        val card = layoutOf(s)?.card ?: Bounds(0, 0, s.srcW, s.srcH)
        // A window about as big as the whole map shows it all (Android Auto's dashboard drawn over
        // it as on its screen); a narrower one shows the card.
        val whole = fillFit(s.srcW, s.srcH, box.width, box.height)
        if ((card.width >= s.srcW && card.height >= s.srcH) || s.srcW - box.width / whole.scale <= WHOLE_SLACK) {
            return MapPlace(fillFit(s.srcW, s.srcH, box.width, box.height, if (geometry.side == Side.LEFT) 0.0 else 1.0), box)
        }
        val scale = minOf(box.width.toDouble() / card.width, box.height.toDouble() / card.height)
        val w = (card.width * scale).toInt().coerceAtMost(box.width)
        val h = (card.height * scale).toInt().coerceAtMost(box.height)
        val left = box.left + (box.width - w) / 2
        val top = box.top + (box.height - h) / 2
        return MapPlace(Fit(s.srcW, s.srcH, w, h, scale, card.left.toDouble(), card.top.toDouble()), Box(left, top, left + w, top + h))
    }

    /**
     * Where Android Auto's picture has the map of [s]: as Android Auto's own layout says, else
     * from its rail; null without either.
     */
    private fun mapOrigin(s: Slot): Pair<Int, Int>? =
        layoutOf(s)?.map?.let { it.left to it.top }
            ?: s.rail?.let { androidAutoMapOrigin(geometry.width, geometry.height, s.srcW, s.srcH, it, geometry.side) }

    /** The rail in a car screen's description (id, width, height, rail width, rail height). */
    private fun railOf(screen: IntArray) =
        screen.takeIf { it.size >= 5 && it[3] > 0 && it[4] > 0 }?.let { Rail(it[3], it[4]) }

    /** Android Auto's own layout, as last read (null: not read, or no map). */
    private var androidAutoLayout: AndroidAutoLayout? = null

    /** Test rounds: a width of Android Auto's picture held instead of the launcher's own. */
    private var testWidth: Int? = null

    /** The part of Android Auto's picture the launcher shows, as last told to the key. */
    private var viewTold: SideMsg.AndroidAutoView? = null

    /**
     * Tells the key which part of Android Auto's picture the map's window shows (the whole
     * picture when no map is on show), so Android Auto keeps the map's cards and buttons there.
     */
    private fun tellAndroidAutoView() {
        // The window shows the part of the map that fits (the driver's side when Android Auto stays
        // wide), and its capture draws the keyboard into that part.
        for (l in current) {
            val s = (l.target as? Target.App)?.let { slots[it.slot] }?.takeIf { it.source >= 0 } ?: continue
            val place = mapPlace(s, l.box)
            val v = place.fit.view()
            // The whole map on show with Android Auto's dashboard over its side: drawn there too.
            val dash = layoutOf(s)?.dashboardOnMap?.takeIf { place.fit.boxW >= s.srcW - WHOLE_SLACK }
            runCatching { helper.captureDashboard(s.displayId, dash?.left ?: 0, dash?.top ?: 0, dash?.right ?: 0, dash?.bottom ?: 0) }
            // In Android Auto's split its keyboard's keys are laid out for the map's card.
            val keysW = layoutOf(s)?.card?.width?.takeIf { it < s.srcW } ?: 0
            runCatching { helper.captureView(s.displayId, v.left.toInt(), v.top.toInt(), v.right.toInt(), v.bottom.toInt(), keysW) }
        }
        // Android Auto keeps its whole layout for a map in the whole app area (where Maps drags,
        // 1:1 under a rail where Android Auto has its own); a small window gets its card, made to
        // the window's shape (Android Auto narrowed: Maps then shows the card of its own split).
        // Test rounds can narrow it to any width (testWidth).
        // From the layout, not from the capture: while Android Auto makes the map's display anew
        // the slot is briefly gone, and widening Android Auto then would loop.
        val maps = policy.running().filter { it.pkg.startsWith(CAR_SCREEN) }.map { it.slot }.toSet()
        val shown = current.filter { l -> (l.target as? Target.App)?.slot in maps }
        // No map on show: Android Auto's layout behind Car Droid shows nowhere (the key gives it the
        // car's own when the car goes back to it), and each change makes Android Auto draw the map
        // anew, a second or two of a frozen picture. It stays as it is until a map shows again.
        if (shown.isEmpty() && testWidth == null && viewTold != null) return
        val card = shown.firstOrNull { l -> smallWindow(policy.area, (l.target as Target.App).slot) }
        val view = when {
            testWidth != null -> SideMsg.AndroidAutoView(0, 0, testWidth!!, geometry.height)
            card != null -> androidAutoViewFor(
                card.box.width, card.box.height, geometry.width, geometry.height, geometry.side,
                dashboard = androidAutoLayout?.dashboardOnMap != null, railH = androidAutoRailPx,
            )
            else -> SideMsg.AndroidAutoView(0, 0, geometry.width, geometry.height)
        }
        if (view == viewTold) return
        viewTold = view
        AppLog.i(TAG) { "Android Auto's map shows $view" }
        toKey(view)
        // Android Auto answers with a new display for the map: follow it soon, not in five seconds.
        for (ms in longArrayOf(800, 1_600, 3_000)) handler.postDelayed({ findCarScreens() }, ms)
    }

    /** A key just welcomed the app: it hears the map's window again. */
    fun keyWelcomed() {
        viewTold = null
        tellAndroidAutoView()
    }

    /** Where the keyboard was drawn when the touch going on began on it (null: a map touch). */
    private var keyboardTouch: KeyboardPlace? = null

    /** When the navigation key last went to show the map alone. */
    private var aloneAskedAtMs = 0L

    /**
     * Android Auto's own split (its dashboard) off while the launcher shows the map: its rail's map
     * icon, as a driver would tap it. A small window narrows Android Auto instead, which works only
     * without the dashboard. Android Auto gets its own view back when the car goes back to it.
     */
    private fun mapAlone() {
        // Only while the car shows the launcher: the key passes taps to Android Auto only then.
        if (!encoding) return
        val layout = androidAutoLayout ?: return
        val rail = layout.rail ?: return
        var want: String? = null
        for (l in current) {
            val s = (l.target as? Target.App)?.let { slots[it.slot] } ?: continue
            if (s.source < 0) continue
            // The map alone, whatever the window: a small one gets Android Auto narrowed to its
            // shape, which needs Android Auto's own split off (narrowed with it, no gesture worked).
            if (layout.dashboardOnMap != null) want = "alone"
        }
        val now = SystemClock.uptimeMillis()
        if (want == null || now - aloneAskedAtMs < ALONE_EVERY_MS) return
        aloneAskedAtMs = now
        // Android Auto's own view, to give back when the launcher is done with it.
        if (viewBefore == null) viewBefore = layout.dashboardOnMap != null
        watcher.execute {
            val spot = runCatching { if (want == "alone") helper.androidAutoNavIcon() else helper.androidAutoLayoutButton() }
                .getOrDefault(IntArray(0))
            handler.post {
                if (spot.size < 2) {
                    AppLog.i(TAG) { "Android Auto's layout should change ($want), but its rail's button was not found" }
                    return@post
                }
                val at = listOf(app.cardroid.core.side.Pointer(0, rail.left + spot[0], rail.top + spot[1]))
                AppLog.i(TAG) { "Android Auto's layout to suit the window ($want): its rail at $at" }
                val t = SystemClock.elapsedRealtimeNanos() / 1_000
                toKey(SideMsg.Touch(t, TouchKind.Down, 0, at))
                toKey(SideMsg.Touch(t + 60_000, TouchKind.Up, 0, at))
                // Look again soon: the layout changes when Android Auto answers.
                for (ms in longArrayOf(1_000, 2_500)) handler.postDelayed({ findCarScreens() }, ms)
            }
        }
    }

    /** The app last touched: Back goes to it while it is on show. */
    private var touchedSlot: Int? = null
        set(value) {
            field = value
            sceneChanged()
        }

    /**
     * The app keys and drags go to: the one last touched among those on show, as Android's own
     * split screen does; else the one opened last (in a split, not simply the one on the left).
     */
    private fun frontSlot(): Int? {
        val shown = current.mapNotNull { (it.target as? Target.App)?.slot }.toSet()
        return touchedSlot?.takeIf { it in shown } ?: policy.front()
    }

    private fun sceneChanged() {
        dragScene = DragScene(geometry, current, frontSlot())
    }

    /**
     * Where a drag inside Android Auto starts after the last tap at [tap] (null: none yet), off
     * the rail's buttons: see [app.cardroid.core.shell.dragStart]. Called on Android Auto's thread.
     */
    fun dragStart(tap: Pair<Int, Int>?): Pair<Int, Int> =
        dragScene.let { app.cardroid.core.shell.dragStart(it.geometry, it.layers, it.front, tap, ShellBus.launcherDragSpot, ShellBus.railDrag) }

    /**
     * Android Auto's view before the launcher changed it (true: its own split, false: the map
     * alone); null while the launcher has not changed it.
     */
    private var viewBefore: Boolean? = null

    /**
     * Gives Android Auto back its own view (its split or the map alone) if the launcher changed
     * it, then runs [then] (a moment later, once Android Auto has answered).
     */
    private fun restoreAndroidAutoView(then: (() -> Unit)? = null) {
        val split = viewBefore
        viewBefore = null
        if (split == null || !encoding) {
            then?.invoke()
            return
        }
        watcher.execute {
            val layout = runCatching { parseAndroidAutoLayout(helper.androidAutoLayout()) }.getOrNull()
            val rail = layout?.rail
            val spot = when {
                layout == null || rail == null || (layout.dashboardOnMap != null) == split -> IntArray(0)
                split -> runCatching { helper.androidAutoLayoutButton() }.getOrDefault(IntArray(0))
                else -> runCatching { helper.androidAutoNavIcon() }.getOrDefault(IntArray(0))
            }
            handler.post {
                if (spot.size < 2 || rail == null) {
                    then?.invoke()
                    return@post
                }
                val at = listOf(app.cardroid.core.side.Pointer(0, rail.left + spot[0], rail.top + spot[1]))
                AppLog.i(TAG) { "Android Auto gets its own view back (${if (split) "its split" else "the map alone"}): its rail at $at" }
                val t = SystemClock.elapsedRealtimeNanos() / 1_000
                toKey(SideMsg.Touch(t, TouchKind.Down, 0, at))
                toKey(SideMsg.Touch(t + 60_000, TouchKind.Up, 0, at))
                if (then != null) handler.postDelayed({ then() }, RESTORE_SETTLE_MS)
            }
        }
    }

    /** The touch going on began beside the map's card: it reaches nothing. */
    private var touchOutside = false

    /** The touch going on opened the full map from its card: the rest of it reaches nothing. */
    private var expanding = false

    /** A navigation app being brought up in Android Auto, so a second tap waits for it. */
    private var navigationPending: String? = null

    /**
     * A navigation app with Android Auto's map in the launcher: its Android Auto map when it has
     * one. Otherwise Android Auto (drawing behind the mirror) gets the car's navigation key, as
     * from a car's NAV button, and opens its navigation app; its map shows here as soon as it
     * draws. If none comes within [NAVIGATION_WAIT_MS], the phone's own app opens instead.
     */
    private fun openNavigation(pkg: String, component: String) {
        showMap(pkg) {
            AppLog.i(TAG) { "Android Auto did not open $pkg: the phone's own app instead" }
            openApp(pkg, component)
        }
    }

    /** Whether Android Auto draws [pkg]'s map: it switches a map off while another of its apps is in front. */
    private fun mapDrawn(pkg: String) =
        runCatching { helper.carScreenOf(pkg).let { it.size >= 3 && (it.size < 6 || it[5] == 1) } }.getOrDefault(false)

    /**
     * Android Auto's map of [pkg] in the launcher. Android Auto draws a navigation app's map only
     * while that app is its own in front: after Car Droid's icon in Android Auto (Car Droid's card
     * in front there) or another of its apps, the map would show blank. So when it is not drawn,
     * Android Auto's navigation key brings it up first; [orElse] runs when Android Auto does not.
     */
    private fun showMap(pkg: String, orElse: () -> Unit) {
        if (navigationPending == pkg) return
        navigationPending = pkg
        watcher.execute {
            var found = mapDrawn(pkg)
            if (!found) {
                AppLog.i(TAG) { "$pkg's Android Auto map is not drawn: it is brought up" }
                bringUp(pkg)
                val until = SystemClock.uptimeMillis() + NAVIGATION_WAIT_MS
                while (!found && SystemClock.uptimeMillis() < until) {
                    Thread.sleep(300)
                    found = mapDrawn(pkg)
                }
            }
            handler.post {
                navigationPending = null
                if (found) openApp(CAR_SCREEN + pkg, null) else orElse()
            }
        }
    }

    /**
     * [pkg] made Android Auto's navigation app in front, drawing its map. A tap on its own icon
     * on Android Auto's rail, as a driver's (found by its picture); without one, Android Auto's
     * navigation key, as from a car's NAV button, which opens its navigation app of last use (not
     * Maps when that is Car Droid itself). Called on the watcher (it waits). The key passes taps
     * and keys on only while Android Auto draws behind the mirror: that is asked first (the key
     * answers only a change) and given a moment.
     */
    private fun bringUp(pkg: String) {
        navigationKeyAtMs = SystemClock.uptimeMillis()
        val rail = runCatching { androidAutoRailIn(helper.androidAutoLayout()) }.getOrNull()
        val spot = rail?.let { railIconOf(pkg) }
        handler.post { toKey(SideMsg.Control(app.cardroid.core.side.ControlCode.KeepAndroidAuto)) }
        Thread.sleep(KEEP_SETTLE_MS)
        handler.post {
            if (rail != null && spot != null) {
                val at = listOf(app.cardroid.core.side.Pointer(0, rail.left + spot.first, rail.top + spot.second))
                AppLog.i(TAG) { "$pkg's icon on Android Auto's rail tapped at $at" }
                val t = SystemClock.elapsedRealtimeNanos() / 1_000
                toKey(SideMsg.Touch(t, TouchKind.Down, 0, at))
                toKey(SideMsg.Touch(t + 60_000, TouchKind.Up, 0, at))
            } else {
                AppLog.i(TAG) { "$pkg's icon not found on Android Auto's rail: its navigation key" }
                toKey(SideMsg.Key(KEYCODE_NAVIGATION, down = true, longpress = false))
                toKey(SideMsg.Key(KEYCODE_NAVIGATION, down = false, longpress = false))
            }
        }
    }

    /** [pkg]'s own icon as a grid of colours, as the rail's icons are compared (null: no icon). */
    private fun iconGridOf(pkg: String): IntArray? = iconGrids.getOrPut(pkg) {
        runCatching {
            val bitmap = context.packageManager.getApplicationIcon(pkg).toBitmap(ICON_PX, ICON_PX)
            iconGrid({ x, y -> bitmap.getPixel(x, y) }, 0, 0, ICON_PX, RAIL_GRID)
        }.getOrNull() ?: return null
    }

    private val iconGrids = HashMap<String, IntArray>()

    /** Where [pkg]'s icon is on Android Auto's rail, in the rail's pixels (null: not there). Called on the watcher. */
    private fun railIconOf(pkg: String): Pair<Int, Int>? {
        val target = iconGridOf(pkg) ?: return null
        val raw = runCatching { helper.androidAutoRailIcons(RAIL_GRID) }.getOrDefault(IntArray(0))
        val count = raw.firstOrNull() ?: return null
        val cell = 2 + RAIL_GRID * RAIL_GRID
        if (count <= 0 || raw.size < 1 + count * cell) return null
        val spots = (0 until count).map { raw[1 + it * cell] to raw[2 + it * cell] }
        val grids = (0 until count).map { raw.copyOfRange(3 + it * cell, 1 + (it + 1) * cell) }
        val found = closestIcon(grids, target)
        AppLog.i(TAG) { "$pkg's icon on the rail: ${grids.map { "%.0f".format(iconDistance(it, target)) }} at $spots, chosen $found" }
        return found?.let { spots[it] }
    }

    /** When the navigation key last went to Android Auto. */
    @Volatile private var navigationKeyAtMs = 0L

    /**
     * A map on show that Android Auto stopped drawing while the car shows Car Droid (the car came
     * back from Android Auto through Car Droid's icon, or another of its apps went in front): the
     * navigation key brings it back, at most every [REVIVE_EVERY_MS]. [screens] as the helper
     * just read them.
     */
    private fun reviveMaps(screens: Map<String, IntArray>) {
        if (!encoding || navigationPending != null) return
        val off = current.mapNotNull { l -> (l.target as? Target.App)?.let { slots[it.slot] } }
            .filter { it.source >= 0 }
            .map { it.pkg.removePrefix(CAR_SCREEN) }
            .firstOrNull { pkg -> (screens[pkg] ?: IntArray(0)).let { it.size < 3 || (it.size >= 6 && it[5] == 0) } }
            ?: return
        if (SystemClock.uptimeMillis() - navigationKeyAtMs < REVIVE_EVERY_MS) return
        AppLog.i(TAG) { "$off's map on show is not drawn by Android Auto: it is brought back" }
        navigationKeyAtMs = SystemClock.uptimeMillis()
        watcher.execute { bringUp(off) }
    }

    /** A key (Back) for the app in front, or the shell when the launcher shows. */
    fun key(keycode: Int, down: Boolean) {
        if (keycode == KeyEvent.KEYCODE_BACK && policy.area.isFullscreen && sidebarFullscreen) {
            // Back leaves the sidebar's full screen instead of reaching the app.
            if (!down) {
                policy.fullscreenCandidate()?.let {
                    policy.fullscreen(it, false)
                    // An app that hides the bars as well would take the screen back at the next check.
                    ownFullscreen.left(it)
                }
                layout()
            }
            return
        }
        val frontSlot = frontSlot()
        val front = frontSlot?.let { slots[it] }
        // Nothing open (the launcher): Back has nothing to go back from, and would only close the
        // launcher's own screen. From the settings page it goes back to the launcher.
        if (keycode == KeyEvent.KEYCODE_BACK && (front == null || policy.area == Area.Launcher)) {
            if (!down && settingsOpen && policy.area == Area.Launcher) {
                settingsOpen = false
                publish()
            }
            return
        }
        if (front != null && front.source >= 0) {
            // Android Auto's map takes keys only from the car: the key hands it this one as the
            // car's own (Back closes its search, for one).
            toKey(SideMsg.Key(keycode, down, longpress = false))
            return
        }
        if (keycode == KeyEvent.KEYCODE_BACK && front != null) {
            if (down) backHeld = !beforeBack(frontSlot, front)
            if (!backHeld) runCatching { helper.injectKey(front.displayId, keycode, down) }
            if (!down) afterBack(frontSlot, front)
            return
        }
        runCatching { helper.injectKey(front?.displayId ?: shellDisplay, keycode, down) }
    }

    /** The display that last got Back from the car, and when: a Back may close its app. */
    private var backTo = -1
    private var backAtMs = 0L

    /** The Back being pressed only ends full screen: the app does not get it. */
    private var backHeld = false

    /** The shell shows [slot]'s app full screen because the app took the whole screen itself. */
    private fun inOwnFullscreen(slot: Int) = appFullscreen && policy.area.isFullscreen && slot == policy.fullscreenCandidate()

    /**
     * Back is about to go to [s]'s app: false when the app must not get it. One that plays, or that
     * is in its own full screen, is kept from closing on it: closed and opened again, a music app
     * could lose its song and play nothing more.
     */
    private fun beforeBack(slot: Int, s: Slot): Boolean {
        val full = inOwnFullscreen(slot)
        if (!ownFullscreen.backReaches(slot, s.pkg, full)) return false
        if (s.pkg.startsWith("site:") || s.pkg == DESKTOP) return true
        val playing = s.pkg in runCatching { helper.playingPackages().toSet() }.getOrDefault(emptySet())
        val kept = (full || playing) && runCatching { helper.keepOnBack(s.displayId) }.getOrDefault(false)
        AppLog.i(TAG) { "Back for ${s.pkg}: full screen of its own $full, playing $playing, kept from closing $kept" }
        return true
    }

    /**
     * Back was pressed for [s]'s app. Full screen of the app's own (a video, an expanded player)
     * ends at once with it, the rail back without waiting for the next check. A Back that closes
     * an app anyway is seen to: Android before 14 never says its display went empty.
     */
    private fun afterBack(slot: Int, s: Slot) {
        if (inOwnFullscreen(slot)) {
            ownFullscreen.left(slot)
            policy.fullscreen(slot, false)
            layout()
        }
        if (backHeld) {
            AppLog.i(TAG) { "Back ends ${s.pkg}'s full screen only: it closes on Back there" }
            return
        }
        backTo = s.displayId
        backAtMs = SystemClock.uptimeMillis()
        val id = s.displayId
        handler.postDelayed({
            if (released || slots.values.none { it.displayId == id }) return@postDelayed
            watcher.execute {
                val has = runCatching { helper.displayHasTasks(id) }.onFailure { AppLog.w(TAG, "display $id: tasks unknown", it) }.getOrNull()
                if (has == false) {
                    AppLog.i(TAG) { "${s.pkg} closed on Back" }
                    handler.post { displayEmptied(id) }
                }
            }
        }, BACK_CHECK_MS)
    }

    fun release() {
        released = true
        handler.removeCallbacks(immersiveWatch)
        watcher.shutdownNow()
        // The bus and the helper's listener are the process's: another shell may hold them now.
        val owner = ShellBus.actions === actions
        if (owner) {
            ShellBus.actions = null
            runCatching { helper.setListener(null) }
        }
        for (s in slots.values) runCatching { helper.releaseDisplay(s.displayId) }
        slots.clear()
        runCatching { helper.releaseDisplay(shellDisplay) }
        compositor.release()
        if (owner) ShellBus.publish(ShellUi())
    }

    private fun post(block: () -> Unit) {
        handler.post { runCatching(block).onFailure { AppLog.e(TAG, "car shell", it) } }
    }

    private fun startShell() {
        runCatching { helper.startOnDisplay("${context.packageName}/.shell.CarShellActivity", shellDisplay) }
            .onFailure { AppLog.e(TAG, "car shell activity", it) }
    }

    /**
     * A web service's display counts as a large screen, so Chrome asks its site for the desktop
     * version as on any large screen (streaming sites send phones to their apps).
     */
    private fun densityFor(pkg: String, w: Int, h: Int) = if (pkg.startsWith("site:")) largeScreenDpi(w, h, dpi) else dpi

    /** Whether [pkg] fills its place on the car even when it is made for an upright phone only. */
    private fun fills(pkg: String) = fillsItsPlace(FillSetting.on(context), game = isGame(pkg), desktop = pkg == DESKTOP)

    private fun isGame(pkg: String) = runCatching {
        val app = context.packageManager.getApplicationInfo(pkg, 0)
        @Suppress("DEPRECATION")
        app.category == ApplicationInfo.CATEGORY_GAME || app.flags and ApplicationInfo.FLAG_IS_GAME != 0
    }.getOrDefault(false)

    /**
     * [component]'s app in a window, started with [action] on [type] even when it is already open:
     * the dialer goes to its call history wherever it was.
     */
    private fun openTypedApp(component: String, action: String, type: String) {
        val pkg = component.substringBefore('/')
        val slot = policy.open(pkg, isNavigation(pkg))
        layout()
        val display = slots[slot]?.displayId
        AppLog.i(TAG) { "open $pkg for $type: slot $slot, display $display, area ${policy.area}" }
        if (display != null) {
            val started = runCatching { helper.startTypedOnDisplay(component, action, type, display) }.getOrDefault(false)
            if (!started) AppLog.w(TAG, "Android did not start $component for $type")
        }
        Recent.add(context, pkg)
    }

    /** Shows [pkg] (starting [component] on a new display), or the phone's desktop. */
    private fun openApp(pkg: String, component: String?) {
        val known = policy.running().any { it.pkg == pkg }
        val slot = policy.open(pkg, isNavigation(pkg))
        layout()
        val display = slots[slot]?.displayId
        AppLog.i(TAG) { "open $pkg: slot $slot, display $display, ${if (known) "running" else "new"}, area ${policy.area}" }
        if (!known && component != null && display != null) {
            val started = runCatching { helper.startOnDisplay(component, display) }.getOrDefault(false)
            if (!started) AppLog.w(TAG, "Android did not start $component")
        }
        Recent.add(context, pkg)
        arrangePending()
    }

    /**
     * A streaming tile: the service as an app of its own in the shell (its own place, its icon
     * in the sidebar), running in the app's car browser; logins are shared by every service.
     */
    private fun showSite(site: StreamingSite) {
        val pkg = sitePkg(site.name)
        val known = policy.running().any { it.pkg == pkg }
        val slot = policy.open(pkg, false)
        layout()
        Recent.add(context, pkg)
        arrangePending()
        val display = slots[slot]?.displayId
        AppLog.i(TAG) { "open ${site.name}: slot $slot, display $display, ${if (known) "running" else "new"}" }
        if (known || display == null) return
        val host = android.net.Uri.parse(site.url).host ?: ""
        if (site.engine == Engine.CHROME_TAB || SiteEngine.needsChrome(context, host)) {
            slots[slot]?.let { openChromeTab(it, site.url) }
            return
        }
        val browser = "${context.packageName}/.browser.CarBrowserActivity"
        val started = runCatching { helper.startViewOnDisplay(browser, site.url, display) }.getOrDefault(false)
        if (!started) AppLog.w(TAG, "Android did not open ${site.name}")
    }

    /**
     * [url] in Chrome's engine, as a custom tab on [slot]'s display: Chrome's protected video
     * and the user's Chrome logins, with only a slim title bar.
     */
    private fun openChromeTab(slot: Slot, url: String) {
        val chrome = CustomTabsClient.getPackageName(context, null) ?: run {
            AppLog.w(TAG, "no browser with custom tabs")
            return
        }
        val tab = CustomTabsIntent.Builder()
            .setShowTitle(true)
            .setUrlBarHidingEnabled(true)
            .setColorScheme(CustomTabsIntent.COLOR_SCHEME_DARK)
            .build()
        tab.intent.setPackage(chrome).setData(android.net.Uri.parse(url))
            .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK or android.content.Intent.FLAG_ACTIVITY_MULTIPLE_TASK)
        slot.drawnBy = chrome
        val options = android.app.ActivityOptions.makeBasic().setLaunchDisplayId(slot.displayId)
        runCatching { context.startActivity(tab.intent, options.toBundle()) }.onFailure { AppLog.e(TAG, "chrome tab", it) }
    }

    /**
     * Navigation apps, recognised by what they do rather than by name: they open map locations
     * (`geo:` links), or declare Android's maps category. Google Maps, Waze, HERE alike.
     */
    private val navigationApps: Set<String> by lazy {
        val pm = context.packageManager
        val geo = android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("geo:0,0?q=0,0"))
        pm.queryIntentActivities(geo, 0).map { it.activityInfo.packageName }.toSet()
    }

    private fun isNavigation(pkg: String) = pkg.startsWith(CAR_SCREEN) || pkg in navigationApps || runCatching {
        context.packageManager.getApplicationInfo(pkg, 0).category == ApplicationInfo.CATEGORY_MAPS
    }.getOrDefault(false)

    private fun displayEmptied(displayId: Int) {
        if (displayId == shellDisplay) {
            // The shell itself never leaves the car.
            startShell()
            return
        }
        val slot = slots.entries.firstOrNull { it.value.displayId == displayId }?.key ?: return
        // The phone's desktop is never empty of its own will: it stays until Home.
        if (slots[slot]?.pkg == DESKTOP) return
        if (keepAfterBack(slot, displayId)) return
        ownFullscreen.gone(slot)
        policy.closed(slot)
        slots.remove(slot)?.let {
            runCatching { helper.releaseDisplay(it.displayId) }
            compositor.releaseSource(slot)
        }
        layout()
    }

    /**
     * An app that closed itself on the car's Back while it plays (music at its first screen, which
     * a phone's Back leaves): it opens again on its display, playing on, rather than leave the car,
     * as Android Auto's own media apps stay. True when it does.
     */
    private fun keepAfterBack(slot: Int, displayId: Int): Boolean {
        if (displayId != backTo || SystemClock.uptimeMillis() - backAtMs > BACK_CLOSE_MS) return false
        val s = slots[slot] ?: return false
        if (s.source >= 0 || s.pkg.startsWith("site:") || s.pkg == DESKTOP) return false
        val playing = runCatching { helper.playingPackages().toSet() }.getOrDefault(emptySet())
        if (s.pkg !in playing) return false
        if (ownFullscreen.closedOnBack(slot, s.pkg)) {
            AppLog.i(TAG) { "${s.pkg} closes on Back in its full screen: from now on Back only ends the full screen" }
            prefs.edit { putStringSet(BACK_CLOSERS, ownFullscreen.closers) }
        }
        ownFullscreen.gone(slot)
        val component = launchComponent(s.pkg) ?: return false
        backTo = -1
        val started = runCatching { helper.startOnDisplay(component, displayId) }.getOrDefault(false)
        AppLog.i(TAG) { "${s.pkg} closed on Back while playing: ${if (started) "opened again on the car" else "could not open again"}" }
        return started
    }

    /** Sizes the displays for the policy's area, tells the compositor and the sidebar. */
    private fun layout() {
        // An app on show leaves the settings page: Home comes back to the launcher.
        if (policy.area != Area.Launcher) settingsOpen = false
        if (!policy.area.isFullscreen) {
            sidebarFullscreen = false
            appFullscreen = false
        }
        if (policy.area !is Area.Split) {
            splitArrows = false
            handler.removeCallbacks(hideSplitArrows)
        }
        val ls = layersNow()
        for (l in ls) {
            val target = l.target as? Target.App ?: continue
            val pkg = policy.running().first { it.slot == target.slot }.pkg
            val w = l.box.width
            val h = l.box.height
            val s = slots[target.slot]
            if (s == null && pkg.startsWith(CAR_SCREEN)) {
                // Pictures of the navigation app's own Android Auto display, captured by the helper;
                // the compositor shows them at full size, cut on the side away from the driver (fillFit).
                val screen = runCatching { helper.carScreenOf(pkg.removePrefix(CAR_SCREEN)) }.getOrDefault(IntArray(0))
                if (screen.size < 3) continue
                val surface = compositor.newSource(target.slot, screen[1], screen[2])
                val id = helper.captureInto(screen[0], surface, screen[1], screen[2], if (performance) 0 else MAP_CAPTURE_MS)
                slots[target.slot] = Slot(
                    pkg, id, surface, screen[1], screen[2], source = screen[0], srcW = screen[1], srcH = screen[2],
                    rail = railOf(screen),
                )
            } else if (s == null) {
                val surface = compositor.newSource(target.slot, w, h)
                val density = densityFor(pkg, w, h)
                val id = helper.createDisplay(surface, w, h, density, pkg == DESKTOP, fills(pkg))
                if (id < 0) {
                    compositor.releaseSource(target.slot)
                    continue
                }
                runCatching { helper.showImeOn(id) }
                slots[target.slot] = Slot(pkg, id, surface, w, h, density = density)
            } else if (s.source < 0 && (s.width != w || s.height != h)) {
                compositor.resizeSource(target.slot, w, h)
                helper.resizeDisplay(s.displayId, w, h, s.density)
                s.width = w
                s.height = h
            }
        }
        current = ls
        tellAndroidAutoView()
        if (viewBefore != null && ls.none { l -> (l.target as? Target.App)?.let { slots[it.slot] }?.source?.let { it >= 0 } == true }) {
            restoreAndroidAutoView()
        }
        attachVisible()
        compositor.show(draws(ls))
        publish()
    }

    /**
     * Displays on screen draw while the car shows the mirror; the others rest, except an app that
     * plays (a video, music, a podcast): a display without a surface switches off, Android stops
     * its app, and a player pauses, as it would on leaving the app on a phone. So a video beside
     * the map keeps its sound when the map takes the screen. Once it stops playing, it rests too.
     */
    private fun attachVisible() {
        handler.removeCallbacks(checkPlaying)
        val shown = current.mapNotNull { (it.target as? Target.App)?.slot }.toSet()
        runCatching { if (encoding) helper.attachSurface(shellDisplay, shellSurface) else helper.detachSurface(shellDisplay) }
        // Off screen and drawn by an app (not a capture of Android Auto's): kept on while it plays.
        val hidden = slots.filter { (slot, s) -> slot !in shown && s.source < 0 }.values
        val playing = if (encoding && hidden.isNotEmpty()) runCatching { helper.playingPackages().toSet() }.getOrDefault(emptySet()) else emptySet()
        val playingHidden = hidden.filter { it.pkg in playing || it.drawnBy in playing }.map { it.displayId }
        // Only on a change: each attach hands the helper a new copy of the surface, and swapping
        // copies under a running capture left it unable to draw (a frozen map after rail taps).
        val want = if (encoding) (slots.filterKeys { it in shown }.values.map { it.displayId } + playingHidden).toSet() else emptySet()
        for ((_, s) in slots) runCatching {
            val on = s.displayId in want
            if (on && s.displayId !in attached) helper.attachSurface(s.displayId, s.surface)
            if (!on && s.displayId in attached) helper.detachSurface(s.displayId)
        }
        attached.clear()
        attached.addAll(want)
        if (playingHidden.isNotEmpty()) {
            AppLog.i(TAG) { "displays $playingHidden stay on off screen: their apps play" }
            handler.postDelayed(checkPlaying, PLAYING_CHECK_MS)
        } else if (encoding && hidden.isNotEmpty()) {
            AppLog.i(TAG) { "displays ${hidden.map { it.displayId }} rest off screen: nothing plays (${playing.ifEmpty { "no app" }})" }
        }
    }



    /**
     * The layers as drawings; a floating window gets a shadow and its handle under it, a split
     * its grip between the two apps.
     */
    private fun draws(ls: List<Layer>): List<Draw> {
        if (paused) return listOfNotNull(ls.firstOrNull { it.target == Target.Shell }?.let { Draw.Picture(SHELL, it.box, 0f) })
        // As in Android Auto, an app alone fills its place square; the two of a split are cards
        // with rounded corners, as Android Auto's own split shows its panels, and the floating
        // window, over another app, keeps its rounded corners.
        val floatingRadius = geometry.dp(RADIUS_DP).toFloat()
        val split = policy.area as? Area.Split
        val splitRadius = geometry.dp(SPLIT_RADIUS_DP).toFloat()
        val handle = ls.firstOrNull { it.target == Target.Handle }?.box
        val out = mutableListOf<Draw>()
        val arrows = mutableListOf<Draw>()
        for (l in ls) when (val t = l.target) {
            Target.Shell -> out += Draw.Picture(SHELL, l.box, 0f)
            is Target.App -> {
                val floats = handle != null && policy.area.floatingSlot == t.slot
                val radius = when {
                    floats -> floatingRadius
                    split != null -> splitRadius
                    else -> 0f
                }
                if (handle != null && floats) {
                    val s = geometry.dp(6)
                    out += Draw.Shape(SHADOW, Box(l.box.left - s, handle.top - s, l.box.right + s, l.box.bottom + s), radius + s)
                    // The handle reaches under the window's top corners, which the picture covers.
                    out += Draw.Shape(HANDLE, Box(handle.left, handle.top, handle.right, handle.bottom + radius.toInt()), radius)
                    val grip = geometry.dp(40) / 2
                    val cx = (handle.left + handle.right) / 2
                    val cy = (handle.top + handle.bottom) / 2
                    out += Draw.Shape(GRIP, Box(cx - grip, cy - geometry.dp(2), cx + grip, cy + geometry.dp(2)), geometry.dp(2).toFloat())
                }
                val s = slots[t.slot]
                val place = if (s != null && s.source >= 0) mapPlace(s, l.box) else null
                out += Draw.Picture(t.slot, place?.drawBox ?: l.box, radius, place?.fit?.crop()?.toList())
            }
            Target.Handle, Target.Divider -> Unit
            is Target.SplitArrow -> {
                val r = l.box.width / 2f
                val s = geometry.dp(4)
                arrows += Draw.Shape(SHADOW, Box(l.box.left - s, l.box.top - s, l.box.right + s, l.box.bottom + s), r + s)
                arrows += Draw.Picture(ARROWS, l.box, r, if (t.left) listOf(0f, 0f, 0.5f, 1f) else listOf(0.5f, 0f, 1f, 1f))
            }
        }
        if (split != null) out += splitGrip(ls)
        return out + arrows
    }

    /**
     * A rounded grip in the middle of the gap between a split's two apps, on a dark halo so it
     * reads over a bright app as something to touch (a tap shows its arrows).
     */
    private fun splitGrip(ls: List<Layer>): List<Draw> {
        val apps = ls.filter { it.target is Target.App }.map { it.box }.sortedBy { it.left }
        if (apps.size != 2) return emptyList()
        val (left, right) = apps
        val cx = (left.right + right.left) / 2
        val cy = (left.top + left.bottom) / 2
        val half = geometry.dp(SPLIT_GRIP_DP) / 2
        val w = geometry.dp(3)
        val halo = geometry.dp(4)
        return listOf(
            Draw.Shape(SHADOW, Box(cx - w - halo, cy - half - halo, cx + w + halo, cy + half + halo), (w + halo).toFloat()),
            Draw.Shape(GRIP, Box(cx - w, cy - half, cx + w, cy + half), w.toFloat()),
        )
    }

    private fun publish() {
        val area = policy.area
        val running = policy.running()
        val nav = running.any { it.navigation }
        ShellBus.publish(
            ShellUi(
                launcher = area == Area.Launcher,
                apps = running.map { RailApp(it.slot, it.pkg, it.visible) },
                canSplit = policy.splitFits() && (area is Area.Split || (area is Area.Single && running.size > 1) || area is Area.Floating),
                split = area is Area.Split,
                canFloat = area is Area.Floating || (nav && (area is Area.Split || area is Area.Single) && running.any { !it.navigation && it.visible }),
                floating = area is Area.Floating,
                canFullscreen = policy.fullscreenCandidate() != null,
                carScreens = if (insideAndroidAuto) emptyList() else carScreens,
                driverLeft = geometry.side == Side.LEFT,
                railBottomPx = geometry.bottomRailPx,
                paused = paused,
                insideAndroidAuto = insideAndroidAuto,
                chooser = chooser,
                settings = settingsOpen && area == Area.Launcher,
                layoutOffer = lastSplit,
            ),
        )
    }

    private fun inject(displayId: Int, t: SideMsg.Touch) {
        val m = toMotion(t)
        if (m.action == 0) downTimeMs = SystemClock.uptimeMillis()
        runCatching { helper.injectMotion(displayId, m.action, m.pointerIds, m.xs, m.ys, downTimeMs) }
    }

    /**
     * The split's divider dragged: the two apps share the width as the finger says, drawn at their
     * new sizes as it moves (their pictures stretched meanwhile) and laid out for good when it lifts,
     * so the apps resize once rather than at every step. Tapped, it shows its arrows (or puts them
     * away): inside Android Auto a drag comes without its starting point, so there the arrows move it.
     */
    private fun dragDivider(t: SideMsg.Touch) {
        val p = t.pointers.firstOrNull() ?: return
        when (t.kind) {
            TouchKind.Down -> {
                dividerFrom = p.x
                dividerDragged = false
            }
            TouchKind.Move -> {
                if (!dividerDragged && abs(p.x - (dividerFrom ?: p.x)) < geometry.dp(DIVIDER_SLOP_DP)) return
                dividerDragged = true
                splitArrows = false
                handler.removeCallbacks(hideSplitArrows)
                policy.resizeSplit(splitShareAt(geometry.forArea(policy.area), p.x))
                current = layersNow()
                compositor.show(draws(current))
            }
            TouchKind.Up -> {
                if (policy.area !is Area.Split) return
                dividerFrom = null
                if (!dividerDragged) {
                    showSplitArrows(!splitArrows)
                    return
                }
                policy.resizeSplit(splitShareAt(geometry.forArea(policy.area), p.x))
                SplitSetting.save(context, policy.savedShare)
                AppLog.i(TAG) { "split dragged to ${(policy.area as? Area.Split)?.share}" }
                layout()
            }
            else -> Unit
        }
    }

    /** The layers on show: the split's arrows among them while they are out. */
    private fun layersNow(): List<Layer> = layers(geometry, policy.area, splitArrows && policy.area is Area.Split && !paused, chooser)

    /** Shows the split's arrows beside its grip, for [SPLIT_ARROWS_MS] after the last tap on one, or puts them away. */
    private fun showSplitArrows(on: Boolean) {
        handler.removeCallbacks(hideSplitArrows)
        splitArrows = on && policy.area is Area.Split && !paused
        if (splitArrows) {
            drawSplitArrows()
            handler.postDelayed(hideSplitArrows, SPLIT_ARROWS_MS)
        }
        current = layersNow()
        compositor.show(draws(current))
    }

    /**
     * A touch on a split's arrow: a tap moves the divider ([moveSplit]); a finger that moved is a
     * scroll, which inside Android Auto starts where the last tap was (on the arrow), not a tap.
     */
    private fun tapArrow(left: Boolean, t: SideMsg.Touch) {
        val p = t.pointers.firstOrNull() ?: return
        when (t.kind) {
            TouchKind.Down -> arrowFrom = p.x to p.y
            TouchKind.Up -> {
                val (x, y) = arrowFrom ?: return
                arrowFrom = null
                if (abs(p.x - x) + abs(p.y - y) < geometry.dp(DIVIDER_SLOP_DP)) moveSplit(left)
            }
            else -> Unit
        }
    }

    /** Where a press on a split's arrow began. */
    private var arrowFrom: Pair<Int, Int>? = null

    /** A tap on a split's arrow: the divider a step that way, remembered for the next splits. */
    private fun moveSplit(left: Boolean) {
        if (policy.area !is Area.Split) return
        policy.moveSplit(left)
        SplitSetting.save(context, policy.savedShare)
        AppLog.i(TAG) { "split moved ${if (left) "left" else "right"} to ${(policy.area as? Area.Split)?.share}" }
        handler.removeCallbacks(hideSplitArrows)
        handler.postDelayed(hideSplitArrows, SPLIT_ARROWS_MS)
        layout()
    }

    /**
     * The arrows' picture, a left and a right chevron on the button's colour, at the size the car
     * shows them (the compositor rounds each into a circle); drawn again only when that size changes.
     */
    private fun drawSplitArrows() {
        val size = geometry.dp(SPLIT_ARROW_DP)
        if (size == arrowPx || size <= 0) return
        compositor.resizeSource(ARROWS, size * 2, size)
        val canvas = runCatching { arrowSurface.lockCanvas(null) }.getOrNull() ?: return
        try {
            canvas.drawColor(BrandTokens.Dark.surfaceContainerHigh.toInt())
            val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                color = BrandTokens.Dark.onSurface.toInt()
                style = Paint.Style.STROKE
                strokeWidth = size * 0.08f
                strokeCap = Paint.Cap.ROUND
                strokeJoin = Paint.Join.ROUND
            }
            for (i in 0..1) {
                // Left (i 0) points left, right (i 1) points right.
                val way = if (i == 0) -1 else 1
                val cx = size * i + size / 2f
                val cy = size / 2f
                val arm = size * 0.1f
                canvas.drawPath(
                    Path().apply {
                        moveTo(cx - way * arm, cy - 2 * arm)
                        lineTo(cx + way * arm, cy)
                        lineTo(cx - way * arm, cy + 2 * arm)
                    },
                    paint,
                )
            }
        } finally {
            arrowSurface.unlockCanvasAndPost(canvas)
        }
        arrowPx = size
    }

    /** Where a press on the divider began, and whether it has moved enough to be a drag. */
    private var dividerFrom: Int? = null
    private var dividerDragged = false

    /** The floating window's handle: drag it, or tap it to send the window to its next corner. */
    private fun drag(t: SideMsg.Touch) {
        val p = t.pointers.firstOrNull() ?: return
        when (t.kind) {
            TouchKind.Down -> {
                dragFrom = p.x to p.y
                dragMoved = 0
            }
            TouchKind.Move -> {
                val (x, y) = dragFrom ?: return
                dragMoved += abs(p.x - x) + abs(p.y - y)
                policy.moveFloating(p.x - x, p.y - y)
                dragFrom = p.x to p.y
                current = layersNow()
                compositor.show(draws(current))
            }
            TouchKind.Up -> {
                dragFrom = null
                // Tapped: to its next corner. Inside Android Auto a drag starts at the last tap, not
                // on the handle, so the window moves by taps there; the rail's button docks it.
                if (dragMoved < geometry.dp(8)) {
                    policy.nextFloatingCorner()
                    AppLog.i(TAG) { "the floating window to its next corner: ${policy.area}" }
                    layout()
                }
            }
            else -> Unit
        }
    }

    companion object {
        private const val TAG = "cardroid-car-shell"
        private const val SHELL = 0
        /** The split's arrows' picture (apps' displays count from 1). */
        private const val ARROWS = -1
        /** How long the split's arrows stay out after the last tap on one. */
        private const val SPLIT_ARROWS_MS = 8_000L
        private const val RADIUS_DP = 16
        /** How often an app kept on off screen is asked whether it still plays. */
        private const val PLAYING_CHECK_MS = 5_000L
        private const val SPLIT_RADIUS_DP = 12
        private const val SPLIT_GRIP_DP = 64

        /** How far a press on the divider moves before it drags rather than taps (a tap on the move shakes). */
        private const val DIVIDER_SLOP_DP = 12
        private const val IMMERSIVE_EVERY_MS = 1_000L

        private const val PREFS = "car-shell"

        /** The apps seen closing on Back in their own full screen ([OwnFullscreen.closers]). */
        private const val BACK_CLOSERS = "back-closers"

        /** When the shell looks whether a Back closed its app (Android before 14 does not say). */
        private const val BACK_CHECK_MS = 900L

        /** A display emptied this soon after a Back to it: that Back closed its app. */
        private const val BACK_CLOSE_MS = 3_000L
        private const val CAR_SCREEN_EVERY = 5
        /** About six pictures a second of Android Auto's map: a map, not a film. */
        private const val MAP_CAPTURE_MS = 160

        /** Android Auto's navigation key (`KEYCODE_NAVIGATION`), a car's NAV button. */
        private const val KEYCODE_NAVIGATION = 65538

        /** How long Android Auto gets to take its focus back before the navigation key. */
        private const val KEEP_SETTLE_MS = 800L

        /** The grid an icon is compared in (cells across), and the size an app's icon is drawn at for it. */
        private const val RAIL_GRID = 12
        private const val ICON_PX = 96

        /** How often a map on show that Android Auto stopped drawing gets the navigation key. */
        private const val REVIVE_EVERY_MS = 6_000L

        /** How long Android Auto gets to open its navigation app before the phone's own opens. */
        private const val NAVIGATION_WAIT_MS = 5_000L

        /** How long Android Auto gets to take its own view back before the car goes to it. */
        private const val RESTORE_SETTLE_MS = 900L

        /** How often the navigation key may go to show the map alone. */
        private const val ALONE_EVERY_MS = 6_000L

        /** Columns of Android Auto's map a window may cut and still count as showing all of it. */
        private const val WHOLE_SLACK = 16

        /** After a touch on Android Auto's map, how long it is captured at full speed. */
        private const val MAP_HURRY_MS = 3_000

        /** A navigation app's Android Auto car screen as an app of the shell. */
        const val CAR_SCREEN = "carscreen:"
        /** The phone's own desktop (its second-screen home) as an app of the shell. */
        const val DESKTOP = "desktop"

        /** How long a layout waits for both its apps to open (Android Auto's map can take seconds). */
        private const val LAYOUT_WAIT_MS = 20_000L
        /** A streaming service as an app of the shell (the car browser on its site). */
        fun sitePkg(name: String) = "site:$name"
        private const val SHADOW = 0x66000000L
        private const val HANDLE = 0xFF282A2CL
        private const val GRIP = 0xFF8E918FL
    }
}
