// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.demo

import androidx.activity.ComponentActivity
import androidx.activity.addCallback
import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.view.GestureDetector
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.widget.FrameLayout
import app.cardroid.ICarDisplay
import app.cardroid.core.auto.INSIDE_SHORT_SIDE_DP
import app.cardroid.core.auto.SurfaceGestures
import app.cardroid.core.display.DisplaySpec
import app.cardroid.core.shell.Bounds
import app.cardroid.core.shell.Box
import app.cardroid.core.side.Pointer
import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.TouchKind
import app.cardroid.helper.Helper
import app.cardroid.shell.CarShell

/**
 * Debug builds only: the car shell on the phone's own screen, without a key or a car, for quick
 * tries and screenshots on an emulator. The real [CarShell] (the helper's displays, the
 * compositor, the launcher and its layout) draws into this activity's surface as it draws into
 * the key's encoder, and the screen's touches and Back reach it as the car's would. Nothing is
 * mocked: it needs the helper, started over adb as AGENTS.md shows, and only the shell user may
 * start it (it needs DUMP):
 *
 *     adb shell am start -n app.cardroid/.demo.CarDemoActivity --ei width 1280 --ei height 720 --ei dpi 160
 *
 * The surface is exactly the car's size at the screen's top left, so a screenshot cropped to it
 * is the car's picture pixel for pixel (a landscape phone holds 1920x1080). The test hooks of
 * DevControlReceiver (OPEN, SPLIT, FLOAT, HOME) drive it as they drive a real car shell. Started
 * again with `-f 0x20000000 --ez chooser true` it shows the choice a key's welcome brings, with
 * `--ez paused true|false` the card shown while the car moves without passenger use, with
 * `--ei area <width>` Car Droid's area narrowed as Android Auto's own split does (and back).
 * Started with `--ez insideAndroidAuto true` it is the shell Android Auto shows (its compact rail);
 * with `--ez androidAutoGestures true` too, the screen's touches reach it as Android Auto passes a
 * car's touches on: taps, scrolls and flings through Android's gesture detector, made touches
 * again by [SurfaceGestures] (a drag knows how far the finger went, not where it went down).
 */
class CarDemoActivity : ComponentActivity() {
    private val thread = HandlerThread("cardroid-demo").apply { start() }
    private val handler = Handler(thread.looper)
    private var carW = 1280
    private var carH = 720
    private var dpi = 160
    private var insideAndroidAuto = false
    private var androidAutoGestures = false
    private var holder: SurfaceHolder? = null
    private var helper: ICarDisplay? = null

    /** Touched only on [handler]'s thread, as the car display service does. */
    private var shell: CarShell? = null

    /** Android Auto's gestures on Car Droid's area, with `androidAutoGestures`; on [handler]'s thread. */
    private var gestures: SurfaceGestures? = null

    /** A drag left alone lifts, as the car app's own ticker lifts it. */
    private val gestureTick = object : Runnable {
        override fun run() {
            replay(gestures?.tick(SystemClock.uptimeMillis()))
            handler.postDelayed(this, GESTURE_TICK_MS)
        }
    }

