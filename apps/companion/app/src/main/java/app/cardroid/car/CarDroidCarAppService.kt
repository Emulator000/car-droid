// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.car

import app.cardroid.debug.AppLog
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.graphics.Rect
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import androidx.car.app.AppManager
import androidx.car.app.CarAppService
import androidx.car.app.CarContext
import androidx.car.app.Screen
import androidx.car.app.Session
import androidx.car.app.SurfaceCallback
import androidx.car.app.SurfaceContainer
import androidx.car.app.hardware.CarHardwareManager
import androidx.car.app.hardware.common.CarValue
import androidx.car.app.hardware.common.OnCarDataAvailableListener
import androidx.car.app.hardware.info.Speed
import androidx.car.app.model.Action
import androidx.car.app.model.ActionStrip
import androidx.car.app.model.CarIcon
import androidx.car.app.model.MessageTemplate
import androidx.car.app.model.Template
import androidx.car.app.navigation.model.NavigationTemplate
import androidx.car.app.validation.HostValidator
import androidx.core.graphics.drawable.IconCompat
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import app.cardroid.R
import app.cardroid.core.auto.AutoScreenState
import app.cardroid.core.auto.AutoSurface
import app.cardroid.core.auto.DrivingWatch
import app.cardroid.core.auto.KeyPresence
import app.cardroid.core.auto.KeyWatch
import app.cardroid.core.auto.SurfaceGestures
import app.cardroid.core.auto.SurfaceStep
import app.cardroid.core.auto.autoScreenState
import app.cardroid.core.auto.contentOf
import app.cardroid.core.auto.displayOf
import app.cardroid.core.auto.picturePaused
import app.cardroid.core.auto.stepFor
import app.cardroid.core.shell.Bounds
import app.cardroid.core.shell.Box
import app.cardroid.core.side.SideMsg
import app.cardroid.helper.Helper
import app.cardroid.shell.CarShell
import app.cardroid.stream.CarDisplayService
import app.cardroid.stream.CarStatusBoard
import app.cardroid.stream.InsideAndroidAutoSetting
import app.cardroid.stream.PassengerSetting

/**
 * Car Droid inside Android Auto, for keys that are not flashed: a navigation app whose map
 * surface holds the car shell. Android Auto encodes it like any map; its gestures become
 * touches; the picture pauses while the car moves unless the user accepted passenger use.
 */
class CarDroidCarAppService : CarAppService() {
    override fun createHostValidator(): HostValidator =
        if (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0) {
            HostValidator.ALLOW_ALL_HOSTS_VALIDATOR
        } else {
            HostValidator.Builder(applicationContext).addAllowedHosts(androidx.car.app.R.array.hosts_allowlist_sample).build()
        }

    override fun onCreateSession(): Session = object : Session() {
        private var screen: AutoShellScreen? = null

        override fun onCreateScreen(intent: Intent): Screen = AutoShellScreen(carContext).also {
            screen = it
            it.opened(intent)
        }

        override fun onNewIntent(intent: Intent) {
            screen?.opened(intent)
        }
    }
}

private class AutoShellScreen(car: CarContext) : Screen(car), SurfaceCallback, DefaultLifecycleObserver {
    /** Everything the car shell does runs here, as on the key path's service thread. */
    private val thread = HandlerThread("cardroid-auto-shell").apply { start() }
    private val shellHandler = Handler(thread.looper)
    private val main = Handler(car.mainLooper)

    // Set on the shell's thread, read on the main one (where drags start).
    @Volatile private var shell: CarShell? = null
    private var surface: AutoSurface? = null
    private var output: android.view.Surface? = null

    /** The app closes for a new surface from Android Auto (healSurface). */
    private var healing = false

    /** Android Auto's stable area, kept also when it comes before the surface. */
    private var stable: Bounds? = null
    private var surfaceAtMs = 0L

