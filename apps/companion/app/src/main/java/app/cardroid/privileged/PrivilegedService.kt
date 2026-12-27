// SPDX-License-Identifier: GPL-3.0-or-later
// The display flags, the input injection and the panel power calls follow scrcpy's server
// (server/src/main/java/com/genymobile/scrcpy/video/NewDisplayCapture.java,
// wrappers/{DisplayManager,InputManager,SurfaceControl,DisplayControl,WindowManager}.java,
// device/Device.java; tag v5.0.1, commit a60891a): Copyright (C) 2018 Genymobile,
// Copyright (C) 2018-2026 Romain Vimont, Licensed under the Apache License, Version 2.0.
package app.cardroid.privileged

import android.annotation.SuppressLint
import android.content.ComponentName
import android.content.Context
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.hardware.display.VirtualDisplayConfig
import android.hardware.input.InputManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.IBinder
import android.os.SystemClock
import android.system.Os
import android.util.Log
import android.view.InputDevice
import android.view.InputEvent
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.Surface
import app.cardroid.ICarDisplay
import app.cardroid.ICarDisplayListener
import app.cardroid.core.reflect.listenerProxy
import app.cardroid.core.shell.ANY_ORIENTATION
import app.cardroid.core.shell.ANY_ORIENTATION_TO_USER
import app.cardroid.core.shell.FORCE_RESIZE
import app.cardroid.core.shell.UNDEFINED_ORIENTATION_TO_NOSENSOR
import app.cardroid.core.shell.shapeChanges
import kotlin.system.exitProcess

/**
 * Runs in the app's helper with the shell user's rights: creates the car display, injects the
 * car's touches into it, powers the phone's panel and starts activities on the display.
 */
@SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi", "SoonBlockedPrivateApi")
class PrivilegedService(context: Context) : ICarDisplay.Stub() {
    private val shell = ShellContext(context)
    private val packages = context.packageManager
    private val displays = mutableMapOf<Int, VirtualDisplay>()

    private val displayManager: DisplayManager by lazy {
        // Built on the shell context: DisplayManager reports its context's package.
        DisplayManager::class.java.getDeclaredConstructor(Context::class.java)
            .apply { isAccessible = true }
            .newInstance(shell)
    }

    private val inputManager: InputManager by lazy { shell.getSystemService(InputManager::class.java) }

    /** Built on the shell context too: ConnectivityService checks the caller's package. */
    private val connectivity: ConnectivityManager by lazy {
        val icm = service(Context.CONNECTIVITY_SERVICE, "android.net.IConnectivityManager")
        ConnectivityManager::class.java
            .getDeclaredConstructor(Context::class.java, Class.forName("android.net.IConnectivityManager"))
            .apply { isAccessible = true }
            .newInstance(shell, icm)
    }

    // The flags include hidden ones (touch, trusted, own group, ...): on purpose, with the shell's rights.
    @SuppressLint("WrongConstant")
    override fun createDisplay(surface: Surface, width: Int, height: Int, densityDpi: Int, systemDecorations: Boolean, fill: Boolean): Int {
        var flags = DisplayManager.VIRTUAL_DISPLAY_FLAG_PUBLIC or
            DisplayManager.VIRTUAL_DISPLAY_FLAG_PRESENTATION or
            DisplayManager.VIRTUAL_DISPLAY_FLAG_OWN_CONTENT_ONLY or
            FLAG_SUPPORTS_TOUCH or FLAG_DESTROY_CONTENT_ON_REMOVAL or
            FLAG_TRUSTED or FLAG_OWN_DISPLAY_GROUP or FLAG_ALWAYS_UNLOCKED or
            FLAG_TOUCH_FEEDBACK_DISABLED or FLAG_OWN_FOCUS
        if (systemDecorations) flags = flags or FLAG_SHOULD_SHOW_SYSTEM_DECORATIONS
        // Never FLAG_ROTATES_WITH_CONTENT (scrcpy sets it, and turns its own picture with the
        // display): the car's screen cannot turn, so a portrait-only app (a calendar's alarm)
        // turned the whole display and reached the car on its side. See [keepLandscape] too.
        // On a virtual device of its own (as Android Auto's display is), the car display has its
        // own power group: the phone may lock and sleep while the car keeps it. Otherwise, a
        // display in the phone's group, which the app has to keep awake.
        var ignoresShapes = false
        val vd = if (android.os.Build.VERSION.SDK_INT >= 34) {
            runCatching {
                val config = displayConfig(surface, width, height, densityDpi, flags and FLAG_OWN_DISPLAY_GROUP.inv(), fill)
                onVirtualDevice(config).also { ignoresShapes = ignoresShapes(config) }
            }.getOrElse {
                Log.w(TAG, "no virtual device, using a plain display", it)
                val config = displayConfig(surface, width, height, densityDpi, flags, fill)
                ignoresShapes = ignoresShapes(config)
                displayManager.createVirtualDisplay(config)!!
            }
        } else {
            displayManager.createVirtualDisplay("Car Droid", width, height, densityDpi, surface, flags)
        }
        val id = vd.display.displayId
        keepLandscape(id)
        displays[id] = vd
        densities[id] = densityDpi
        val changes = if (fill) shapeChanges(android.os.Build.VERSION.SDK_INT, ignoresShapes, knowsAnyToUser) else emptyList()
        if (changes.isNotEmpty()) fillers[id] = Filler(changes)
        Log.i(TAG, "car display $id: ${width}x$height/$densityDpi, group ${displayGroupOf(id)}, " + when {
            !fill -> "apps keep their shape"
            ignoresShapes -> "apps fill it"
            changes.isNotEmpty() -> "apps fill it by changes $changes"
            else -> "portrait apps stay upright on this Android"
        })
        return id
    }

    /**
     * A display's configuration; with [fill] one that ignores the orientation, the aspect ratio and
     * the fixed size its apps ask for (a system call of Android 16's, not there on every phone).
     */
    @androidx.annotation.RequiresApi(34)
    private fun displayConfig(surface: Surface, width: Int, height: Int, dpi: Int, flags: Int, fill: Boolean): VirtualDisplayConfig {
        val builder = VirtualDisplayConfig.Builder("Car Droid", width, height, dpi).setSurface(surface).setFlags(flags)
        if (fill) runCatching {
            builder.javaClass.getMethod("setIgnoreActivitySizeRestrictions", Boolean::class.javaPrimitiveType).invoke(builder, true)
        }
        return builder.build()
    }

    /** Whether Android takes [config]'s wish to ignore its apps' shapes: the call may be there and switched off. */
    @androidx.annotation.RequiresApi(34)
    private fun ignoresShapes(config: VirtualDisplayConfig): Boolean =
        runCatching { config.javaClass.getMethod("isIgnoreActivitySizeRestrictions").invoke(config) as Boolean }.getOrDefault(false)

    private val knowsAnyToUser: Boolean by lazy {
        runCatching { android.content.pm.ActivityInfo::class.java.getField("OVERRIDE_ANY_ORIENTATION_TO_USER") }.isSuccess
    }

    /** A display its apps fill through Android's compatibility [changes], and the [apps] they are on for. */
    private class Filler(val changes: List<Long>) {
        val apps = mutableSetOf<String>()
    }

    private val fillers = java.util.concurrent.ConcurrentHashMap<Int, Filler>()

