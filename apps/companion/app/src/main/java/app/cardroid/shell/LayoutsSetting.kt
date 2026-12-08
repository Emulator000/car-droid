// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import android.content.Context
import android.content.pm.PackageManager
import androidx.core.content.edit
import app.cardroid.R
import app.cardroid.core.shell.SavedLayout
import app.cardroid.core.shell.decodeLayouts
import app.cardroid.core.shell.encodeLayouts
import app.cardroid.core.shell.startLayout
import app.cardroid.core.shell.withLayout
import app.cardroid.core.shell.withoutLayout
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * The split screens the user saved in the launcher ([SavedLayout]), and the one Car Droid opens
 * when it starts on the car (none: the launcher). Changed on the phone or on the car, both follow.
 */
object LayoutsSetting {
    private const val PREFS = "car-shell"
    private const val LAYOUTS = "layouts"
    private const val START = "start-layout"

    @Volatile private var loaded = false
    private val layouts = MutableStateFlow<List<SavedLayout>>(emptyList())
    private val start = MutableStateFlow<String?>(null)

    private fun load(context: Context) {
        if (loaded) return
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        layouts.value = decodeLayouts(prefs.getString(LAYOUTS, null))
        start.value = prefs.getString(START, null)
        loaded = true
    }

    fun layouts(context: Context): StateFlow<List<SavedLayout>> {
        load(context)
        return layouts.asStateFlow()
    }

    /** The id of the layout to open at start, null for the launcher. */
    fun start(context: Context): StateFlow<String?> {
        load(context)
        return start.asStateFlow()
    }

    /** The layout to open when Car Droid starts on the car, if one is chosen and still saved. */
    fun startLayout(context: Context): SavedLayout? {
        load(context)
        return startLayout(layouts.value, start.value)
    }

    fun save(context: Context, layout: SavedLayout) = store(context, withLayout(layouts(context).value, layout), start.value)

    /** Removed, it no longer opens at start either. */
    fun remove(context: Context, id: String) =
        store(context, withoutLayout(layouts(context).value, id), start.value.takeIf { it != id })

    fun setStart(context: Context, id: String?) = store(context, layouts(context).value, id)

    private fun store(context: Context, list: List<SavedLayout>, startId: String?) {
        layouts.value = list
        start.value = startId
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit {
            putString(LAYOUTS, encodeLayouts(list))
            if (startId == null) remove(START) else putString(START, startId)
        }
    }

    /** An app of a layout by name, as the user knows it: an app's label, a service's name, Desktop. */
    fun appLabel(context: Context, name: String): String = when {
        name == CarShell.DESKTOP -> context.getString(R.string.car_desktop)
        name.startsWith("site:") -> name.removePrefix("site:")
        else -> {
            val pkg = name.removePrefix(CarShell.CAR_SCREEN)
            val pm = context.packageManager
            try {
                pm.getApplicationLabel(pm.getApplicationInfo(pkg, 0)).toString()
            } catch (_: PackageManager.NameNotFoundException) {
                pkg
            }
        }
    }

    /** A layout as the user knows it: its two apps, the driver's first. */
    fun label(context: Context, layout: SavedLayout): String =
        context.getString(R.string.car_layout_pair, appLabel(context, layout.driver), appLabel(context, layout.other))
}
