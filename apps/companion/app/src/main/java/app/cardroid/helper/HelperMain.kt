// SPDX-License-Identifier: GPL-3.0-or-later
// The system context and the content-provider call follow scrcpy's server
// (server/src/main/java/com/genymobile/scrcpy/Workarounds.java, wrappers/ActivityManager.java,
// wrappers/ContentProvider.java; tag v5.0.1, commit a60891a): Copyright (C) 2018 Genymobile,
// Copyright (C) 2018-2026 Romain Vimont, Licensed under the Apache License, Version 2.0.
package app.cardroid.helper

import android.annotation.SuppressLint
import android.content.AttributionSource
import android.content.Context
import android.content.pm.ApplicationInfo
import android.net.LocalServerSocket
import android.os.Binder
import android.os.Build
import android.os.Bundle
import android.os.IBinder
import android.os.Looper
import android.os.Process
import android.util.Log
import app.cardroid.privileged.PrivilegedService
import app.cardroid.privileged.ShellContext
import kotlin.concurrent.thread
import kotlin.system.exitProcess

/**
 * The app's helper: a program inside the app's APK run with the shell user's rights
 * (`CLASSPATH=<apk> app_process / app.cardroid.helper.HelperMain`), started over adb from
 * a PC or by the app itself through wireless debugging. It serves [PrivilegedService] to the
 * app: it hands the binder to the app's [HelperProvider], again whenever the app asks over the
 * abstract socket [SOCKET] (an app that restarted lost it).
 */
@SuppressLint("PrivateApi", "DiscouragedPrivateApi")
object HelperMain {
    const val SOCKET = "app.cardroid.helper"

    /** How long a hand-over of the interface to the app may hold up the next one. */
    private const val HAND_OVER_MS = 10_000L
    const val AUTHORITY = "app.cardroid.helper"
    const val METHOD = "binder"
    const val KEY_BINDER = "binder"
    private const val TAG = "cardroid-helper"
    private const val APP_PACKAGE = "app.cardroid"
    private const val ALLOW_MS = 15_000
    private const val APK_CHECK_MS = 3_000L

    /** The app's new APK once an update has installed it (up to 30 s), never the old one. */
    private fun newApk(old: String): String? {
        repeat(30) {
            val path = runCatching {
                val p = ProcessBuilder("pm", "path", APP_PACKAGE).redirectErrorStream(true).start()
                val out = p.inputStream.bufferedReader().readText()
                p.waitFor()
                out.lineSequence().firstOrNull { it.startsWith("package:") && it.endsWith("base.apk") }?.removePrefix("package:")?.trim()
            }.getOrNull()
            if (path != null && path != old && java.io.File(path).exists()) return path
            Thread.sleep(1_000)
        }
        return null
    }

    @JvmStatic
    fun main(args: Array<String>) {
        if (Process.myUid() != Process.SHELL_UID && Process.myUid() != Process.ROOT_UID) {
            System.err.println("the helper must run as the shell user (adb)")
            exitProcess(1)
        }
        // A failure on a side thread (a capture, a listener) is logged, never the helper's end: in the
        // car the app may not be able to start a new one (wireless debugging needs an ordinary Wi-Fi).
        Thread.setDefaultUncaughtExceptionHandler { t, e ->
            Log.e(TAG, "uncaught on ${t.name}: the helper goes on", e)
            if (t === Looper.getMainLooper()?.thread) exitProcess(1)
        }
        Looper.prepareMainLooper()
        val context = systemContext()
        val service = PrivilegedService(context)
        val appUid = runCatching { context.packageManager.getPackageUid(APP_PACKAGE, 0) }.getOrDefault(-1)
        // Lets the app switch wireless debugging back on after a restart (adb_wifi_enabled).
        runCatching { ProcessBuilder("pm", "grant", APP_PACKAGE, "android.permission.WRITE_SECURE_SETTINGS").start().waitFor() }
        // The car shell's status shows the mobile network's type (5G, 4G): only with this.
        runCatching { ProcessBuilder("pm", "grant", APP_PACKAGE, "android.permission.READ_PHONE_STATE").start().waitFor() }
        thread(name = "cardroid-helper-socket", isDaemon = true) {
            val server = runCatching { LocalServerSocket(SOCKET) }.getOrElse {
                Log.e(TAG, "another helper runs already", it)
                exitProcess(0)
            }
            // Before any app asks: what the last helper had no time to undo.
            service.resetLeftFilling()
            // Each hand-over runs on its own: one stuck with an app that was dying (its provider
            // never answering) kept every later request unanswered, and the restarted app without
            // a helper. A newer request goes ahead once the stuck one is HAND_OVER_MS old.
            var handingSince = 0L
            while (true) {
                val peer = runCatching { server.accept() }.getOrNull() ?: continue
                val uid = runCatching { peer.peerCredentials.uid }.getOrDefault(-1)
                runCatching { peer.close() }
                val now = android.os.SystemClock.uptimeMillis()
                if (uid != appUid || (handingSince != 0L && now - handingSince < HAND_OVER_MS)) continue
                handingSince = now
                thread(name = "cardroid-helper-hand", isDaemon = true) {
                    Log.i(TAG, "the app asks for the helper's interface")
                    sendBinder(service)
                    handingSince = 0L
                }
            }
        }
        // An update replaces the app's APK: this helper's code is then stale and the updated app
        // could not use it. With the shell's rights it starts its successor from the new APK itself
        // (no wireless debugging needed, so an update during a drive keeps the car working), then
        // ends.
        val apk = System.getenv("CLASSPATH")?.substringBefore(':')
        if (apk != null) {
            thread(name = "cardroid-helper-apk", isDaemon = true) {
                while (true) {
                    Thread.sleep(APK_CHECK_MS)
                    if (!java.io.File(apk).exists()) {
                        val next = newApk(apk)
                        if (next != null) {
                            Log.i(TAG, "the app was updated: starting the next helper from the new APK")
                            runCatching { ProcessBuilder("sh", "-c", app.cardroid.core.helper.helperShellCommand(next)).start().waitFor() }
                                .onFailure { Log.w(TAG, "could not start the next helper", it) }
                        }
                        Log.i(TAG, "the app was updated: this helper ends")
                        exitProcess(0)
                    }
                }
            }
        }
        sendBinder(service)
        Log.i(TAG, "helper running for $APP_PACKAGE (uid $appUid)")
        Looper.loop()
    }