    /**
     * What the shell was last asked to be built for and drawn into, on the main thread (the shell
     * itself comes later on its own thread): without it the 50 ms ticker asking again would queue
     * a new shell every tick.
     */
    private var placedSurface: AutoSurface? = null
    private var placedOutput: android.view.Surface? = null
    private var gestures: SurfaceGestures? = null
    private val driving = DrivingWatch()
    private val keys = KeyWatch()
    private var state = AutoScreenState.Waiting

    /**
     * When the user opened Car Droid from Android Auto's launcher (not Android Auto by itself);
     * a tap counts once, and only for [TAP_MS] (the key may take that long to settle).
     */
    private var tappedAtMs: Long? = null
    private var speedListener: OnCarDataAvailableListener<Speed>? = null

    private val helperListener: (app.cardroid.ICarDisplay?) -> Unit = { h ->
        main.post {
            // The key service starts with the helper: give its link the time to come.
            if (h != null) keys.begin(now())
            refresh()
        }
    }

    /**
     * Opened from Android Auto's launcher (its intent says so) or by Android Auto itself, which
     * starts the last navigation app when the car connects.
     */
    fun opened(intent: Intent) {
        val tapped = intent.getBooleanExtra(LAUNCHER_EXTRA, false)
        tappedAtMs = if (tapped) now() else null
        AppLog.i(TAG) { if (tapped) "opened from Android Auto's launcher" else "started by Android Auto" }
        main.post { refresh() }
    }

    init {
        lifecycle.addObserver(this)
    }

    override fun onCreate(owner: LifecycleOwner) {
        keys.begin(now())
        app.cardroid.setup.AndroidAutoListing.checkOnce(carContext)
        carContext.getCarService(AppManager::class.java).setSurfaceCallback(this)
        Helper.listen(helperListener)
        Helper.request()
        listenToSpeed()
        main.post(ticker)
        refresh()
    }

    override fun onDestroy(owner: LifecycleOwner) {
        main.removeCallbacks(ticker)
        Helper.unlisten(helperListener)
        speedListener?.let { l ->
            runCatching { carContext.getCarService(CarHardwareManager::class.java).carInfo.removeSpeedListener(l) }
        }
        shellHandler.post {
            shell?.let(::releaseShell)
            shell = null
            AutoShellLive.set(false)
        }
        thread.quitSafely()
    }

    override fun onGetTemplate(): Template = when (state) {
        // Android Auto's navigation template needs one action at least: a small round one without a
        // label (labels make wide buttons); the car shell's own rail has Home and Back.
        AutoScreenState.ShowShell -> NavigationTemplate.Builder()
            .setActionStrip(
                ActionStrip.Builder()
                    .addAction(iconAction(R.drawable.ic_rail_back) { onShell { it.key(KEYCODE_BACK, true); it.key(KEYCODE_BACK, false) } })
                    .build(),
            )
            .build()
        // Shown only while Car Droid is Android Auto's navigation app of last use: Android Auto
        // starts it by itself then, and starts it again if it closes (closing would loop).
        AutoScreenState.KeyFullScreen -> MessageTemplate.Builder(carContext.getString(R.string.car_auto_key_full_screen))
            .setTitle("Car Droid")
            .setHeaderAction(Action.APP_ICON)
            .addAction(Action.Builder().setTitle(carContext.getString(R.string.car_auto_full_screen)).setOnClickListener { runCatching { CarDisplayService.start(carContext, CarDisplayService.ACTION_MIRROR) } }.build())
            .build()
        AutoScreenState.NeedsHelper -> MessageTemplate.Builder(carContext.getString(R.string.car_auto_needs_helper))
            .setTitle("Car Droid")
            .setHeaderAction(Action.APP_ICON)
            .build()
        AutoScreenState.NoTouchscreen -> MessageTemplate.Builder(carContext.getString(R.string.car_auto_no_touchscreen))
            .setTitle("Car Droid")
            .setHeaderAction(Action.APP_ICON)
            .build()
        AutoScreenState.Waiting -> MessageTemplate.Builder(carContext.getString(R.string.car_auto_starting))
            .setTitle("Car Droid")
            .setHeaderAction(Action.APP_ICON)
            .build()
    }

