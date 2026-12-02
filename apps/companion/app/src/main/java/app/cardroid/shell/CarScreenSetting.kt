// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import android.content.Context

/**
 * Whether the launcher shows Android Auto's navigation map inside itself (on by default: the key
 * then keeps Android Auto drawing in the background). Off, the navigation tile switches the car to
 * Android Auto. Needs a key image that keeps Android Auto drawing (KeepAndroidAuto).
 */
object CarScreenSetting {
    private const val PREFS = "car-shell"
    private const val KEY = "android-auto-map-in-launcher"

    fun inLauncher(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY, true)

    fun set(context: Context, on: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean(KEY, on).apply()
    }
}
