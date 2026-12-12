// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.stream

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import app.cardroid.shell.ShellBus

/**
 * Test rounds from a PC: `adb shell am broadcast -n app.cardroid/.stream.DevControlReceiver
 * -a app.cardroid.dev.MIRROR` (or `.dev.BACK_TO_ANDROID_AUTO`) does what the phone's
 * buttons do; `.dev.OPEN --es pkg <package>` opens an app on the car as its launcher tile does,
 * and `.dev.SPLIT`, `.dev.FLOAT`, `.dev.HOME`, `.dev.BACK` press the sidebar's buttons. Only the shell user
 * can send them (the receiver needs DUMP, which apps do not get).
 */
class DevControlReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        // Android refuses a foreground service start from the background (the screen off):
        // said in the log, not a crash of the app.
        runCatching { handle(context, intent) }.onFailure { android.util.Log.w("cardroid-dev", "dev ${intent.action}", it) }
    }

    private fun handle(context: Context, intent: Intent) {
        when (intent.action) {
            MIRROR -> CarDisplayService.start(context, CarDisplayService.ACTION_MIRROR)
            BACK_TO_ANDROID_AUTO -> CarDisplayService.start(context, CarDisplayService.ACTION_BACK_TO_ANDROID_AUTO)
            OPEN -> {
                val pkg = intent.getStringExtra("pkg") ?: return
                val launch = context.packageManager.getLaunchIntentForPackage(pkg)?.component ?: return
                ShellBus.actions?.open(pkg, launch.className)
            }
            SPLIT -> ShellBus.actions?.toggleSplit()
            FLOAT -> ShellBus.actions?.toggleFloat()
            HOME -> ShellBus.actions?.home()
            BACK -> ShellBus.actions?.back()
            FULLSCREEN -> ShellBus.actions?.fullscreenFromSidebar()
            PERFORMANCE -> {
                PerformanceSetting.set(context, intent.getBooleanExtra("on", false))
                CarDisplayService.start(context, CarDisplayService.ACTION_PERFORMANCE)
            }
            INSIDE_ANDROID_AUTO -> {
                InsideAndroidAutoSetting.set(context, intent.getBooleanExtra("on", false))
                CarDisplayService.start(context, CarDisplayService.ACTION_INSIDE_ANDROID_AUTO)
            }
            ANDROID_AUTO_MAP -> {
                app.cardroid.shell.CarScreenSetting.set(context, intent.getBooleanExtra("on", false))
                CarDisplayService.start(context, CarDisplayService.ACTION_ANDROID_AUTO_MAP)
            }
            PAIR -> app.cardroid.adb.WirelessHelper.beginPairing(context)
            PAIR_CODE -> intent.getStringExtra("code")?.let { app.cardroid.adb.WirelessHelper.pairWith(context, it) }
            START_HELPER -> app.cardroid.adb.WirelessHelper.start(context)
            // Staging and release builds keep no routine log unless asked (the debug page's switch).
            DEBUG_LOG -> app.cardroid.debug.AppLog.set(context, intent.getBooleanExtra("on", true))
            // The key's log into the app's (with DEBUG_LOG on, readable in logcat as cardroid-key-log).
            KEY_LOG -> app.cardroid.debug.KeyLogBus.want(intent.getBooleanExtra("on", true))
            ANDROID_AUTO_TAP -> {
                val x = intent.getIntExtra("x", 0)
                val y = intent.getIntExtra("y", 0)
                ShellBus.actions?.androidAutoTap(x, y, intent.getIntExtra("tox", x), intent.getIntExtra("toy", y))
            }
            ANDROID_AUTO_WIDTH -> ShellBus.actions?.androidAutoWidth(intent.getIntExtra("right", 1280))
        }
    }

    private companion object {
        const val MIRROR = "app.cardroid.dev.MIRROR"
        const val BACK_TO_ANDROID_AUTO = "app.cardroid.dev.BACK_TO_ANDROID_AUTO"
        const val OPEN = "app.cardroid.dev.OPEN"
        const val SPLIT = "app.cardroid.dev.SPLIT"
        const val FLOAT = "app.cardroid.dev.FLOAT"
        const val HOME = "app.cardroid.dev.HOME"
        const val BACK = "app.cardroid.dev.BACK"
        const val FULLSCREEN = "app.cardroid.dev.FULLSCREEN"
        const val ANDROID_AUTO_MAP = "app.cardroid.dev.ANDROID_AUTO_MAP"
        const val PERFORMANCE = "app.cardroid.dev.PERFORMANCE"
        const val INSIDE_ANDROID_AUTO = "app.cardroid.dev.INSIDE_ANDROID_AUTO"
        const val PAIR = "app.cardroid.dev.PAIR"
        const val PAIR_CODE = "app.cardroid.dev.PAIR_CODE"
        const val START_HELPER = "app.cardroid.dev.START_HELPER"
        const val DEBUG_LOG = "app.cardroid.dev.DEBUG_LOG"
        const val KEY_LOG = "app.cardroid.dev.KEY_LOG"
        const val ANDROID_AUTO_TAP = "app.cardroid.dev.ANDROID_AUTO_TAP"
        const val ANDROID_AUTO_WIDTH = "app.cardroid.dev.ANDROID_AUTO_WIDTH"
    }
}