    /** Before [pkg] opens on the display: its screens read the changes as they are made. */
    private fun fillWith(pkg: String, displayId: Int) {
        val filler = fillers[displayId] ?: return
        synchronized(filledApps) {
            if (!filler.apps.add(pkg)) return
            filledApps.remember(pkg)
            for (change in filler.changes) compat("enable", change, pkg)
        }
    }

    /** The display is gone: the changes go too, unless another display has the app. */
    private fun stopFilling(displayId: Int) {
        val filler = fillers.remove(displayId) ?: return
        synchronized(filledApps) {
            for (pkg in filler.apps) {
                if (fillers.values.any { pkg in it.apps }) continue
                for (change in filler.changes) compat("reset", change, pkg)
                filledApps.forget(pkg)
            }
        }
    }

    /** Android keeps these changes over a restart: what a helper that ended suddenly left on goes off. */
    fun resetLeftFilling() = synchronized(filledApps) {
        for (pkg in filledApps.all()) {
            for (change in listOf(ANY_ORIENTATION_TO_USER, ANY_ORIENTATION, UNDEFINED_ORIENTATION_TO_NOSENSOR, FORCE_RESIZE)) compat("reset", change, pkg)
            filledApps.forget(pkg)
        }
    }

    private fun compat(what: String, change: Long, pkg: String) {
        runCatching { command("am", "compat", what, "--no-kill", change.toString(), pkg) }
            .onSuccess { Log.i(TAG, it.trim()) }
            .onFailure { Log.w(TAG, "compat $what $change $pkg", it) }
    }

    private val filledApps = FilledApps()

    /** The apps with changes on, in a file of the shell's, for the next helper ([resetLeftFilling]). */
    private class FilledApps {
        private val file = java.io.File(FILLED_APPS)

        fun all(): List<String> = runCatching { file.readLines().filter { it.isNotBlank() } }.getOrDefault(emptyList())

        fun remember(pkg: String) = write(all() + pkg)

        fun forget(pkg: String) = write(all() - pkg)

        private fun write(apps: List<String>) {
            runCatching { if (apps.isEmpty()) file.delete() else file.writeText(apps.distinct().joinToString("\n")) }
                .onFailure { Log.w(TAG, "filled apps", it) }
        }
    }

    /**
     * Apps' orientation requests are ignored on the car display (Android 12 and later), as on a
     * large screen: a portrait-only app is letterboxed, upright, and the display keeps the car's
     * size. Otherwise the window manager still turns the display for it, and the app lays out
     * for a portrait screen the car does not have.
     */
    private fun keepLandscape(displayId: Int) {
        runCatching {
            val wm = service("window", "android.view.IWindowManager")
            wm.javaClass.getMethod("setIgnoreOrientationRequest", Int::class.javaPrimitiveType, Boolean::class.javaPrimitiveType)
                .invoke(wm, displayId, true)
        }.onFailure { Log.w(TAG, "orientation requests on display $displayId", it) }
    }

    // A finished app's task stays listed for seconds, empty: only one with an activity counts.
    override fun displayHasTasks(displayId: Int): Boolean = runCatching {
        runningTasks().any { displayOf(it) == displayId && it.numActivities > 0 && it.topActivity != null }
    }.getOrDefault(true)

    private val backKeeper = java.util.concurrent.Executors.newSingleThreadScheduledExecutor { r ->
        Thread(r, "cardroid-back").apply { isDaemon = true }
    }
    private val keptOnBack = mutableMapOf<Int, java.util.concurrent.ScheduledFuture<*>>()

    /**
     * Back at an app's last screen sends it behind the home screen on a phone, but only when the
     * home screen opened it: since Android 14 an app opened any other way, as the car's are, is
     * finished instead, its player with it. Android asks the task organizer first; a task marked
     * there stays as it is. Marked for [KEEP_ON_BACK_MS] only: moved to the phone's screen later,
     * the app's Back must work there as ever.
     */
    @Synchronized
    override fun keepOnBack(displayId: Int): Boolean = runCatching {
        val tokens = runningTasks().filter { displayOf(it) == displayId }.map { it.javaClass.getField("token").get(it)!! }
        tokens.forEach { interceptLastBack(it, true) }
        keptOnBack.remove(displayId)?.cancel(false)
        keptOnBack[displayId] = backKeeper.schedule({
            tokens.forEach { token -> runCatching { interceptLastBack(token, false) } }
        }, KEEP_ON_BACK_MS, java.util.concurrent.TimeUnit.MILLISECONDS)
        tokens.isNotEmpty()
    }.onFailure { Log.w(TAG, "keep on Back, display $displayId", it) }.getOrDefault(false)

    private fun interceptLastBack(token: Any, on: Boolean) {
        val tasks = taskOrganizer()
        tasks.javaClass.getMethod("setInterceptBackPressedOnTaskRoot", Class.forName("android.window.WindowContainerToken"), Boolean::class.javaPrimitiveType)
            .invoke(tasks, token, on)
    }

    private fun taskOrganizer(): Any {
        val atm = service("activity_task", "android.app.IActivityTaskManager")
        val windows = atm.javaClass.getMethod("getWindowOrganizerController").invoke(atm)!!
        return windows.javaClass.getMethod("getTaskOrganizerController").invoke(windows)!!
    }

    /**
     * The packages playing now: a media session playing (or buffering, seeking), or a media player
     * sounding. Either alone was not enough: the session call is hidden and changes between
     * versions, and some players have no session. The shell holds MEDIA_CONTENT_CONTROL, which
     * shows every app's sessions, and MODIFY_AUDIO_ROUTING, which shows every player's app.
     */
    override fun playingPackages(): Array<String> {
        val playing = mutableSetOf<String>()
        runCatching { playing += sessionsPlaying() }.onFailure { Log.w(TAG, "media sessions", it) }
        runCatching { playing += playersSounding() }.onFailure { Log.w(TAG, "audio players", it) }
        return playing.toTypedArray()
    }

    /**
     * From the session service itself: MediaSessionManager cannot be made in this process
     * (app_process never sets up the media framework's service registry). Its getSessions gained a
     * parameter (Android 17 adds the caller's package), so the arguments follow its parameters:
     * no component, the phone's own user, the shell's package.
     */
    private fun sessionsPlaying(): List<String> {
        val service = service("media_session", "android.media.session.ISessionManager")
        val get = service.javaClass.methods.first { it.name == "getSessions" }
        val args: List<Any?> = get.parameterTypes.map { type ->
            when (type) {
                Int::class.javaPrimitiveType -> 0
                String::class.java -> SHELL_PACKAGE
                else -> null
            }
        }
        val result = get.invoke(service, *args.toTypedArray())
        val tokens = result as? List<*> ?: result?.javaClass?.getMethod("getList")?.invoke(result) as? List<*> ?: emptyList<Any>()
        return tokens.filterIsInstance<android.media.session.MediaSession.Token>()
            .map { android.media.session.MediaController(shell, it) }
            .filter { it.playbackState?.state in PLAYING_STATES }
            .map { it.packageName }
    }