    private fun iconAction(icon: Int, click: () -> Unit) = Action.Builder()
        .setIcon(CarIcon.Builder(IconCompat.createWithResource(carContext, icon)).build())
        .setOnClickListener(click)
        .build()

    /** The state from what is there now; a change rebuilds the template. */
    private fun refresh() {
        keys.link(CarStatusBoard.state.value.link, now())
        val insideWithKey = InsideAndroidAutoSetting.on(carContext)
        // The key path's car display (one car shell per process: it goes first).
        val keyDisplay = CarStatusBoard.state.value.display != null
        val key = keys.presence(now())
        val next = autoScreenState(
            insideWithKey = insideWithKey,
            keyDisplay = keyDisplay,
            helperRunning = Helper.service != null,
            key = key,
            // The library tells no touchscreen apart: a car without one simply never taps.
            touchscreen = true,
        )
        val changed = next != state
        if (changed) {
            AppLog.i(TAG) { "$state -> $next" }
            state = next
            // Android Auto tells its area only once the map template shows: wait for it from now.
            if (next == AutoScreenState.ShowShell) surfaceAtMs = now()
            invalidate()
            // One car shell in the process at a time: the key path's, or this one.
            if (next != AutoScreenState.ShowShell) dropShell()
        }
        // Waiting only on a display a key that left kept (or the user's choice of this shell):
        // claim the one car shell, and the key path hands its display over (on a cable, no key).
        if (next == AutoScreenState.Waiting && keyDisplay && Helper.service != null && (key == KeyPresence.Away || insideWithKey)) {
            AutoShellLive.set(true)
        }
        val tap = tappedAtMs?.let { now() - it < TAP_MS } == true
        when (state) {
            AutoScreenState.ShowShell -> {
                // The tap is answered: Car Droid shows here.
                tappedAtMs = null
                surface?.let { s -> output?.let { o -> place(s, o) } }
            }
            // Once on arriving, and again on each tap in Android Auto's launcher.
            AutoScreenState.KeyFullScreen -> if (changed || tap) toTheKey(tap)
            else -> Unit
        }
    }

    /**
     * A Car Droid key shows Car Droid full screen: a tap on Car Droid in Android Auto's launcher
     * switches the car there. The app does not close: while Android Auto shows its map area with
     * Car Droid as its navigation app it starts it again at once (up to five times in seven
     * seconds, the picture stalling).
     */
    private fun toTheKey(tap: Boolean) {
        if (tap) runCatching { CarDisplayService.start(carContext, CarDisplayService.ACTION_MIRROR) }
        tappedAtMs = null
        AppLog.i(TAG) { if (tap) "a Car Droid key is in the car: full screen" else "a Car Droid key is in the car" }
    }

    /**
     * Lets go of Android Auto's surface first, then ends the shell: released in one go, its
     * compositor's window surface failed to go (EGL_BAD_SURFACE) and the next shell could not
     * draw into the surface ("already connected"), the picture stuck after a resize.
     */
    private fun releaseShell(sh: CarShell) {
        runCatching { sh.setOutput(null, 1, 1) }.onFailure { AppLog.w(TAG, "car shell's surface", it) }
        sh.release()
    }

    /**
     * Android Auto's surface refused the picture: a Car Droid process ended while drawing into it
     * (a crash, an update) and Android Auto still holds it for that one. Closing the car app makes
     * Android Auto start it again with a new surface (as switching to Maps and back does); at
     * most once in [HEAL_EVERY_MS], process-wide, so a refusal that stays is no loop.
     */
    private fun healSurface() {
        val now = now()
        if (now - lastHealMs < HEAL_EVERY_MS) return
        lastHealMs = now
        healing = true
        AppLog.w(TAG, "Android Auto's surface refused the picture: asking Android Auto for a new one")
        dropShell()
        runCatching { carContext.finishCarApp() }
    }