    /**
     * Hands the service's binder to the app's provider. The app goes on Android's temporary
     * allowlist first (a few seconds, nothing permanent), so it may start its car display
     * service from the background when the binder arrives.
     */
    private fun sendBinder(binder: IBinder) {
        runCatching {
            ProcessBuilder("cmd", "deviceidle", "tempwhitelist", "-d", ALLOW_MS.toString(), APP_PACKAGE)
                .redirectErrorStream(true).start().waitFor()
        }.onFailure { Log.w(TAG, "temporary allowlist", it) }
        runCatching {
            val amClass = Class.forName("android.app.ActivityManager")
            val am = amClass.getMethod("getService").invoke(null)!!
            val token = Binder()
            val holder = am.javaClass.getMethod(
                "getContentProviderExternal", String::class.java, Int::class.javaPrimitiveType, IBinder::class.java, String::class.java,
            ).invoke(am, AUTHORITY, 0, token, null) ?: error("the app's provider is not available")
            val provider = holder.javaClass.getDeclaredField("provider").apply { isAccessible = true }.get(holder)!!
            val extras = Bundle().apply { putBinder(KEY_BINDER, binder) }
            val iface = Class.forName("android.content.IContentProvider")
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                val source = AttributionSource.Builder(Process.SHELL_UID).setPackageName(ShellContext.SHELL_PACKAGE).build()
                iface.getMethod("call", AttributionSource::class.java, String::class.java, String::class.java, String::class.java, Bundle::class.java)
                    .invoke(provider, source, AUTHORITY, METHOD, null, extras)
            } else {
                iface.getMethod("call", String::class.java, String::class.java, String::class.java, String::class.java, String::class.java, Bundle::class.java)
                    .invoke(provider, ShellContext.SHELL_PACKAGE, null, AUTHORITY, METHOD, null, extras)
            }
            am.javaClass.getMethod("removeContentProviderExternal", String::class.java, IBinder::class.java).invoke(am, AUTHORITY, token)
        }.onFailure { Log.w(TAG, "could not reach the app", it) }
    }

    /**
     * A system context in this plain `app_process` program, as scrcpy's server builds one
     * (Workarounds.java): an ActivityThread marked as the system's, with the configuration
     * controller Android 12+ needs (Samsung reads it while looking up displays).
     *
     * Lint judges these fields by the app's target SDK, but this code never runs in the app: it
     * runs in the helper, an `app_process` program with the shell user's rights, which Android's
     * non-SDK interface restriction does not cover (scrcpy's server does the same).
     */
    @SuppressLint("BlockedPrivateApi", "SoonBlockedPrivateApi")
    private fun systemContext(): Context {
        val at = Class.forName("android.app.ActivityThread")
        val thread = at.getDeclaredConstructor().apply { isAccessible = true }.newInstance()
        at.getDeclaredField("sCurrentActivityThread").apply { isAccessible = true }.set(null, thread)
        at.getDeclaredField("mSystemThread").apply { isAccessible = true }.setBoolean(thread, true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            runCatching {
                val controller = Class.forName("android.app.ConfigurationController")
                    .getDeclaredConstructor(Class.forName("android.app.ActivityThreadInternal"))
                    .apply { isAccessible = true }
                    .newInstance(thread)
                at.getDeclaredField("mConfigurationController").apply { isAccessible = true }.set(thread, controller)
            }.onFailure { Log.w(TAG, "configuration controller", it) }
        }
        runCatching {
            val bindData = Class.forName("android.app.ActivityThread\$AppBindData")
            val data = bindData.getDeclaredConstructor().apply { isAccessible = true }.newInstance()
            bindData.getDeclaredField("appInfo").apply { isAccessible = true }
                .set(data, ApplicationInfo().apply { packageName = ShellContext.SHELL_PACKAGE })
            at.getDeclaredField("mBoundApplication").apply { isAccessible = true }.set(thread, data)
        }.onFailure { Log.w(TAG, "app info", it) }
        return at.getDeclaredMethod("getSystemContext").invoke(thread) as Context
    }
}
