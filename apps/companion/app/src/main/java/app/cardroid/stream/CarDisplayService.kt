// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.stream

import app.cardroid.debug.AppLog
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.PowerManager
import android.os.SystemClock
import android.view.Display
import app.cardroid.ICarDisplay
import app.cardroid.MainActivity
import app.cardroid.R
import app.cardroid.core.Pairing
import app.cardroid.core.display.MainDisplay
import app.cardroid.core.display.PanelAction
import app.cardroid.core.side.ControlCode
import app.cardroid.core.side.SessionEvent
import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.SideSession
import app.cardroid.core.side.backoffMs
import app.cardroid.core.stream.CarControl
import app.cardroid.core.stream.Command
import app.cardroid.ui.text
import app.cardroid.core.stream.StreamController
import app.cardroid.core.ui.Link
import app.cardroid.pairing.TokenStore
import app.cardroid.adb.WirelessHelper
import app.cardroid.core.helper.helperRetryMs
import app.cardroid.helper.Helper
import app.cardroid.shell.CarScreenSetting
import app.cardroid.shell.CarShell

/**
 * The car display, as a foreground service: keeps looking for the key, runs the side-channel
 * session, and carries out what [StreamController] decides. All of it happens on one thread.
 */
class CarDisplayService : Service() {
    private val thread = HandlerThread("cardroid-stream").apply { start() }
    private val handler = Handler(thread.looper)
    private val controller = StreamController()
    private lateinit var store: TokenStore
    private lateinit var power: PowerManager

    private var privileged: ICarDisplay? = null
    private var session: SideSession? = null
    private var transport: SideTransport? = null
    private var encoder: Encoder? = null
    private var shell: CarShell? = null
    private var attempts = 0
    private var stopping = false
    private var wakeLock: PowerManager.WakeLock? = null
    private var connecting = false
    /** When the current search for the key began; an error turns red only after a while. */
    private var lookingSince: Long? = null
    private val connector = java.util.concurrent.Executors.newSingleThreadExecutor()

    /** The key welcomed this app on the current connection. */
    private var welcomed = false

    /** The debug page starts or stops following the key's log. */
    private val keyLogListener: (Boolean) -> Unit = { on ->
        handler.post {
            if (welcomed) transport?.send(SideMsg.Control(if (on) ControlCode.KeyLogOn else ControlCode.KeyLogOff))
        }
    }

    /** The app's helper (shell rights) appears or goes away. */
    private val helperListener: (ICarDisplay?) -> Unit = { service ->
        handler.post {
            CarStatusBoard.update { it.copy(helper = service != null) }
            if (service != null && privileged == null) {
                helperAttempts = 0
                privileged = service
                run(controller.onPrivileged(true, SystemClock.elapsedRealtime()))
                connectSoon(0)
            } else if (service == null) {
                privilegedGone()
            }
        }
    }

    private val displays = object : DisplayManager.DisplayListener {
        override fun onDisplayChanged(id: Int) {
            if (id != Display.DEFAULT_DISPLAY) return
            val state = getSystemService(DisplayManager::class.java).getDisplay(id)?.state ?: return
            val main = when (state) {
                Display.STATE_ON, Display.STATE_VR -> MainDisplay.ON
                Display.STATE_OFF -> MainDisplay.OFF
                else -> MainDisplay.DOZE
            }
            handler.post { run(controller.onMainDisplay(main)) }
        }

        override fun onDisplayAdded(id: Int) = Unit
        override fun onDisplayRemoved(id: Int) = Unit
    }

