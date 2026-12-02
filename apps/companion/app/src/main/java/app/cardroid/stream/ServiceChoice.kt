// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.stream

import app.cardroid.debug.AppLog
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.content.edit

/**
 * Whether the user wants the car display service running: on until they turn it off (the
 * button or the notification), on again when they start it. It starts by itself whenever it
 * may (after an update, at boot, when the helper comes up) unless they turned it off.
 */
object ServiceChoice {
    private const val PREFS = "service"
    private const val ON = "on"

    fun isOn(context: Context): Boolean = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(ON, true)

    fun set(context: Context, on: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putBoolean(ON, on) }
    }

    /** Starts the service if the user wants it; Android may refuse a start from the background. */
    fun startIfWanted(context: Context, why: String) {
        if (!isOn(context)) return
        runCatching { CarDisplayService.start(context) }
            .onSuccess { AppLog.i(TAG) { "car display service started ($why)" } }
            .onFailure { AppLog.w(TAG, "car display service could not start ($why)", it) }
    }

    private const val TAG = "cardroid-car-display"
}

/** After the phone boots or the app is updated, the service comes back by itself. */
class AutoStartReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            Intent.ACTION_BOOT_COMPLETED -> ServiceChoice.startIfWanted(context, intent.action!!)
            Intent.ACTION_MY_PACKAGE_REPLACED -> {
                ServiceChoice.startIfWanted(context, intent.action!!)
                // An update that did not come through Google Play drops Car Droid from Android Auto.
                app.cardroid.setup.AndroidAutoListing.checkOnce(context)
            }
        }
    }
}