    /** The apps whose media players sound now, from the audio service's list of players. */
    private fun playersSounding(): List<String> {
        val players = service("audio", "android.media.IAudioService").let {
            it.javaClass.getMethod("getActivePlaybackConfigurations").invoke(it) as List<*>
        }
        val config = android.media.AudioPlaybackConfiguration::class.java
        val started = config.getField("PLAYER_STATE_STARTED").getInt(null)
        val state = config.getMethod("getPlayerState")
        val uid = config.getMethod("getClientUid")
        return players.filterIsInstance<android.media.AudioPlaybackConfiguration>()
            .filter { state.invoke(it) == started && it.audioAttributes.usage == android.media.AudioAttributes.USAGE_MEDIA }
            .flatMap { shell.packageManager.getPackagesForUid(uid.invoke(it) as Int)?.toList().orEmpty() }
    }

    override fun attachSurface(displayId: Int, surface: Surface) {
        captures[displayId]?.let {
            it.surface = surface
            return
        }
        displays[displayId]?.surface = surface
    }

    override fun detachSurface(displayId: Int) {
        captures[displayId]?.let {
            it.surface = null
            return
        }
        displays[displayId]?.surface = null
    }

    override fun wakeUp() {
        injectKey(android.view.Display.DEFAULT_DISPLAY, KeyEvent.KEYCODE_WAKEUP, true)
        injectKey(android.view.Display.DEFAULT_DISPLAY, KeyEvent.KEYCODE_WAKEUP, false)
    }

    /** The shell's virtual device, created once (needs a companion association of the shell's). */
    private var virtualDevice: Any? = null

    @androidx.annotation.RequiresApi(34)
    private fun onVirtualDevice(config: VirtualDisplayConfig): VirtualDisplay {
        val device = virtualDevice ?: createVirtualDevice().also { virtualDevice = it }
        val create = device.javaClass.getMethod(
            "createVirtualDisplay",
            VirtualDisplayConfig::class.java,
            java.util.concurrent.Executor::class.java,
            VirtualDisplay.Callback::class.java,
        )
        return create.invoke(device, config, null, null) as VirtualDisplay
    }

    private fun createVirtualDevice(): Any {
        // The car display comes from `VirtualDevice.createVirtualDisplay(VirtualDisplayConfig, ...)`,
        // which Android 14 brought: before it, no virtual device and no association (and those
        // that earlier versions of the app left go).
        if (android.os.Build.VERSION.SDK_INT < 34) {
            companionIds()?.forEach { removeAssociation(it) }
            error("no virtual displays from a configuration before Android 14")
        }
        val association = shellAssociation() ?: error("no companion association for the shell")
        val stub = Class.forName("android.companion.virtual.IVirtualDeviceManager")
        val service = service("virtualdevice", "android.companion.virtual.IVirtualDeviceManager")
        val vdmClass = Class.forName("android.companion.virtual.VirtualDeviceManager")
        val vdm = vdmClass.getDeclaredConstructor(stub, Context::class.java).apply { isAccessible = true }.newInstance(service, shell)
        val builderClass = Class.forName("android.companion.virtual.VirtualDeviceParams\$Builder")
        val builder = builderClass.getDeclaredConstructor().newInstance()
        runCatching { builderClass.getMethod("setName", String::class.java).invoke(builder, "Car Droid") }
        // The car's tasks out of the phone's recent apps, as Android Auto's are. Flagged themselves,
        // they were still listed by launchers that keep a visible task of any display (Samsung's),
        // where a swipe closed Car Droid's car screen. A custom recents policy keeps them out first.
        runCatching {
            val paramsClass = Class.forName("android.companion.virtual.VirtualDeviceParams")
            val recents = paramsClass.getField("POLICY_TYPE_RECENTS").getInt(null)
            val custom = paramsClass.getField("DEVICE_POLICY_CUSTOM").getInt(null)
            builderClass.getMethod("setDevicePolicy", Int::class.javaPrimitiveType, Int::class.javaPrimitiveType).invoke(builder, recents, custom)
        }.onFailure { Log.w(TAG, "the car's tasks may show in the phone's recent apps", it) }
        val params = builderClass.getMethod("build").invoke(builder)
        val device = vdmClass.getMethod("createVirtualDevice", Int::class.javaPrimitiveType, Class.forName("android.companion.virtual.VirtualDeviceParams"))
            .invoke(vdm, association, params)!!
        Log.i(TAG, "virtual device created on association $association")
        watchActivities(device)
        return device
    }

    /** The task on top of each car display (not Car Droid's launcher), to follow it to the phone. */
    private val carTasks = java.util.concurrent.ConcurrentHashMap<Int, Int>()

    /** The densities of the car displays as they were made, read again once a display is gone. */
    private val densities = java.util.concurrent.ConcurrentHashMap<Int, Int>()

    private fun densityOf(displayId: Int): Int = densities[displayId] ?: runCatching {
        val m = android.util.DisplayMetrics()
        @Suppress("DEPRECATION")
        displayManager.getDisplay(displayId)!!.getRealMetrics(m)
        m.densityDpi
    }.getOrDefault(0)

    /** Android's tasks now, top first, from every display (its getTasks changed parameters over versions). */
    private fun runningTasks(): List<android.app.ActivityManager.RunningTaskInfo> {
        val atm = service("activity_task", "android.app.IActivityTaskManager")
        val get = atm.javaClass.methods.first { it.name == "getTasks" }
        val args: List<Any?> = get.parameterTypes.mapIndexed { i, type ->
            when (type) {
                Int::class.javaPrimitiveType -> if (i == 0) 100 else -1
                Boolean::class.javaPrimitiveType -> false
                else -> null
            }
        }
        @Suppress("UNCHECKED_CAST")
        return get.invoke(atm, *args.toTypedArray()) as List<android.app.ActivityManager.RunningTaskInfo>
    }

    private fun displayOf(task: android.app.ActivityManager.RunningTaskInfo) =
        runCatching { task.javaClass.getField("displayId").getInt(task) }.getOrDefault(-1)

    private fun tasksOn(displayId: Int) = runCatching { runningTasks().filter { displayOf(it) == displayId }.map { it.taskId } }.getOrDefault(emptyList())

    private fun displayOfTask(taskId: Int) = runCatching { runningTasks().firstOrNull { it.taskId == taskId }?.let(::displayOf) }.getOrNull()

    /**
     * Restarts the app on top of [taskId] after it moved between the car and the phone, when [still]
     * holds then. An app that handles a density change itself (Maps, YouTube) kept sizes measured for
     * the other screen, its text far too large or too small; restarted, as Android's own "restart for
     * a better view" does, it comes back from its saved state laid out for the screen it is on.
     */
    private fun restartLater(taskId: Int, why: String, still: () -> Boolean = { true }) {
        kotlin.concurrent.thread(name = "cardroid-restart", isDaemon = true) {
            Thread.sleep(RESTART_AFTER_MOVE_MS)
            if (!still()) return@thread
            runCatching {
                // Only a visible app restarts: behind the phone's lock screen it waits to be seen.
                var task = runningTasks().firstOrNull { it.taskId == taskId } ?: return@thread
                repeat(RESTART_WAIT_TRIES) {
                    if (runCatching { task.javaClass.getField("isVisible").getBoolean(task) }.getOrDefault(true)) return@repeat
                    Thread.sleep(RESTART_WAIT_MS)
                    task = runningTasks().firstOrNull { it.taskId == taskId } ?: return@thread
                }
                val token = task.javaClass.getField("token").get(task)
                val tasks = taskOrganizer()
                tasks.javaClass.getMethod("restartTaskTopActivityProcessIfVisible", Class.forName("android.window.WindowContainerToken"))
                    .invoke(tasks, token)
                Log.i(TAG, "task $taskId $why: restarted for its new screen's density")
            }.onFailure { Log.w(TAG, "restart task $taskId", it) }
        }
    }