    /** Screen off and on: the reliable signal that the phone went to sleep or woke. */
    private val screen = object : android.content.BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val main = if (intent.action == Intent.ACTION_SCREEN_OFF) MainDisplay.OFF else MainDisplay.ON
            AppLog.i(TAG) { "phone screen: $main" }
            handler.post { run(controller.onMainDisplay(main)) }
        }
    }

    override fun onCreate() {
        super.onCreate()
        SoundDelaySetting.load(this)
        registerReceiver(
            screen,
            android.content.IntentFilter().apply {
                addAction(Intent.ACTION_SCREEN_OFF)
                addAction(Intent.ACTION_SCREEN_ON)
            },
        )
        store = TokenStore(this)
        power = getSystemService(PowerManager::class.java)
        app.cardroid.setup.AndroidAutoListing.checkOnce(this)
        startForeground(NOTIFICATION, notification(getString(R.string.car_notification_ready)), ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
        getSystemService(DisplayManager::class.java).registerDisplayListener(displays, handler)
        CarStatusBoard.update { it.copy(running = true, link = Link.Looking, where = KeyConnector.where(this, store.load()), problem = null) }
        // Android Auto's map in the launcher: the key keeps Android Auto drawing (asked at every welcome).
        if (CarScreenSetting.inLauncher(this)) controller.onAndroidAutoMap(true)
        controller.onPerformance(PerformanceSetting.on(this))
        // The user's choice of Car Droid inside Android Auto, and that one's car shell if it lives.
        applyInsideAndroidAuto()
        run(controller.onAutoShell(app.cardroid.car.AutoShellLive.live))
        app.cardroid.car.AutoShellLive.listen(autoShellListener)
        app.cardroid.debug.KeyLogBus.listenWanted(keyLogListener)
        runCatching {
            getSystemService(android.net.ConnectivityManager::class.java).registerNetworkCallback(
                android.net.NetworkRequest.Builder().addTransportType(android.net.NetworkCapabilities.TRANSPORT_WIFI).build(),
                wifiWatch,
            )
        }.onFailure { AppLog.w(TAG, "cannot watch Wi-Fi for the helper", it) }
        // Restarted (an update) a moment after the car showed the phone apps: they come back.
        val mirrorAt = getSharedPreferences(STATE, MODE_PRIVATE).getLong(MIRROR_AT, 0L)
        val now = SystemClock.elapsedRealtime()
        if (mirrorAt > 0 && now - mirrorAt in 0 until app.cardroid.core.stream.RESUME_WITHIN_MS) controller.resumeMirrorOnWelcome(now)
        Helper.listen(helperListener)
        if (Helper.service == null) {
            Helper.request()
            handler.postDelayed(helperWatch, HELPER_GRACE_MS)
            CarStatusBoard.update { it.copy(problem = getString(R.string.car_problem_no_helper)) }
        }
        handler.post(tick)
        connectSoon(0)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // A restart by the system (START_STICKY) carries no intent and changes nothing.
        if (intent != null) ServiceChoice.set(this, intent.action != ACTION_STOP)
        when (intent?.action) {
            ACTION_STOP -> handler.post { stopEverything() }
            ACTION_MIRROR -> handler.post { run(controller.onUserStart()) }
            ACTION_BACK_TO_ANDROID_AUTO -> handler.post { run(controller.onUserStop()) }
            ACTION_ANDROID_AUTO_MAP -> handler.post { run(controller.onAndroidAutoMap(CarScreenSetting.inLauncher(this))) }
            ACTION_PERFORMANCE -> handler.post { run(controller.onPerformance(PerformanceSetting.on(this))) }
            ACTION_INSIDE_ANDROID_AUTO -> handler.post { applyInsideAndroidAuto() }
        }
        return START_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private val autoShellListener: (Boolean) -> Unit = { live -> handler.post { run(controller.onAutoShell(live)) } }

    private fun applyInsideAndroidAuto() {
        val on = InsideAndroidAutoSetting.on(this)
        CarStatusBoard.update { it.copy(insideAndroidAuto = on) }
        run(controller.onInsideAndroidAuto(on))
    }

    override fun onDestroy() {
        getSystemService(DisplayManager::class.java).unregisterDisplayListener(displays)
        runCatching { unregisterReceiver(screen) }
        Helper.unlisten(helperListener)
        app.cardroid.car.AutoShellLive.unlisten(autoShellListener)
        app.cardroid.debug.KeyLogBus.unlistenWanted(keyLogListener)
        runCatching { getSystemService(android.net.ConnectivityManager::class.java).unregisterNetworkCallback(wifiWatch) }
        wakeLock?.takeIf { it.isHeld }?.release()
        thread.quitSafely()
        connector.shutdownNow()
        CarStatusBoard.update { app.cardroid.core.ui.Status(helper = it.helper) }
        super.onDestroy()
    }

    private val tick: Runnable = object : Runnable {
        override fun run() {
            session?.let { s -> handle(s.onTick(SystemClock.elapsedRealtime())) }
            controller.onTick(SystemClock.elapsedRealtime()).takeIf { it.isNotEmpty() }?.let {
                AppLog.i(TAG) { "the key stayed away: the car display and its apps end" }
                run(it)
            }
            rememberMirror()
            handler.postDelayed(this, TICK_MS)
        }
    }

    private var mirrorSavedMs = 0L

    /** While the car shows the phone apps, remembered every few seconds: an app restart resumes them. */
    private fun rememberMirror() {
        val now = SystemClock.elapsedRealtime()
        if (controller.mirroring && now - mirrorSavedMs >= MIRROR_SAVE_MS) {
            mirrorSavedMs = now
            getSharedPreferences(STATE, MODE_PRIVATE).edit().putLong(MIRROR_AT, now).apply()
        } else if (!controller.mirroring && mirrorSavedMs != 0L && session != null) {
            mirrorSavedMs = 0L
            getSharedPreferences(STATE, MODE_PRIVATE).edit().remove(MIRROR_AT).apply()
        }
    }

    private fun connectSoon(delayMs: Long) {
        handler.postDelayed({ connect() }, delayMs)
    }

    /** Tries to reach the key (on a worker thread), again and again until one answers. */
    private fun connect() {
        if (stopping || transport != null || connecting) return
        connecting = true
        val pairing = store.load()
        val helper = privileged
        connector.execute {
            val result = runCatching { KeyConnector.open(this, pairing, helper) }
            handler.post {
                connecting = false
                val socket = result.getOrNull()
                if (socket == null || stopping || transport != null) {
                    socket?.close()
                    val error = result.exceptionOrNull()
                    val why = error?.message
                    val now = SystemClock.elapsedRealtime()
                    val since = lookingSince ?: now.also { lookingSince = it }
                    // Waiting for the key is normal: only a key that is there and fails turns red.
                    val late = now - since >= RED_AFTER_MS && error !is NotNearby
                    CarStatusBoard.update {
                        it.copy(
                            link = Link.Looking,
                            where = KeyConnector.where(this, pairing),
                            problem = if (late) why else null,
                            detail = if (late) null else why,
                        )
                    }
                    if (!stopping) connectSoon(LOOK_EVERY_MS)
                    return@post
                }
                started(socket, pairing)
            }
        }
    }

    private fun started(socket: java.net.Socket, pairing: Pairing?) {
        AppLog.i(TAG) { "connected to ${pairing?.host?.let { "the agent at $it" } ?: "the key on this Wi-Fi"}" }
        attempts = 0
        lookingSince = null
        val s = SideSession(pairing?.token, CLIENT_NAME)
        session = s
        transport = SideTransport(
            socket,
            onMessage = { msg -> handler.post { session?.let { handle(it.onMessage(msg, SystemClock.elapsedRealtime())) } } },
            onClosed = { handler.post { lost() } },
        )
        s.start(SystemClock.elapsedRealtime()).forEach { transport?.send(it) }
        CarStatusBoard.update {
            it.copy(link = if (pairing?.token == null) Link.Pairing else Link.Connecting, where = KeyConnector.where(this, pairing), problem = null, detail = null)
        }
        notify(getString(R.string.car_notification_connected, KeyConnector.where(this, pairing)))
    }

    private fun handle(out: SideSession.Output) {
        out.send.forEach { transport?.send(it) }
        for (event in out.events) {
            // The key's own log goes to the debug page, nowhere else.
            if (event is SessionEvent.KeyLogIn) {
                app.cardroid.debug.KeyLogBus.text(event.text)
                continue
            }
            if (event !is SessionEvent.TouchIn && event !is SessionEvent.KeyIn) AppLog.i(TAG) { "key: $event" }
            when (event) {
                is SessionEvent.Welcomed -> CarStatusBoard.update { it.copy(link = Link.Connected, problem = null) }
                is SessionEvent.StatusIn -> CarStatusBoard.update { it.copy(mode = event.status.mode, pending = null) }
                is SessionEvent.Rejected -> CarStatusBoard.update { it.copy(link = Link.Refused, problem = getString(R.string.car_problem_key_refused, event.reason)) }
                else -> Unit
            }
            run(controller.onSession(event, SystemClock.elapsedRealtime()))
            // A key just welcomed us knows nothing of the launcher's map window yet.
            if (event is SessionEvent.Welcomed) shell?.keyWelcomed()
            if (event is SessionEvent.Welcomed) {
                welcomed = true
                // The debug page follows the key's log: asked again at every welcome, and the key
                // sends its black box again first.
                if (app.cardroid.debug.KeyLogBus.wanted) {
                    app.cardroid.debug.KeyLogBus.text("--- connected to the key again: its black box, then its lines ---\n")
                    transport?.send(SideMsg.Control(ControlCode.KeyLogOn))
                }
            }
            if (event == SessionEvent.Lost || event is SessionEvent.Rejected) lost()
        }
    }

    private fun lost() {
        if (session == null && transport == null) return
        welcomed = false
        session = null
        transport?.close()
        transport = null
        run(controller.onSession(SessionEvent.Lost, SystemClock.elapsedRealtime()))
        CarStatusBoard.update { if (it.link == Link.Refused) it.copy(mode = null) else it.copy(link = Link.Looking, mode = null) }
        if (!stopping) {
            notify(getString(R.string.car_notification_ready))
            connectSoon(backoffMs(attempts++))
        }
    }

    private var helperAttempts = 0

    /**
     * While the helper is missing: ask a running one for its interface again, and start one
     * through wireless debugging, less and less often (helperRetryMs).
     */
    private val helperWatch: Runnable = object : Runnable {
        override fun run() {
            if (stopping || privileged != null) return
            Helper.request()
            WirelessHelper.start(this@CarDisplayService)
            // A helper takes a couple of seconds to come up: the first retry waits longer than that.
            handler.postDelayed(this, helperRetryMs(++helperAttempts))
        }
    }

    /**
     * A Wi-Fi came up while the helper is missing (after a phone restart, at home or on a Car
     * Droid key's Wi-Fi): try at once instead of at the next slow retry. Wireless debugging works
     * on a Wi-Fi the phone trusts for it, and the app switches it on by itself.
     */
    private val wifiWatch = object : android.net.ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: android.net.Network) {
            handler.post {
                if (stopping || privileged != null) return@post
                AppLog.i(TAG) { "a Wi-Fi came up without the helper: starting it" }
                helperAttempts = 0
                handler.removeCallbacks(helperWatch)
                handler.postDelayed(helperWatch, WIFI_SETTLE_MS)
            }
        }
    }

    private fun privilegedGone() {
        if (privileged == null) return
        handler.removeCallbacks(helperWatch)
        handler.postDelayed(helperWatch, HELPER_GRACE_MS)
        privileged = null
        runCatching { shell?.release() }
        shell = null
        encoder?.release()
        encoder = null
        run(controller.onPrivileged(false))
    }

    private fun stopEverything() {
        stopping = true
        run(controller.onStopService())
        transport?.close()
        stopForeground(STOP_FOREGROUND_REMOVE)
        CarStatusBoard.update { app.cardroid.core.ui.Status(helper = it.helper) }
        stopSelf()
    }

    /** Carries out the controller's commands, in order. */
    private fun run(commands: List<Command>) {
        for (c in commands) runCatching { execute(c) }.onFailure {
            AppLog.e(TAG, "command $c", it)
            CarStatusBoard.update { s -> s.copy(problem = getString(problemFor(c), it.message ?: it.javaClass.simpleName)) }
        }
    }

    private fun execute(c: Command) {
        val p = privileged
        when (c) {
            is Command.CreateDisplay -> {
                val helper = p ?: error(getString(R.string.car_error_helper_not_running))
                val e = Encoder(c.encoder) { video -> if (transport?.send(video) == false) encoder?.requestKeyframe() }
                encoder = e
                // The shell in the part of the video the car shows; the encoder makes all of it.
                val area = c.area
                val sh = runCatching {
                    CarShell(
                        this, helper, c.display, e.surface, handler, c.encoder.fps, PerformanceSetting.on(this),
                        onAndroidAuto = { run(controller.onCarControl(CarControl.AndroidAuto)) },
                        toKey = { msg -> transport?.send(msg) },
                        outputSize = c.encoder.width to c.encoder.height,
                        content = if (area != null) {
                            app.cardroid.core.shell.Box(area.left, area.top, area.right, area.bottom)
                        } else {
                            app.cardroid.core.shell.Box(0, 0, c.encoder.width, c.encoder.height)
                        },
                    )
                }.getOrElse {
                    e.release()
                    encoder = null
                    throw it
                }
                shell = sh
                CarStatusBoard.update { it.copy(display = "${c.display.width}×${c.display.height}") }
                val group = sh.displayGroup()
                AppLog.i(TAG) { "car shell on display ${sh.shellDisplay}, display group $group" }
                // Applied after this command, on the same thread.
                handler.post { run(controller.onDisplayGroup(own = group > 0)) }
            }
            Command.ReleaseDisplay -> {
                shell?.release()
                shell = null
                encoder?.release()
                encoder = null
                encoding = false
                CarStatusBoard.update { it.copy(display = null) }
            }
            is Command.Encode -> {
                shell?.encode(c.on)
                encoder?.encode(c.on)
                encoding = c.on
            }
            Command.RequestKeyframe -> encoder?.requestKeyframe()
            is Command.Touch -> shell?.touch(c.touch)
            is Command.InjectKey -> shell?.key(c.keycode, c.down)
            // Android hands a media key to the player that has the media session, whichever
            // display it is on.
            is Command.MediaKey -> (p ?: error(getString(R.string.car_error_helper_not_running)))
                .injectKey(android.view.Display.DEFAULT_DISPLAY, c.keycode, c.down)
            is Command.Panel -> panel(c.actions)
            Command.StartLauncher -> shell?.goHome()
            Command.ShowChooser -> shell?.showChooser()
            is Command.Send -> transport?.send(c.msg)
            is Command.Notify -> {
                // The core names the notice; it reads in the user's language here.
                val text = c.words.text(this)
                notify(text)
                CarStatusBoard.update { it.copy(problem = text) }
            }
            is Command.StoreToken -> store.save(Pairing(store.load()?.host, store.load()?.port ?: PORT, c.token))
            Command.ForgetToken -> store.clear()
        }
    }

    /** The problem shown when [c] failed, with one argument: the reason. */
    private fun problemFor(c: Command) = when (c) {
        is Command.CreateDisplay -> R.string.car_problem_create_display
        Command.ReleaseDisplay -> R.string.car_problem_release_display
        is Command.Encode, Command.RequestKeyframe -> R.string.car_problem_encoder
        is Command.Touch, is Command.InjectKey -> R.string.car_problem_touch
        is Command.Panel -> R.string.car_problem_panel
        Command.StartLauncher -> R.string.car_problem_launcher
        Command.ShowChooser -> R.string.car_problem_chooser
        else -> R.string.car_problem_key
    }

    @Suppress("DEPRECATION")
    private fun panel(actions: List<PanelAction>) {
        AppLog.i(TAG) { "phone: $actions" }
        for (a in actions) when (a) {
            // The helper's wake-up key: ACQUIRE_CAUSES_WAKEUP needs a special permission since Android 14.
            PanelAction.WakeUp -> privileged?.wakeUp() ?: power.newWakeLock(
                PowerManager.SCREEN_BRIGHT_WAKE_LOCK or PowerManager.ACQUIRE_CAUSES_WAKEUP, "cardroid:wake",
            ).acquire(WAKE_MS)
            PanelAction.KeepAwake -> if (wakeLock?.isHeld != true) {
                wakeLock = power.newWakeLock(PowerManager.SCREEN_BRIGHT_WAKE_LOCK, "cardroid:car-display").apply { acquire() }
            }
            PanelAction.LetSleep -> wakeLock?.takeIf { it.isHeld }?.release()
            // After a wake-up the system turns the panel on a moment later: switch it off after it.
            PanelAction.PanelOff -> {
                privileged?.setPanelOn(false)
                handler.postDelayed({ if (controllerWantsDark()) privileged?.setPanelOn(false) }, PANEL_SETTLE_MS)
            }
            PanelAction.PanelOn -> privileged?.setPanelOn(true)
        }
    }

    private fun controllerWantsDark() = wakeLock?.isHeld == true

    private var encoding = false

    private fun controllerNotEncoding() = !encoding

    private fun notification(text: String): Notification {
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, getString(R.string.car_notification_channel), NotificationManager.IMPORTANCE_LOW))
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val stop = PendingIntent.getService(
            this, 1, Intent(this, CarDisplayService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE,
        )
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle("Car Droid")
            .setContentText(text)
            .setContentIntent(open)
            .setOngoing(true)
            .addAction(Notification.Action.Builder(null, getString(R.string.car_notification_stop), stop).build())
            .build()
    }

    private fun notify(text: String) {
        getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification(text))
    }

    companion object {
        const val ACTION_STOP = "app.cardroid.STOP"
        const val ACTION_MIRROR = "app.cardroid.MIRROR"
        const val ACTION_BACK_TO_ANDROID_AUTO = "app.cardroid.BACK_TO_ANDROID_AUTO"
        const val ACTION_ANDROID_AUTO_MAP = "app.cardroid.ANDROID_AUTO_MAP"
        const val ACTION_PERFORMANCE = "app.cardroid.PERFORMANCE"
        const val ACTION_INSIDE_ANDROID_AUTO = "app.cardroid.INSIDE_ANDROID_AUTO"
        private const val TAG = "cardroid-car-display"
        private const val CHANNEL = "car-display"
        private const val NOTIFICATION = 1
        private const val CLIENT_NAME = "Car Droid companion"
        private const val PORT = 5289
        private const val TICK_MS = 250L
        private const val LOOK_EVERY_MS = 3_000L
        private const val CONNECT_TIMEOUT_MS = 3_000
        private const val WAKE_MS = 1_000L
        private const val PANEL_SETTLE_MS = 700L
        private const val DETACH_AFTER_MS = 1_500L
        /** Not finding the key is normal while Android Auto's Wi-Fi comes up; red after this. */
        private const val RED_AFTER_MS = 30_000L
        /** A helper that is running answers within this; otherwise one is started. */
        private const val HELPER_GRACE_MS = 2_000L

        /** A Wi-Fi that just came up needs a moment before wireless debugging listens on it. */
        private const val WIFI_SETTLE_MS = 3_000L
        private const val MIRROR_SAVE_MS = 5_000L
        private const val STATE = "car-display"
        private const val MIRROR_AT = "mirror-at"

        fun start(context: Context, action: String? = null) {
            context.startForegroundService(Intent(context, CarDisplayService::class.java).setAction(action))
        }
    }
}