    private val helperListener: (ICarDisplay?) -> Unit = { h ->
        runOnUiThread {
            helper = h
            startShell()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Back, by key or gesture on every Android version, is the car's Back.
        onBackPressedDispatcher.addCallback(this) { carBack() }
        carW = intent.getIntExtra("width", carW)
        carH = intent.getIntExtra("height", carH)
        dpi = intent.getIntExtra("dpi", dpi)
        insideAndroidAuto = intent.getBooleanExtra("insideAndroidAuto", false)
        androidAutoGestures = insideAndroidAuto && intent.getBooleanExtra("androidAutoGestures", false)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        window.setDecorFitsSystemWindows(false)
        window.attributes = window.attributes.apply {
            layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
        }
        val view = SurfaceView(this)
        view.holder.setFixedSize(carW, carH)
        view.holder.addCallback(object : SurfaceHolder.Callback {
            override fun surfaceCreated(h: SurfaceHolder) {
                holder = h
                startShell()
            }

            override fun surfaceChanged(h: SurfaceHolder, format: Int, w: Int, hh: Int) = Unit

            override fun surfaceDestroyed(h: SurfaceHolder) {
                holder = null
                stopShell()
            }
        })
        val detector = GestureDetector(this, AndroidAutoGestures(view))
        view.setOnTouchListener { v, e ->
            if (androidAutoGestures) detector.onTouchEvent(e) else touch(e, v.width, v.height)
            true
        }
        setContentView(
            FrameLayout(this).apply {
                setBackgroundColor(Color.BLACK)
                // The top left in every language (Arabic's start is the right): a screenshot crops
                // the car's picture there.
                layoutDirection = android.view.View.LAYOUT_DIRECTION_LTR
                addView(view, FrameLayout.LayoutParams(carW, carH, Gravity.TOP or Gravity.START))
            },
        )
        window.insetsController?.let {
            it.hide(WindowInsets.Type.systemBars())
            it.systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        }
        Helper.listen(helperListener)
        Helper.request()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handler.post {
            val s = shell ?: return@post
            if (intent.getBooleanExtra("chooser", false)) s.showChooser()
            if (intent.hasExtra("paused")) s.setPaused(intent.getBooleanExtra("paused", false))
            if (intent.hasExtra("area")) area(s, intent.getIntExtra("area", carW))
        }
    }

    override fun onDestroy() {
        Helper.unlisten(helperListener)
        stopShell()
        thread.quitSafely()
        super.onDestroy()
    }

    /** The shell once both the surface and the helper are there. */
    private fun startShell() {
        val h = helper ?: return
        val surface = holder?.surface ?: return
        val spec = DisplaySpec.tablet(carW, carH, dpi, shortSideDp())
        handler.post {
            if (shell != null) return@post
            shell = runCatching {
                CarShell(this, h, spec, surface, handler, FPS, false, onAndroidAuto = {}, toKey = {}, insideAndroidAuto = insideAndroidAuto).also {
                    it.encode(true)
                    it.goHome()
                }
            }.onFailure { android.util.Log.e(TAG, "car shell", it) }.getOrNull()
            if (androidAutoGestures) {
                gestures = gesturesOn(carW)
                handler.removeCallbacks(gestureTick)
                handler.post(gestureTick)
            }
        }
    }

    private fun stopShell() {
        handler.post {
            handler.removeCallbacks(gestureTick)
            gestures = null
            runCatching { shell?.release() }
            shell = null
        }
    }

    /**
     * The fewest dp on the display's short side: inside Android Auto as the car app makes it
     * ([INSIDE_SHORT_SIDE_DP], so `--ei dpi 288` at 1280x720 is Android Auto's own density), else
     * a tablet's, as on a key.
     */
    private fun shortSideDp() = if (insideAndroidAuto) INSIDE_SHORT_SIDE_DP else 600

    /** Android Auto's gestures on an area [width] wide; a drag starts where the shell says. */
    private fun gesturesOn(width: Int) = SurfaceGestures(Bounds(0, 0, width, carH), SurfaceGestures.holdPx(dpi)) { tap -> shell?.dragStart(tap) }

    /** Replays [ts] on the shell, spaced as their timestamps say, as the car app does. */
    private fun replay(ts: List<SideMsg.Touch>?) {
        if (ts.isNullOrEmpty()) return
        val start = ts.first().timestampUs
        for (t in ts) handler.postDelayed({ shell?.touch(t) }, (t.timestampUs - start) / 1000)
    }

    /** The screen's touches as Android Auto hands a car's touches to a navigation app's surface. */
    private inner class AndroidAutoGestures(private val view: android.view.View) : GestureDetector.SimpleOnGestureListener() {
        private fun sx() = carW.toFloat() / view.width.coerceAtLeast(1)
        private fun sy() = carH.toFloat() / view.height.coerceAtLeast(1)

        override fun onDown(e: MotionEvent) = true

        override fun onSingleTapUp(e: MotionEvent): Boolean {
            val x = e.x * sx()
            val y = e.y * sy()
            handler.post { replay(gestures?.click(x, y, SystemClock.uptimeMillis())) }
            return true
        }

        override fun onScroll(e1: MotionEvent?, e2: MotionEvent, distanceX: Float, distanceY: Float): Boolean {
            val dx = distanceX * sx()
            val dy = distanceY * sy()
            handler.post { replay(gestures?.scroll(dx, dy, SystemClock.uptimeMillis())) }
            return true
        }

        override fun onFling(e1: MotionEvent?, e2: MotionEvent, velocityX: Float, velocityY: Float): Boolean {
            val vx = velocityX * sx()
            val vy = velocityY * sy()
            handler.post { replay(gestures?.fling(vx, vy, SystemClock.uptimeMillis())) }
            return true
        }
    }

    /**
     * Car Droid's area narrowed to [width] (or widened back), as Android Auto's layout button does:
     * Android Auto takes its surface away and gives a new one, and the shell resizes in place.
     */
    private fun area(s: CarShell, width: Int) {
        val surface = holder?.surface ?: return
        val w = width.coerceIn(1, carW)
        s.setOutput(null, 1, 1)
        handler.postDelayed({
            if (shell !== s) return@postDelayed
            s.resize(DisplaySpec.tablet(w, carH, dpi, shortSideDp()), surface, carW to carH, Box(0, 0, w, carH))
            if (androidAutoGestures) gestures = gesturesOn(w)
        }, AREA_SWITCH_MS)
    }

    /** The screen's touch as the car's: in the car's pixels. */
    private fun touch(e: MotionEvent, viewW: Int, viewH: Int) {
        val kind = when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> TouchKind.Down
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> TouchKind.Up
            MotionEvent.ACTION_MOVE -> TouchKind.Move
            MotionEvent.ACTION_POINTER_DOWN -> TouchKind.PointerDown
            MotionEvent.ACTION_POINTER_UP -> TouchKind.PointerUp
            else -> return
        }
        val pointers = (0 until e.pointerCount).map { i ->
            Pointer(e.getPointerId(i), (e.getX(i) * carW / viewW).toInt(), (e.getY(i) * carH / viewH).toInt())
        }
        val t = SideMsg.Touch(e.eventTime * 1_000, kind, e.actionIndex, pointers)
        handler.post { shell?.touch(t) }
    }

    /** Back is the car's Back (to the app in front); the demo itself is left with Home. */
    private fun carBack() {
        handler.post {
            shell?.key(KeyEvent.KEYCODE_BACK, true)
            shell?.key(KeyEvent.KEYCODE_BACK, false)
        }
    }

    private companion object {
        const val TAG = "cardroid-demo"
        const val FPS = 30

        /** Between Android Auto's surface going and the new one coming, on a layout switch. */
        const val AREA_SWITCH_MS = 300L

        /** How often a quiet drag is looked at, as the car app's ticker does. */
        const val GESTURE_TICK_MS = 50L
    }
}