    /** Hears about the apps on the displays: the app's car shell. */
    @Volatile private var listener: ICarDisplayListener? = null

    override fun setListener(l: ICarDisplayListener?) {
        listener = l
        runCatching { l?.asBinder()?.linkToDeath({ if (listener === l) listener = null }, 0) }
    }

    override fun resizeDisplay(displayId: Int, width: Int, height: Int, densityDpi: Int) {
        displays[displayId]?.resize(width, height, densityDpi)
    }

    /**
     * The virtual device reports which app is in front on each display and when a display has
     * nothing left (its app closed, or moved to the phone): the car shell decides what follows.
     */
    private fun watchActivities(device: Any) {
        runCatching {
            val listenerClass = Class.forName("android.companion.virtual.VirtualDeviceManager\$ActivityListener")
            val proxy = listenerProxy(listenerClass) { name, args ->
                val id = args.getOrNull(0) as? Int ?: return@listenerProxy
                if (!displays.containsKey(id)) return@listenerProxy
                runCatching {
                    when (name) {
                        "onTopActivityChanged" -> {
                            val top = args.getOrNull(1) as? android.content.ComponentName ?: return@runCatching
                            listener?.onTopActivity(id, top.flattenToString())
                            // Not Car Droid's own launcher: it never goes to the phone.
                            if (top.packageName != APP_PACKAGE) tasksOn(id).firstOrNull()?.let { carTasks[id] = it }
                        }
                        "onDisplayEmpty" -> {
                            listener?.onDisplayEmpty(id)
                            carTasks.remove(id)?.let { task ->
                                // Opened on the phone, the task left the car for the phone's display.
                                restartLater(task, "went to the phone") { displayOfTask(task) == android.view.Display.DEFAULT_DISPLAY && densityOf(id) != densityOf(android.view.Display.DEFAULT_DISPLAY) }
                            }
                        }
                    }
                }
            }
            device.javaClass.getMethod("addActivityListener", java.util.concurrent.Executor::class.java, listenerClass)
                .invoke(device, java.util.concurrent.Executors.newSingleThreadExecutor(), proxy)
        }.onFailure { Log.w(TAG, "activity listener", it) }
    }

    /**
     * The shell's own companion association (app streaming profile), created once. Read by id
     * through the companion service: `cmd companiondevice list` prints no ids on Android 13
     * (only `com.android.shell 02:00:00:aa:77:01`), and reading it there made every car display
     * associate again, until a change to the shell package crashed the system server. The
     * duplicates that left are removed here. Without the service, the listing's text decides,
     * and an association it shows without an id is never made again.
     */
    private fun shellAssociation(): Int? {
        companionIds()?.let { ids ->
            ids.drop(1).forEach { removeAssociation(it) }
            ids.firstOrNull()?.let { return it }
            associate()
            return companionIds()?.firstOrNull()
        }
        fun list() = command("cmd", "companiondevice", "list", "0")
        fun idIn(out: String) = Regex("mId=(\\d+), mUserId=0, mPackageName='com\\.android\\.shell'").find(out)?.groupValues?.get(1)?.toInt()
        val out = list()
        idIn(out)?.let { return it }
        if (out.contains(SHELL_ASSOCIATION_MAC, ignoreCase = true)) {
            Log.w(TAG, "the shell's companion association has no id to read: a plain display")
            return null
        }
        associate()
        return idIn(list())
    }

    private fun associate() {
        // USER_ID PACKAGE MAC PROFILE (positional; Android 13 reads no profile); a locally
        // administered MAC.
        val out = command(
            "cmd", "companiondevice", "associate", "0", SHELL_PACKAGE,
            SHELL_ASSOCIATION_MAC, "android.app.role.COMPANION_DEVICE_APP_STREAMING",
        )
        Log.i(TAG, "companion association: ${out.trim()}")
    }

    private fun command(vararg args: String): String =
        ProcessBuilder(*args).redirectErrorStream(true).start().inputStream.bufferedReader().readText()

    private val companionService: Any? by lazy {
        runCatching { service("companiondevice", "android.companion.ICompanionDeviceManager") }
            .onFailure { Log.w(TAG, "companion service", it) }
            .getOrNull()
    }

    /** The ids of the shell's associations on [SHELL_ASSOCIATION_MAC], oldest first; null when the service cannot tell. */
    private fun companionIds(): List<Int>? {
        if (android.os.Build.VERSION.SDK_INT < 33) return null
        val cdm = companionService ?: return null
        return runCatching {
            val list = cdm.javaClass.getMethod("getAssociations", String::class.java, Int::class.javaPrimitiveType)
                .invoke(cdm, SHELL_PACKAGE, 0) as List<*>
            list.filterIsInstance<android.companion.AssociationInfo>()
                .filter { it.deviceMacAddress?.toString().equals(SHELL_ASSOCIATION_MAC, ignoreCase = true) }
                .map { it.id }
                .sorted()
        }.onFailure { Log.w(TAG, "the shell's companion associations", it) }.getOrNull()
    }

    private fun removeAssociation(id: Int) {
        val cdm = companionService ?: return
        runCatching { cdm.javaClass.getMethod("disassociate", Int::class.javaPrimitiveType).invoke(cdm, id) }
            .onSuccess { Log.i(TAG, "removed companion association $id") }
            .onFailure { Log.w(TAG, "companion association $id stays", it) }
    }

    override fun releaseDisplay(displayId: Int) {
        captures.remove(displayId)?.let {
            it.running = false
            return
        }
        displays.remove(displayId)?.release()
        stopFilling(displayId)
    }

    override fun injectMotion(displayId: Int, action: Int, ids: IntArray, xs: FloatArray, ys: FloatArray, downTimeMs: Long) {
        val n = ids.size
        if (n == 0) return
        val props = Array(n) { i ->
            MotionEvent.PointerProperties().apply {
                id = ids[i]
                toolType = MotionEvent.TOOL_TYPE_FINGER
            }
        }
        val coords = Array(n) { i ->
            MotionEvent.PointerCoords().apply {
                x = xs[i]
                y = ys[i]
                pressure = 1f
                size = 1f
            }
        }
        val event = MotionEvent.obtain(
            downTimeMs, SystemClock.uptimeMillis(), action, n, props, coords,
            0, 0, 1f, 1f, 0, 0, InputDevice.SOURCE_TOUCHSCREEN, 0,
        )
        inject(event, displayId)
        event.recycle()
    }

    override fun injectKey(displayId: Int, keyCode: Int, down: Boolean) {
        val now = SystemClock.uptimeMillis()
        val event = KeyEvent(
            now, now, if (down) KeyEvent.ACTION_DOWN else KeyEvent.ACTION_UP, keyCode, 0, 0,
            KeyEvent.KEYCODE_UNKNOWN, 0, 0, InputDevice.SOURCE_KEYBOARD,
        )
        inject(event, displayId)
    }

