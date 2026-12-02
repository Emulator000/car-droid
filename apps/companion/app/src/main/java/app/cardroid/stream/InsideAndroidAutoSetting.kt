// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.stream

import android.content.Context

/**
 * The user's choice: Car Droid inside Android Auto (its map area, Android Auto's frame around it)
 * even when the car has a Car Droid key, instead of the key's full screen. Off by default.
 */
object InsideAndroidAutoSetting {
    private const val PREFS = "car-display"
    private const val KEY = "inside-android-auto"

    fun on(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY, false)

    fun set(context: Context, on: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean(KEY, on).apply()
    }
}
