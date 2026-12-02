// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import android.content.Context
import androidx.core.content.edit

/** The apps last opened on the car, most recent first, for the launcher's first row. */
object Recent {
    private const val PREFS = "car-shell"
    private const val KEY = "recent"
    private const val KEEP = 8

    fun get(context: Context): List<String> =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY, null)?.split(',')?.filter { it.isNotEmpty() } ?: emptyList()

    fun remove(context: Context, pkg: String) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putString(KEY, get(context).filter { it != pkg }.joinToString(",")) }
    }

    fun clear(context: Context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { remove(KEY) }
    }

    fun add(context: Context, pkg: String) {
        val list = (listOf(pkg) + get(context).filter { it != pkg }).take(KEEP)
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putString(KEY, list.joinToString(",")) }
    }
}
