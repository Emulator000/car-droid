// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import android.content.Context
import androidx.core.content.edit
import app.cardroid.core.shell.LauncherLayout
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * How the car launcher lays out its sections ([LauncherLayout]), chosen on the phone or on the
 * car: a launcher on show follows a change at once.
 */
object LauncherLayoutSetting {
    private const val PREFS = "car-shell"
    private const val KEY = "launcher-layout"

    @Volatile private var loaded = false
    private val current = MutableStateFlow(LauncherLayout.AUTO)

    fun state(context: Context): StateFlow<LauncherLayout> {
        if (!loaded) {
            current.value = LauncherLayout.of(context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY, null))
            loaded = true
        }
        return current.asStateFlow()
    }

    fun set(context: Context, layout: LauncherLayout) {
        loaded = true
        current.value = layout
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putString(KEY, layout.name) }
    }
}
