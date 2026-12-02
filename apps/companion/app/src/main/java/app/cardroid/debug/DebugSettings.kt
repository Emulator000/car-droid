// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.debug

import android.content.Context

/** The debug page's settings: unlocked (ten taps on the version, ten more to lock), and debug logging. */
object DebugSettings {
    private const val PREFS = "debug"
    private const val UNLOCKED = "unlocked"
    private const val LOGGING = "logging"

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun unlocked(context: Context) = prefs(context).getBoolean(UNLOCKED, false)

    fun unlock(context: Context) = prefs(context).edit().putBoolean(UNLOCKED, true).apply()

    fun lock(context: Context) = prefs(context).edit().putBoolean(UNLOCKED, false).apply()

    fun logging(context: Context) = prefs(context).getBoolean(LOGGING, false)

    fun setLogging(context: Context, on: Boolean) = prefs(context).edit().putBoolean(LOGGING, on).apply()
}
