// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.stream

import android.content.Context

/**
 * Performance mode (opt-in, battery no object): the car picture at the car's own frame rate and
 * bitrate (60 fps, 8 Mbit/s on a typical car) instead of 30 fps and 5 Mbit/s, and Android Auto's
 * map captured as fast as the phone can.
 */
object PerformanceSetting {
    private const val PREFS = "car-display"
    private const val KEY = "performance"

    fun on(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY, false)

    fun set(context: Context, on: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean(KEY, on).apply()
    }
}