    override fun setPanelOn(on: Boolean): Boolean {
        val mode = if (on) POWER_MODE_NORMAL else POWER_MODE_OFF
        val surfaceControl = Class.forName("android.view.SurfaceControl")
        val setMode = surfaceControl.getMethod("setDisplayPowerMode", IBinder::class.java, Int::class.javaPrimitiveType)
        val ids = physicalDisplayIds() ?: return false
        var ok = true
        for (id in ids) {
            val token = physicalDisplayToken(id) ?: continue
            ok = ok and runCatching { setMode.invoke(null, token, mode); true }.getOrElse {
                Log.e(TAG, "panel power", it)
                false
            }
        }
        return ok
    }

    override fun showImeOn(displayId: Int) {
        runCatching {
            val wm = service("window", "android.view.IWindowManager")
            wm.javaClass.getMethod("setDisplayImePolicy", Int::class.javaPrimitiveType, Int::class.javaPrimitiveType)
                .invoke(wm, displayId, DISPLAY_IME_POLICY_LOCAL)
        }.onFailure { Log.e(TAG, "IME policy", it) }
    }

    /**
     * Starts [component] as a launcher does (MAIN, LAUNCHER): Android refuses explicit starts
     * that do not match an app's own intent filters (YouTube Studio enforces it).
     */
    override fun startOnDisplay(component: String, displayId: Int): Boolean {
        fillWith(component.substringBefore('/'), displayId)
        // An app already open on another screen (the phone's, most often) keeps its task there and
        // would come back to it instead of the car's display: move that task over first.
        val moved = moveTaskHere(component, displayId)
        // A new task, out of the phone's recent apps (as Android Auto's are): it is on the car, and
        // picked there it would leave the car for the phone, or a swipe would close it.
        val ok = am(
            "start", "--display", displayId.toString(), "-f", "0x18800000",
            "-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER", "-n", component,
        )
        if (moved != null) restartLater(moved, "came from the phone")
        return ok
    }

    /**
     * Moves the task [component] (package/class) opens in to [displayId] when it lives on
     * another display. The task is found by the activity's affinity, so Car Droid's car
     * launcher never takes the app's phone screen (same package, its own affinity) to the car.
     */
    private fun moveTaskHere(component: String, displayId: Int): Int? {
        val pkg = component.substringBefore('/')
        val affinity = runCatching {
            ComponentName.unflattenFromString(component)?.let { packages.getActivityInfo(it, 0).taskAffinity }
        }.getOrNull()
        val owner = app.cardroid.core.shell.taskOwner(pkg, affinity)
        return runCatching {
            val p = ProcessBuilder("dumpsys", "activity", "activities").redirectErrorStream(true).start()
            val out = p.inputStream.bufferedReader().readText()
            p.waitFor()
            val place = app.cardroid.core.shell.taskOf(out, owner) ?: return@runCatching null
            if (place.displayId == displayId) return@runCatching null
            Log.i(TAG, "moving $owner's task ${place.taskId} from display ${place.displayId} to $displayId")
            am("display", "move-stack", place.taskId.toString(), displayId.toString())
            place.taskId.takeIf { densityOf(place.displayId) != densityOf(displayId) }
        }.onFailure { Log.w(TAG, "move task of $pkg", it) }.getOrNull()
    }

    override fun startViewOnDisplay(component: String, uri: String, displayId: Int): Boolean {
        fillWith(component.substringBefore('/'), displayId)
        return am(
            // An existing task of that app on the display takes the address (singleTask), else a new one.
            "start", "--display", displayId.toString(), "-f", "0x10000000",
            "-a", "android.intent.action.VIEW", "-c", "android.intent.category.BROWSABLE", "-d", uri, "-n", component,
        )
    }

    override fun startTypedOnDisplay(component: String, action: String, type: String, displayId: Int): Boolean {
        fillWith(component.substringBefore('/'), displayId)
        // The app open on the phone's own screen comes over with its task, as startOnDisplay does.
        moveTaskHere(component, displayId)
        return am("start", "--display", displayId.toString(), "-f", "0x10000000", "-a", action, "-t", type, "-n", component)
    }

    /**
     * Android's installer on Car Droid's own APK, started by the shell on the phone's screen (a
     * car display of ours may have the focus), with Google Play named as installer. Only that
     * APK: the address is fixed here, not taken from the caller.
     */
    /**
     * Android's installer on the app's own APK (or the update it downloaded), Google Play named as
     * installer. True only when the installer is up: some versions close it at once when the shell
     * asks ("needs to declare REQUEST_INSTALL_PACKAGES"), and the app then asks it itself.
     */
    override fun startPlayInstall(installer: String, apk: String): Boolean {
        if (!startInstaller(installer, apk)) return false
        Thread.sleep(INSTALLER_UP_MS)
        val pkg = installer.substringBefore('/')
        return runCatching { command("dumpsys", "activity", "activities").lineSequence().any { "ActivityRecord" in it && pkg in it } }.getOrDefault(true)
    }

    private fun startInstaller(installer: String, apk: String): Boolean = am(
        "start", "--display", "0", "-n", installer,
        "-a", "android.intent.action.INSTALL_PACKAGE",
        // Only the app's own provider: its APK, or the update it downloaded and checked.
        "-d", apk.takeIf { it.startsWith("content://${app.cardroid.setup.OwnApkProvider.AUTHORITY}/") } ?: app.cardroid.setup.OwnApkProvider.URI_STRING,
        "-t", app.cardroid.setup.OwnApkProvider.APK_TYPE,
        "--es", "android.intent.extra.INSTALLER_PACKAGE_NAME", app.cardroid.core.auto.PLAY_STORE,
        "--ez", "android.intent.extra.NOT_UNKNOWN_SOURCE", "true",
        "--ei", "android.intent.extra.INSTALL_REASON", "1",
    )

    /** Other apps' private displays are not listed to the shell; `dumpsys display` shows them all. */
    override fun carScreenOf(pkg: String): IntArray = runCatching {
        val p = ProcessBuilder("dumpsys", "display").redirectErrorStream(true).start()
        val out = p.inputStream.bufferedReader().readText()
        p.waitFor()
        val s = app.cardroid.core.shell.carScreenOf(out, pkg) ?: return@runCatching IntArray(0)
        val rail = app.cardroid.core.shell.androidAutoRailOf(out)
        intArrayOf(s.displayId, s.width, s.height, rail?.width ?: 0, rail?.height ?: 0, if (s.drawn) 1 else 0)
    }.onFailure { Log.w(TAG, "car screen of $pkg", it) }.getOrDefault(IntArray(0))

