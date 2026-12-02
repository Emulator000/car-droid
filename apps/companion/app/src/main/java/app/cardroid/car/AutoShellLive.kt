// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.car

import java.util.concurrent.CopyOnWriteArrayList

/**
 * Whether the car shell inside Android Auto lives in this process. One car shell per process:
 * while it lives the key path builds no car display (StreamController.onAutoShell); two shells
 * at once bring the app down.
 */
object AutoShellLive {
    @Volatile var live = false
        private set

    private val listeners = CopyOnWriteArrayList<(Boolean) -> Unit>()

    fun set(on: Boolean) {
        if (on == live) return
        live = on
        // The phone's screen says Car Droid is on the car, inside Android Auto.
        app.cardroid.stream.CarStatusBoard.update { it.copy(insideAndroidAutoNow = on) }
        listeners.forEach { it(on) }
    }

    fun listen(l: (Boolean) -> Unit) {
        listeners += l
    }

    fun unlisten(l: (Boolean) -> Unit) {
        listeners -= l
    }
}
