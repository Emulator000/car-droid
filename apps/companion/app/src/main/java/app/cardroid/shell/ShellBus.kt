// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** An app on the car, as the sidebar shows it. */
data class RailApp(val slot: Int, val pkg: String, val visible: Boolean)

/** What the car shell's own screen (sidebar and launcher) shows. */
data class ShellUi(
    val launcher: Boolean = true,
    val apps: List<RailApp> = emptyList(),
    val canSplit: Boolean = false,
    val split: Boolean = false,
    val canFloat: Boolean = false,
    val floating: Boolean = false,
    val canFullscreen: Boolean = false,
    /** Navigation apps whose Android Auto car screen can be shown in the shell right now. */
    val carScreens: List<String> = emptyList(),
    val driverLeft: Boolean = true,
    /** The rail lies at the bottom, this many pixels high (where Android Auto keeps its own); 0: on the side. */
    val railBottomPx: Int = 0,
    /** The car moves and passenger use is not accepted: the launcher shows the paused card. */
    val paused: Boolean = false,
    /** Car Droid inside Android Auto: no Android Auto button, no Android Auto map. */
    val insideAndroidAuto: Boolean = false,
    /** The choice when the key welcomed the app: Android Auto or Car Droid, two large tiles. */
    val chooser: Boolean = false,
    /** Car Droid's own settings in the launcher's place (the rail's gear). */
    val settings: Boolean = false,
    /** The split screen on show before Home, for the launcher to offer saving (unless saved already). */
    val layoutOffer: app.cardroid.core.shell.SavedLayout? = null,
)

/** What the shell's screen asks of the car shell. */
interface ShellActions {
    fun open(pkg: String, activity: String)

    /** [component] (package/class) in a window, started with [action] on [type]: the dialer's call history. */
    fun openTyped(component: String, action: String, type: String) = Unit
    fun openSite(site: app.cardroid.core.sites.StreamingSite)

    /** A navigation app's Android Auto car screen as a window of the shell. */
    fun openCarScreen(pkg: String)
    fun desktop()
    fun bringBack(slot: Int)
    fun home()

    /** Car Droid's settings page in the launcher's place; Home or Back leaves it. */
    fun settings() = Unit

    /** A saved layout: its two apps, opened where they are not yet, side by side at its size. */
    fun openLayout(layout: app.cardroid.core.shell.SavedLayout) = Unit
    fun back()
    fun androidAuto()

    /** The choice's Car Droid tile: the launcher stays. */
    fun chooseCarDroid() = Unit
    fun toggleSplit()
    fun toggleFloat()

    /** The sidebar's full-screen button: the app in front takes the whole car screen (Back leaves). */
    fun fullscreenFromSidebar()

    /** The car browser on [displayId] cannot play [url]'s protected video: Chrome's engine takes over there. */
    /** Test rounds: a tap for Android Auto drawing behind the mirror, at ([x], [y]) of its picture. */
    fun androidAutoTap(x: Int, y: Int, toX: Int = x, toY: Int = y) = Unit

    /** Closes [pkg] on the car (if it runs there) and takes it out of Continue. */
    fun close(pkg: String) = Unit

    /** Closes every app on the car and empties Continue. */
    fun closeAll() = Unit

    /** Test rounds: the uncovered part of Android Auto's picture, from its left edge to [right]. */
    fun androidAutoWidth(right: Int) = Unit

    fun reopenInChrome(displayId: Int, url: String)

    /** The app on [displayId] shows a full-screen video (true) or left it (false). */
    fun fullscreen(displayId: Int, on: Boolean)
}

/** Between the car display service (which runs the shell) and the shell's activity, in one process. */
object ShellBus {
    private val state = MutableStateFlow(ShellUi())
    val ui: StateFlow<ShellUi> = state.asStateFlow()

    @Volatile var actions: ShellActions? = null

    /**
     * Where a drag inside Android Auto goes on the launcher when it has no place of its own (no
     * tap before it, or one on the rail): the middle of the launcher's apps, in the car screen's
     * pixels, as the launcher last laid them out. Side by side they are one half of it.
     */
    @Volatile var launcherDragSpot: Pair<Int, Int>? = null

    /**
     * The rail's arrow tapped last, while no other tap on the rail came after it: a drag inside
     * Android Auto then scrolls the rail (see [app.cardroid.core.shell.dragStart]).
     */
    @Volatile var railDrag: app.cardroid.core.shell.RailDrag? = null

    fun publish(ui: ShellUi) {
        state.value = ui
    }
}