    /** A display's pictures drawn into a surface of the app's, on a thread of its own. */
    private inner class Capture(val sourceId: Int, first: Surface?, val width: Int, val height: Int, val intervalMs: Long) : Thread("cardroid-capture-$sourceId") {
        /** Where the pictures go; null while the car does not show them, and the loop then waits. */
        @Volatile var surface: Surface? = first
            set(value) {
                field = value
                java.util.concurrent.locks.LockSupport.unpark(this)
            }

        @Volatile var running = true
            set(value) {
                field = value
                java.util.concurrent.locks.LockSupport.unpark(this)
            }

        /** Until then (uptime) pictures come as fast as the phone can: someone touches the map. */
        @Volatile var hurryUntilMs = 0L

        /** The part of the picture a window shows (null: all of it). */
        @Volatile var view: app.cardroid.core.shell.View? = null

        /** Where Android Auto's dashboard lies over the map (its pixels), null when not on show. */
        @Volatile var dashboard: android.graphics.Rect? = null

        /** The part of the keyboard's display its keys use (0: all of it). */
        @Volatile var keyboardWidth = 0

        /** Android Auto's keyboard as last drawn (width, height), null while it is down. */
        @Volatile var keyboardSize: IntArray? = null

        override fun run() {
            // Any failure ends this capture only, never the helper.
            runCatching { loop() }.onFailure { Log.w(TAG, "capture of display $sourceId ended", it) }
        }

        /**
         * SurfaceFlinger's own screenshot of the source (`screencap -d`, raw): the only capture
         * that shows another app's private display. The window manager's comes back blank.
         *
         * Drawn with a software canvas: each layout hands this capture a new copy of the same
         * surface, and a hardware canvas on a second copy while the first still holds the surface
         * aborted the whole helper (hwui: "drawRenderNode called on a context with no surface").
         * The copy in use is released before the next one is taken, and a refused canvas is an
         * error of one picture, never the helper's end.
         */
        private fun loop() {
            var sfId = surfaceFlingerIdOf(sourceId) ?: error("SurfaceFlinger does not show display $sourceId (Android Auto not drawing?)")
            val rect = android.graphics.Rect(0, 0, width, height)
            var failures = 0
            var bitmap: android.graphics.Bitmap? = null
            var drawing: Surface? = null
            // Android Auto's keyboard, a display of its own over the map's bottom while one types.
            var keyboard: String? = null
            var keyboardBitmap: android.graphics.Bitmap? = null
            var keyboardLookedAt = 0L
            var dashboardId: String? = null
            var dashboardBitmap: android.graphics.Bitmap? = null
            try {
                while (running) {
                    val started = SystemClock.uptimeMillis()
                    val wanted = surface
                    if (wanted !== drawing) {
                        drawing?.let { old -> runCatching { old.release() } }
                        drawing = wanted
                    }
                    if (drawing == null) {
                        // Nobody shows the pictures (the car shows something else, or the key
                        // left): no screenshots and no keyboard lookups until a surface comes
                        // back or the capture ends. Looping on here kept a core busy for as long
                        // as the display lived, at full speed in performance mode (no interval).
                        while (running && surface == null) java.util.concurrent.locks.LockSupport.park(this)
                        continue
                    }
                    if (started - keyboardLookedAt >= KEYBOARD_LOOK_MS) {
                        keyboardLookedAt = started
                        val found = runCatching { sfDisplayNamed(app.cardroid.core.shell.ANDROID_AUTO_KEYBOARD) }.getOrNull()
                        if (found != keyboard) Log.i(TAG, if (found != null) "Android Auto's keyboard is up: drawn over the map" else "Android Auto's keyboard is down")
                        keyboard = found
                        if (found == null) keyboardSize = null
                        dashboardId = if (dashboard == null) null else runCatching { sfDisplayNamed("Dashboard") }.getOrNull()
                    }
                    val target = drawing
                    if (target != null) {
                        runCatching {
                            val b = grab(sfId, bitmap).also { bitmap = it }
                            val kb = keyboard?.let { id -> runCatching { grab(id, keyboardBitmap) }.getOrNull() }?.also { keyboardBitmap = it }
                            val canvas = target.lockCanvas(null)
                            try {
                                canvas.drawBitmap(b, null, rect, null)
                                // Android Auto's dashboard cards, where they cover the map on its screen.
                                val dash = dashboard
                                val dashId = dashboardId
                                if (dash != null && dashId != null) {
                                    runCatching { grab(dashId, dashboardBitmap) }.getOrNull()?.let {
                                        dashboardBitmap = it
                                        canvas.drawBitmap(it, null, dash, keyboardPaint)
                                    }
                                }
                                // On the bottom of the part the window shows, centred, shrunk to
                                // its width when wider: every key shows (keyboardPlace).
                                if (kb != null) {
                                    val shown = view ?: app.cardroid.core.shell.View(0.0, 0.0, width.toDouble(), height.toDouble())
                                    // Only the part its keys use: laid out for the map's card in
                                    // Android Auto's split, the rest of its display is empty.
                                    val keysW = keyboardWidth.takeIf { it in 1 until kb.width } ?: kb.width
                                    val k = app.cardroid.core.shell.keyboardPlace(keysW, kb.height, shown)
                                    val to = android.graphics.RectF(
                                        k.left.toFloat(), k.top.toFloat(),
                                        (k.left + keysW * k.scale).toFloat(), (k.top + kb.height * k.scale).toFloat(),
                                    )
                                    canvas.drawBitmap(kb, android.graphics.Rect(0, 0, keysW, kb.height), to, keyboardPaint)
                                    keyboardSize = intArrayOf(keysW, kb.height)
                                }
                            } finally {
                                target.unlockCanvasAndPost(canvas)
                            }
                            failures = 0
                        }.onFailure {
                            if (failures++ % 50 == 0) Log.w(TAG, "capture of display $sourceId", it)
                            // Android Auto may have given the map a new surface: look it up again.
                            if (failures % 10 == 0) surfaceFlingerIdOf(sourceId)?.let { id -> sfId = id }
                        }
                    }
                    val interval = if (SystemClock.uptimeMillis() < hurryUntilMs) 0L else intervalMs
                    val left = interval - (SystemClock.uptimeMillis() - started)
                    if (left > 0) runCatching { sleep(left) }
                }
            } finally {
                drawing?.let { runCatching { it.release() } }
            }
        }

        /** SurfaceFlinger's raw screenshot of display [sfId] into [reuse] when it has the size. */
        private fun grab(sfId: String, reuse: android.graphics.Bitmap?): android.graphics.Bitmap {
            val p = ProcessBuilder("screencap", "-d", sfId).start()
            val raw = p.inputStream.readBytes()
            p.waitFor()
            if (raw.size < 16) error("screencap of SurfaceFlinger display $sfId gave ${raw.size} bytes")
            val w = java.nio.ByteBuffer.wrap(raw, 0, 4).order(java.nio.ByteOrder.LITTLE_ENDIAN).int
            val h = java.nio.ByteBuffer.wrap(raw, 4, 4).order(java.nio.ByteOrder.LITTLE_ENDIAN).int
            val header = raw.size - w * h * 4
            if (w <= 0 || h <= 0 || header !in 12..16) error("unexpected screencap output: ${raw.size} bytes for ${w}x$h")
            val b = reuse?.takeIf { it.width == w && it.height == h }
                ?: android.graphics.Bitmap.createBitmap(w, h, android.graphics.Bitmap.Config.ARGB_8888)
            b.copyPixelsFromBuffer(java.nio.ByteBuffer.wrap(raw, header, w * h * 4))
            return b
        }
    }

    /** SurfaceFlinger's id of the display named [name] (`screencap -d`), if it exists now. */
    private fun sfDisplayNamed(name: String): String? {
        val p = ProcessBuilder("dumpsys", "SurfaceFlinger", "--display-id").redirectErrorStream(true).start()
        val out = p.inputStream.bufferedReader().readText()
        p.waitFor()
        return app.cardroid.core.shell.surfaceFlingerIdOf(out, name)
    }

    private fun surfaceFlingerIdOf(displayId: Int): String? {
        fun dump(vararg args: String) = ProcessBuilder("dumpsys", *args).redirectErrorStream(true).start().let { p ->
            p.inputStream.bufferedReader().readText().also { p.waitFor() }
        }
        val name = app.cardroid.core.shell.displayNameOf(dump("display"), displayId) ?: return null
        return app.cardroid.core.shell.surfaceFlingerIdOf(dump("SurfaceFlinger", "--display-id"), name)
    }

