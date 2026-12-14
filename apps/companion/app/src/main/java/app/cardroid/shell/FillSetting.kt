// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import android.content.Context
import androidx.core.content.edit

/**
 * Whether apps made for an upright phone only fill their place on the car (on by default), or stay
 * upright in the middle of it ([app.cardroid.core.shell.fillsItsPlace]). An app takes it as it opens.
 */
object FillSetting {
    private const val PREFS = "car-shell"
    private const val KEY = "apps-fill-their-place"

    fun on(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY, true)

    fun set(context: Context, on: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putBoolean(KEY, on) }
    }
}
