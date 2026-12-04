// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import android.content.Context
import androidx.core.content.edit

/**
 * The split size the user dragged its divider to ([app.cardroid.core.shell.ShellPolicy.savedShare]),
 * kept for the next drives; none until the first drag, when splits start at Android Auto's sizes.
 */
object SplitSetting {
    private const val PREFS = "car-shell"
    private const val KEY = "split-share"

    fun load(context: Context): Float? =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getFloat(KEY, -1f).takeIf { it in 0f..1f }

    fun save(context: Context, share: Float?) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit {
            if (share == null) remove(KEY) else putFloat(KEY, share)
        }
    }
}
