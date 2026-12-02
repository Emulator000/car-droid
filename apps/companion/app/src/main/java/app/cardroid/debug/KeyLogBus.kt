// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.debug

import android.util.Log
import app.cardroid.core.debug.LogRing
import java.util.concurrent.CopyOnWriteArrayList

/**
 * The key's log for the debug page: whether the page follows it (the car display service then
 * asks the key, again after every reconnect) and the lines that came (its black box first).
 */
object KeyLogBus {
    @Volatile
    var wanted = false
        private set

    val ring = LogRing(capacity = 5_000)
    private val wantedListeners = CopyOnWriteArrayList<(Boolean) -> Unit>()
    private val textListeners = CopyOnWriteArrayList<() -> Unit>()

    fun want(on: Boolean) {
        if (on == wanted) return
        wanted = on
        wantedListeners.forEach { it(on) }
    }

    fun text(text: String) {
        ring.add(text)
        // With debug logging on, the key's lines also reach the phone's log (for a PC on adb).
        if (AppLog.on) text.lineSequence().filter { it.isNotEmpty() }.forEach { Log.i(TAG, it) }
        textListeners.forEach { it() }
    }

    private const val TAG = "cardroid-key-log"

    fun listenWanted(l: (Boolean) -> Unit) {
        wantedListeners += l
    }

    fun unlistenWanted(l: (Boolean) -> Unit) {
        wantedListeners -= l
    }

    fun listenText(l: () -> Unit) {
        textListeners += l
    }

    fun unlistenText(l: () -> Unit) {
        textListeners -= l
    }
}