    private fun dropShell() {
        placedSurface = null
        placedOutput = null
        gestures = null
        shellHandler.post {
            shell?.let(::releaseShell)
            shell = null
            AutoShellLive.set(false)
        }
    }

    // Android Auto's surface.

    override fun onSurfaceAvailable(container: SurfaceContainer) {
        AppLog.i(TAG) { "surface ${container.width}x${container.height} at ${container.dpi} dpi" }
        val s = container.surface ?: return
        output = s
        surfaceAtMs = now()
        val next = AutoSurface(container.width, container.height, container.dpi, stable)
        surface = next
        if (state == AutoScreenState.ShowShell) place(next, s)
    }

    override fun onVisibleAreaChanged(visibleArea: Rect) {
        AppLog.i(TAG) { "visible area $visibleArea" }
    }

    override fun onStableAreaChanged(stableArea: Rect) {
        AppLog.i(TAG) { "stable area $stableArea" }
        stable = Bounds(stableArea.left, stableArea.top, stableArea.right, stableArea.bottom)
        val s = surface ?: return
        val next = s.copy(stable = stable)
        surface = next
        output?.let { if (state == AutoScreenState.ShowShell) place(next, it) }
    }

    override fun onSurfaceDestroyed(container: SurfaceContainer) {
        output = null
        placedOutput = null
        val lifted = gestures?.lift(SystemClock.uptimeMillis()).orEmpty()
        onShell { sh ->
            lifted.forEach(sh::touch)
            sh.setOutput(null, 1, 1)
        }
    }

    /** The car shell on [s]: created, pointed at the new surface, or built again at another size. */
    private fun place(s: AutoSurface, out: android.view.Surface) {
        // Closing for a new surface: this screen builds nothing more.
        if (healing) return
        val before = placedSurface
        val step = if (before == null) SurfaceStep.Create else stepFor(before, s)
        // Already built for this area and drawing into this surface: nothing to do.
        if (step == SurfaceStep.Attach && out === placedOutput) return
        // Android Auto tells its area just after the surface: wait for it rather than build twice.
        if (s.stable == null && now() - surfaceAtMs < AREA_WAIT_MS) return
        val helper = Helper.service ?: return
        placedSurface = s
        placedOutput = out
        if (step == SurfaceStep.Attach) {
            onShell {
                it.setOutput(out, s.width, s.height)
                if (it.outputRefused) main.post { healSurface() }
            }
            return
        }
        // Another area in the same session (Android Auto's own split, and back): the same shell,
        // resized, so its apps stay on screen and keep playing.
        if (step == SurfaceStep.Rebuild && shell != null) {
            AppLog.i(TAG) { "car shell resized for ${contentOf(s)}" }
            gestures = gesturesFor(s)
            val content = contentOf(s).let { Box(it.left, it.top, it.right, it.bottom) }
            onShell {
                it.resize(displayOf(s), out, s.width to s.height, content)
                if (it.outputRefused) main.post { healSurface() }
            }
            return
        }
        AppLog.i(TAG) { "car shell for ${contentOf(s)} ($step)" }
        // Raised at once, so the key path builds no display while this shell comes up.
        AutoShellLive.set(true)
        gestures = gesturesFor(s)
        val content = contentOf(s).let { Box(it.left, it.top, it.right, it.bottom) }
        shellHandler.post {
            shell?.let(::releaseShell)
            // Before the shell exists: the key path builds no display meanwhile.
            AutoShellLive.set(true)
            shell = runCatching {
                CarShell(
                    carContext, helper, displayOf(s), out, shellHandler, FPS, false,
                    onAndroidAuto = {},
                    toKey = {},
                    insideAndroidAuto = true,
                    outputSize = s.width to s.height,
                    content = content,
                ).also {
                    it.encode(true)
                    it.goHome()
                }
            }.onFailure { AppLog.e(TAG, "car shell inside Android Auto", it) }.getOrNull()
            if (shell?.outputRefused == true) main.post { healSurface() }
            if (shell == null) {
                AutoShellLive.set(false)
                // The next tick tries again.
                main.post {
                    placedSurface = null
                    placedOutput = null
                }
            }
        }
    }