    private val captures = mutableMapOf<Int, Capture>()

    /** Smooth shrinking for the keyboard drawn into a narrow window. */
    private val keyboardPaint = android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG)

    override fun androidAutoNavIcon(): IntArray = railSpot { line, upright -> app.cardroid.core.shell.firstIconCenter(line) }

    override fun androidAutoLayoutButton(): IntArray = railSpot { line, upright -> app.cardroid.core.shell.layoutButtonCenter(line, upright) }

    /**
     * A spot on Android Auto's rail, found along its middle line (down an upright rail, across one
     * lying at the bottom) by [find] from which pixels there are bright: (x, y) in the rail's
     * pixels, empty when not found.
     */
    private fun railSpot(find: (BooleanArray, Boolean) -> Int?): IntArray = runCatching {
        val rail = railPicture() ?: return@runCatching IntArray(0)
        if (rail.upright) {
            val y = find(rail.middleLine(), true) ?: return@runCatching IntArray(0)
            intArrayOf(rail.w / 2, y)
        } else {
            val x = find(rail.middleLine(), false) ?: return@runCatching IntArray(0)
            intArrayOf(x, rail.h / 2)
        }
    }.getOrDefault(IntArray(0))

    override fun androidAutoRailIcons(grid: Int): IntArray = runCatching {
        val rail = railPicture() ?: return@runCatching IntArray(0)
        val runs = app.cardroid.core.shell.iconRuns(rail.middleLine())
        val out = mutableListOf(runs.size)
        for (run in runs) {
            val size = run.last - run.first + 1
            val middle = (run.first + run.last) / 2
            // The icon's square, across the rail from its run along the middle line.
            val (left, top) = if (rail.upright) {
                (rail.w / 2 - size / 2).coerceIn(0, maxOf(0, rail.w - size)) to run.first
            } else {
                run.first to (rail.h / 2 - size / 2).coerceIn(0, maxOf(0, rail.h - size))
            }
            out += if (rail.upright) listOf(rail.w / 2, middle) else listOf(middle, rail.h / 2)
            out += app.cardroid.core.shell.iconGrid(rail::argb, left, top, size, grid).toList()
        }
        out.toIntArray()
    }.getOrDefault(IntArray(0))

    /** Android Auto's rail ("GhFacetBar" display) as `screencap` gives it: RGBA after a header. */
    private class RailPicture(val raw: ByteArray, val w: Int, val h: Int, val header: Int) {
        val upright get() = h >= w

        fun argb(x: Int, y: Int): Int {
            val o = header + (y.coerceIn(0, h - 1) * w + x.coerceIn(0, w - 1)) * 4
            return (0xff shl 24) or ((raw[o].toInt() and 0xff) shl 16) or ((raw[o + 1].toInt() and 0xff) shl 8) or (raw[o + 2].toInt() and 0xff)
        }

        fun bright(x: Int, y: Int): Boolean {
            val o = header + (y * w + x) * 4
            return maxOf(raw[o].toInt() and 0xff, raw[o + 1].toInt() and 0xff, raw[o + 2].toInt() and 0xff) > 60
        }

        /** Which pixels along the rail's middle line (down an upright one, across one lying) are bright. */
        fun middleLine() = if (upright) BooleanArray(h) { bright(w / 2, it) } else BooleanArray(w) { bright(it, h / 2) }
    }

    private fun railPicture(): RailPicture? {
        val id = sfDisplayNamed("GhFacetBar") ?: return null
        val p = ProcessBuilder("screencap", "-d", id).start()
        val raw = p.inputStream.readBytes()
        p.waitFor()
        if (raw.size < 16) return null
        val w = java.nio.ByteBuffer.wrap(raw, 0, 4).order(java.nio.ByteOrder.LITTLE_ENDIAN).int
        val h = java.nio.ByteBuffer.wrap(raw, 4, 4).order(java.nio.ByteOrder.LITTLE_ENDIAN).int
        val header = raw.size - w * h * 4
        if (w <= 0 || h <= 0 || header !in 12..16) return null
        return RailPicture(raw, w, h, header)
    }

    override fun captureDashboard(captureId: Int, left: Int, top: Int, right: Int, bottom: Int) {
        captures[captureId]?.dashboard = if (right > left && bottom > top) android.graphics.Rect(left, top, right, bottom) else null
    }

    override fun captureView(captureId: Int, left: Int, top: Int, right: Int, bottom: Int, keyboardWidth: Int) {
        captures[captureId]?.let {
            it.view = app.cardroid.core.shell.View(left.toDouble(), top.toDouble(), right.toDouble(), bottom.toDouble())
            it.keyboardWidth = keyboardWidth
        }
    }

    override fun androidAutoLayout(): String = runCatching {
        val p = ProcessBuilder("dumpsys", "activity", "service", "com.google.android.projection.gearhead").redirectErrorStream(true).start()
        val lines = p.inputStream.bufferedReader().readLines()
        p.waitFor()
        listOfNotNull(lines.firstOrNull { "regionInfoMap:" in it }, lines.firstOrNull { "Focusable windows:" in it }).joinToString("\n")
    }.getOrDefault("")

    override fun androidAutoDashboard(): Boolean = runCatching { sfDisplayNamed("Dashboard") != null }.getOrDefault(false)

    override fun captureKeyboard(captureId: Int): IntArray = captures[captureId]?.keyboardSize?.copyOf() ?: IntArray(0)

    override fun hurryCapture(captureId: Int, forMs: Int) {
        captures[captureId]?.hurryUntilMs = SystemClock.uptimeMillis() + forMs
    }

    override fun captureInto(sourceId: Int, surface: Surface, width: Int, height: Int, intervalMs: Int): Int {
        val id = nextCapture++
        captures[id] = Capture(sourceId, surface, width, height, intervalMs.toLong()).also { it.start() }
        Log.i(TAG, "capture $id of display $sourceId: ${width}x$height")
        return id
    }

    /** Captures' ids, apart from Android's display ids. */
    private var nextCapture = CAPTURE_IDS

    override fun hidesSystemBars(pkg: String, displayId: Int): Boolean = runCatching {
        val p = ProcessBuilder("dumpsys", "window", pkg).redirectErrorStream(true).start()
        val out = p.inputStream.bufferedReader().readText()
        p.waitFor()
        app.cardroid.core.shell.hidesSystemBars(out, displayId)
    }.getOrDefault(false)

    /** Runs `am` with [args]; false (and the reason in the log) when Android refused. */
    private fun am(vararg args: String): Boolean = runCatching {
        val p = ProcessBuilder("am", *args).redirectErrorStream(true).start()
        val out = p.inputStream.bufferedReader().readText()
        // "Activity not started, intent has been delivered to currently running top-most
        // instance": the app's running task came to the display, which is what was asked.
        val ok = p.waitFor() == 0 && !out.contains("Error")
        if (!ok) Log.w(TAG, "am ${args.joinToString(" ")}: ${out.trim()}")
        ok
    }.getOrElse {
        Log.e(TAG, "am", it)
        false
    }

    override fun displayGroupOf(displayId: Int): Int = runCatching {
        val global = Class.forName("android.hardware.display.DisplayManagerGlobal")
        val instance = global.getMethod("getInstance").invoke(null)
        val info = global.getMethod("getDisplayInfo", Int::class.javaPrimitiveType).invoke(instance, displayId)
        info!!.javaClass.getField("displayGroupId").getInt(info)
    }.getOrDefault(-1)

    override fun findKey(): String? = runCatching {
        val cm = connectivity
        @Suppress("DEPRECATION")
        cm.allNetworks.asSequence().mapNotNull { n ->
            val caps = cm.getNetworkCapabilities(n)
            val lp = cm.getLinkProperties(n)
            // Every network, every time the helper looks: debug builds only (it filled the log).
            if (app.cardroid.BuildConfig.DEBUG) Log.d(TAG, "network ${n.networkHandle}: wifi=${caps?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)} iface=${lp?.interfaceName} dhcp=${lp?.dhcpServerAddress != null} defaultRoute=${lp?.routes?.any { it.isDefaultRoute && it.hasGateway() }}")
            if (caps == null || !caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) return@mapNotNull null
            if (lp == null) return@mapNotNull null
            // The key's network has no router: the key is its DHCP server.
            if (lp.routes.any { it.isDefaultRoute && it.hasGateway() }) return@mapNotNull null
            lp.dhcpServerAddress?.let { "${n.networkHandle} ${it.hostAddress}" }
        }.firstOrNull() ?: keyBesideAnotherWifi()
    }.onFailure { Log.w(TAG, "find key", it) }.getOrNull()

    /**
     * While the phone is also on another Wi-Fi (home, a parked car within its reach), Android
     * Auto's link to the key is a local-only network the list above leaves out: the full dump
     * still has it, with its handle and the key's address.
     */
    private fun keyBesideAnotherWifi(): String? {
        val p = ProcessBuilder("dumpsys", "connectivity").redirectErrorStream(true).start()
        val out = p.inputStream.bufferedReader().readText()
        p.waitFor()
        val key = app.cardroid.core.shell.keyNetworkOf(out) ?: return null
        Log.i(TAG, "the key's Wi-Fi is Android Auto's local link (beside another Wi-Fi)")
        return "${key.handle} ${key.address}"
    }

    override fun destroy() {
        displays.values.forEach { it.release() }
        displays.clear()
        fillers.keys.toList().forEach(::stopFilling)
        exitProcess(0)
    }

    private fun inject(event: InputEvent, displayId: Int) {
        InputEvent::class.java.getMethod("setDisplayId", Int::class.javaPrimitiveType).invoke(event, displayId)
        InputManager::class.java.getMethod("injectInputEvent", InputEvent::class.java, Int::class.javaPrimitiveType)
            .invoke(inputManager, event, INJECT_ASYNC)
    }

    private fun service(name: String, type: String): Any {
        val sm = Class.forName("android.os.ServiceManager")
        val binder = sm.getMethod("getService", String::class.java).invoke(null, name) as IBinder
        return Class.forName("$type\$Stub").getMethod("asInterface", IBinder::class.java).invoke(null, binder)!!
    }

    /** Android 14 moved these to `DisplayControl` in the system server's classpath. */
    private val displayControl: Class<*>? by lazy {
        runCatching {
            val factory = Class.forName("com.android.internal.os.ClassLoaderFactory")
            val create = factory.getDeclaredMethod(
                "createClassLoader", String::class.java, String::class.java, String::class.java,
                ClassLoader::class.java, Int::class.javaPrimitiveType, Boolean::class.javaPrimitiveType, String::class.java,
            )
            val loader = create.invoke(null, Os.getenv("SYSTEMSERVERCLASSPATH"), null, null, ClassLoader.getSystemClassLoader(), 0, true, null) as ClassLoader
            val cls = loader.loadClass("com.android.server.display.DisplayControl")
            Runtime::class.java.getDeclaredMethod("loadLibrary0", Class::class.java, String::class.java)
                .apply { isAccessible = true }
                .invoke(Runtime.getRuntime(), cls, "android_servers")
            cls
        }.onFailure { Log.e(TAG, "DisplayControl", it) }.getOrNull()
    }

    private fun physicalSource(method: String): Class<*>? {
        val sc = Class.forName("android.view.SurfaceControl")
        return if (runCatching { sc.getMethod(method) }.isSuccess) sc else displayControl
    }

    private fun physicalDisplayIds(): LongArray? = runCatching {
        physicalSource("getPhysicalDisplayIds")!!.getMethod("getPhysicalDisplayIds").invoke(null) as LongArray
    }.onFailure { Log.e(TAG, "display ids", it) }.getOrNull()

    private fun physicalDisplayToken(id: Long): IBinder? = runCatching {
        physicalSource("getPhysicalDisplayIds")!!.getMethod("getPhysicalDisplayToken", Long::class.javaPrimitiveType)
            .invoke(null, id) as IBinder
    }.onFailure { Log.e(TAG, "display token", it) }.getOrNull()

    private companion object {
        /** How often a map capture looks for Android Auto's keyboard. */
        const val KEYBOARD_LOOK_MS = 700L

        const val TAG = "cardroid-privileged"
        val PLAYING_STATES = setOf(
            android.media.session.PlaybackState.STATE_PLAYING,
            android.media.session.PlaybackState.STATE_BUFFERING,
            android.media.session.PlaybackState.STATE_FAST_FORWARDING,
            android.media.session.PlaybackState.STATE_REWINDING,
        )
        const val SHELL_PACKAGE = "com.android.shell"

        /** Beside the helper's log, where the shell may write. */
        const val FILLED_APPS = "/data/local/tmp/cardroid-filled-apps"

        /** Car Droid's own package: its launcher on the car is never restarted. */
        const val APP_PACKAGE = "app.cardroid"

        /** How long the installer has to show before the shell's request counts as refused. */
        const val INSTALLER_UP_MS = 1_500L

        /** How long after a move the app is restarted: once it shows on its new screen. */
        const val RESTART_AFTER_MOVE_MS = 700L

        /**
         * How long after the car's Back its app is kept from closing. Android holds a key up to 5 s
         * for a display whose window has no focus yet (another app just closed), then drops it.
         */
        const val KEEP_ON_BACK_MS = 6_000L

        /** A moved app not seen yet (the phone locked) is looked at again this often, this many times (2 minutes). */
        const val RESTART_WAIT_MS = 2_000L
        const val RESTART_WAIT_TRIES = 60
        /** The shell's companion association's device: a locally administered MAC of our own. */
        const val SHELL_ASSOCIATION_MAC = "02:00:00:aa:77:01"
        const val CAPTURE_IDS = 1_000_000
        const val FLAG_SUPPORTS_TOUCH = 1 shl 6
        const val FLAG_DESTROY_CONTENT_ON_REMOVAL = 1 shl 8
        const val FLAG_SHOULD_SHOW_SYSTEM_DECORATIONS = 1 shl 9
        const val FLAG_TRUSTED = 1 shl 10
        const val FLAG_OWN_DISPLAY_GROUP = 1 shl 11
        const val FLAG_ALWAYS_UNLOCKED = 1 shl 12
        const val FLAG_TOUCH_FEEDBACK_DISABLED = 1 shl 13
        const val FLAG_OWN_FOCUS = 1 shl 14
        const val POWER_MODE_OFF = 0
        const val POWER_MODE_NORMAL = 2
        const val DISPLAY_IME_POLICY_LOCAL = 0
        const val INJECT_ASYNC = 0
    }
}
