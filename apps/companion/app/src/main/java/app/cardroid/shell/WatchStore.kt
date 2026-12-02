// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import android.content.Context
import androidx.core.content.edit
import app.cardroid.core.shell.WatchSaved

/** The user's Watch panel on this phone: its order and the services taken out. */
class WatchStore(context: Context) {
    private val prefs = context.getSharedPreferences("watch", Context.MODE_PRIVATE)

    fun load() = WatchSaved(
        order = prefs.getString("order", "").orEmpty().split('\n').filter { it.isNotEmpty() },
        hidden = prefs.getStringSet("hidden", emptySet()).orEmpty().toSet(),
    )

    fun save(saved: WatchSaved) = prefs.edit {
        putString("order", saved.order.joinToString("\n"))
        putStringSet("hidden", saved.hidden)
    }
}
