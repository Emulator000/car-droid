// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid

import android.app.ActivityManager
import android.content.Context
import app.cardroid.core.ui.phoneScreenHidden
import app.cardroid.debug.AppLog
import app.cardroid.debug.DebugActivity
import app.cardroid.stream.CarStatusBoard
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/**
 * Car Droid's phone screen in the phone's recent apps: out of them while Car Droid is on the car
 * ([phoneScreenHidden]), back once it is not. The car's own screen never is (its manifest).
 */
object PhoneRecents {
    private const val TAG = "cardroid-recents"
    private val phoneScreens = setOf(MainActivity::class.java.name, DebugActivity::class.java.name)

    /** Follows Car Droid's place for the process's life. */
    fun follow(context: Context) {
        val app = context.applicationContext
        MainScope().launch {
            CarStatusBoard.state.map(::phoneScreenHidden).distinctUntilChanged().collect { apply(app, it) }
        }
    }

    /** As Car Droid's place says now: for a phone screen opened while on the car. */
    fun applyNow(context: Context) = apply(context, phoneScreenHidden(CarStatusBoard.state.value))

    private fun apply(context: Context, hidden: Boolean) {
        val tasks = runCatching { context.getSystemService(ActivityManager::class.java).appTasks }.getOrDefault(emptyList())
        for (task in tasks) runCatching {
            if (task.taskInfo?.baseActivity?.className in phoneScreens) task.setExcludeFromRecents(hidden)
        }.onFailure { AppLog.w(TAG, "recent apps", it) }
        AppLog.i(TAG) { if (hidden) "on the car: the phone screen leaves the recent apps" else "off the car: the phone screen is in the recent apps" }
    }
}
