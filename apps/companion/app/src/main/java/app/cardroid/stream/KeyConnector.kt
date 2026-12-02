// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.stream

import android.net.Network
import app.cardroid.ICarDisplay
import app.cardroid.core.Pairing
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket

/** Opens the side-channel connection: to the host of an agent on a PC, or to the key on its Wi-Fi. */
object KeyConnector {
    private const val PORT = 5289
    private const val TIMEOUT_MS = 3_000

    /** Where [open] would connect, in words for the user. */
    fun where(pairing: Pairing?): String = pairing?.host?.let { "the agent at $it" } ?: "the key on this Wi-Fi"

    /**
     * The open socket. An agent on a PC is reached directly (through `adb reverse`); the key's
     * Wi-Fi is a local-only network Android Auto opened, which the app is not handed: the
     * helper finds it and its DHCP server (the key), and the socket is bound to it.
     */
    fun open(pairing: Pairing?, helper: ICarDisplay?): Socket {
        val port = pairing?.port ?: PORT
        val socket: Socket
        val target: InetSocketAddress
        val host = pairing?.host
        if (host != null) {
            socket = Socket()
            target = InetSocketAddress(host, port)
        } else {
            helper ?: throw NotNearby("Car Droid's helper is not running yet.")
            val found = helper.findKey() ?: throw NotNearby("No Car Droid key in reach (a key is optional).")
            val (handle, address) = found.split(' ', limit = 2)
            socket = Network.fromNetworkHandle(handle.toLong()).socketFactory.createSocket()
            target = InetSocketAddress(address, port)
        }
        try {
            socket.connect(target, TIMEOUT_MS)
        } catch (e: IOException) {
            socket.close()
            val hint = if (e.message?.contains("ECONNABORTED") == true) {
                " (Android blocked it: allow the app to find devices on the local network)"
            } else {
                ""
            }
            throw IOException("cannot reach ${where(pairing)} (port $port): ${e.message}$hint", e)
        }
        socket.tcpNoDelay = true
        return socket
    }
}

/** Nothing to reach yet (no key's Wi-Fi, no helper): a normal wait, never an error. */
class NotNearby(message: String) : IOException(message)
