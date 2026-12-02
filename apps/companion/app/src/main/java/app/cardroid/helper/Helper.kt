// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.helper

import android.net.LocalSocket
import android.net.LocalSocketAddress
import android.os.IBinder
import app.cardroid.ICarDisplay
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread

/** The app's side of the helper: its interface once it handed it over, and who wants to know. */
object Helper {
    @Volatile var service: ICarDisplay? = null
        private set
    private val listeners = CopyOnWriteArrayList<(ICarDisplay?) -> Unit>()

    fun listen(l: (ICarDisplay?) -> Unit) {
        listeners += l
        l(service)
    }

    fun unlisten(l: (ICarDisplay?) -> Unit) {
        listeners -= l
    }

    internal fun attach(s: ICarDisplay, binder: IBinder) {
        runCatching { binder.linkToDeath({ detach() }, 0) }.onFailure { return detach() }
        service = s
        listeners.forEach { it(s) }
    }

    private fun detach() {
        service = null
        listeners.forEach { it(null) }
    }

    /** Asks a running helper to hand its interface over again (the app restarted). */
    fun request() {
        if (service != null) return
        thread(name = "cardroid-helper-ask", isDaemon = true) {
            runCatching {
                LocalSocket().use { it.connect(LocalSocketAddress(HelperMain.SOCKET, LocalSocketAddress.Namespace.ABSTRACT)) }
            }
        }
    }
}
