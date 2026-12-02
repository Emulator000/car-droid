// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import android.content.Context

/**
 * Where Android Auto keeps its rail on a car screen, as last read there: how high Car Droid's
 * rail lies at the bottom (0: on the side). The launcher starts with it at the next connection
 * instead of guessing from the screen's shape.
 */
object RailPlace {
    private const val PREFS = "car-shell"

    private fun key(width: Int, height: Int, dpi: Int) = "rail-bottom-${width}x$height@$dpi"

    fun remembered(context: Context, width: Int, height: Int, dpi: Int): Int? {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val key = key(width, height, dpi)
        return if (prefs.contains(key)) prefs.getInt(key, 0) else null
    }

    fun remember(context: Context, width: Int, height: Int, dpi: Int, bottomPx: Int) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val key = key(width, height, dpi)
        if (prefs.contains(key) && prefs.getInt(key, 0) == bottomPx) return
        prefs.edit().putInt(key, bottomPx).apply()
    }
}