    // Gestures.

    /** Android Auto's gestures on [s]'s area; a drag starts where the shell says (not on its rail's buttons). */
    private fun gesturesFor(s: AutoSurface) = SurfaceGestures(contentOf(s), SurfaceGestures.holdPx(s.dpi)) { tap -> shell?.dragStart(tap) }

    override fun onClick(x: Float, y: Float) = touches(gestures?.click(x, y, now()))
    override fun onScroll(distanceX: Float, distanceY: Float) = touches(gestures?.scroll(distanceX, distanceY, now()))
    override fun onFling(velocityX: Float, velocityY: Float) = touches(gestures?.fling(velocityX, velocityY, now()))
    override fun onScale(focusX: Float, focusY: Float, scaleFactor: Float) = touches(gestures?.scale(focusX, focusY, scaleFactor, now()))

    /** Replays [ts] on the car display, spaced as their timestamps say (a fling keeps its speed). */
    private fun touches(ts: List<SideMsg.Touch>?) {
        if (ts.isNullOrEmpty()) return
        val start = ts.first().timestampUs
        for (t in ts) shellHandler.postDelayed({ shell?.touch(t) }, (t.timestampUs - start) / 1000)
    }

    // Driving.

    private fun listenToSpeed() {
        val l = OnCarDataAvailableListener<Speed> { speed ->
            val v = speed.rawSpeedMetersPerSecond
            main.post { driving.speed(if (v.status == CarValue.STATUS_SUCCESS) v.value else null, now()) }
        }
        speedListener = l
        val listen = {
            runCatching { carContext.getCarService(CarHardwareManager::class.java).carInfo.addSpeedListener(carContext.mainExecutor, l) }
                .onFailure { AppLog.w(TAG, "no speed from Android Auto: the picture stays paused while driving is unknown", it) }
        }
        runCatching {
            carContext.requestPermissions(listOf(CAR_SPEED)) { granted, _ -> if (CAR_SPEED in granted) listen() }
        }.onFailure { listen() }
    }

    /** Drags that went quiet lift; the picture follows the car's movement and the user's choice. */
    private val ticker = object : Runnable {
        override fun run() {
            touches(gestures?.tick(now()))
            val paused = picturePaused(driving.moving(now()), PassengerSetting.on(carContext))
            onShell { it.setPaused(paused) }
            refresh()
            main.postDelayed(this, TICK_MS)
        }
    }

    private fun onShell(block: (CarShell) -> Unit) {
        shellHandler.post { shell?.let(block) }
    }

    private fun now() = SystemClock.uptimeMillis()

    private companion object {
        const val TAG = "cardroid-auto"
        const val FPS = 30
        const val TICK_MS = 50L
        const val TAP_MS = 8_000L
        const val AREA_WAIT_MS = 500L
        const val HEAL_EVERY_MS = 30_000L

        /** When the surface was last healed, for the whole process (a new screen comes after). */
        @Volatile var lastHealMs = -HEAL_EVERY_MS
        const val KEYCODE_BACK = 4
        const val CAR_SPEED = "com.google.android.gms.permission.CAR_SPEED"

        /** Android Auto's mark on an intent from its launcher. */
        const val LAUNCHER_EXTRA = "ANDROID_AUTO_APP_LAUNCHER_INTENT"
    }
}
