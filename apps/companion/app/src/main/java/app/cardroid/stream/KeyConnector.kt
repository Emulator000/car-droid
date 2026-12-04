// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.stream

import android.content.Context
import android.net.Network
import app.cardroid.ICarDisplay
import app.cardroid.R
import app.cardroid.core.Pairing
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket

/** Opens the side-channel connection: to the host of an agent on a PC, or to the key on its Wi-Fi. */
object KeyConnector {
    private const val PORT = 5289
    private const val TIMEOUT_MS = 3_000

    /** Where [open] would connect, in words for the user. */
    fun where(context: Context, pairing: Pairing?): String =
        pairing?.host?.let { context.getString(R.string.car_where_agent, it) } ?: context.getString(R.string.car_where_key)

    /**
     * The open socket. An agent on a PC is reached directly (through `adb reverse`); the key's
     * Wi-Fi is a local-only network Android Auto opened, which the app is not handed: the
     * helper finds it and its DHCP server (the key), and the socket is bound to it.
     */
    fun open(context: Context, pairing: Pairing?, helper: ICarDisplay?): Socket {
        val port = pairing?.port ?: PORT
        val socket: Socket
        val target: InetSocketAddress
        val host = pairing?.host
        if (host != null) {
            socket = Socket()
            target = InetSocketAddress(host, port)
        } else {
            helper ?: throw NotNearby(context.getString(R.string.car_not_nearby_helper))
            val found = helper.findKey() ?: throw NotNearby(context.getString(R.string.car_not_nearby_no_key))
            val (handle, address) = found.split(' ', limit = 2)
            socket = Network.fromNetworkHandle(handle.toLong()).socketFactory.createSocket()
            target = InetSocketAddress(address, port)
        }
        try {
            socket.connect(target, TIMEOUT_MS)
        } catch (e: IOException) {
            socket.close()
            // Shown on the phone's screen; the system's reason stays as the system gave it.
            val text = if (e.message?.contains("ECONNABORTED") == true) R.string.car_cannot_reach_blocked else R.string.car_cannot_reach
            throw IOException(context.getString(text, where(context, pairing), port, e.message), e)
        }
        socket.tcpNoDelay = true
        return socket
    }
}

/** Nothing to reach yet (no key's Wi-Fi, no helper): a normal wait, never an error. */
class NotNearby(message: String) : IOException(message)
