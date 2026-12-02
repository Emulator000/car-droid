// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core

import java.util.Base64

/**
 * What the app needs to reach one key: the link `cardroid-key pairing-qr` shows as a QR code,
 * `cardroid://pair?v=1&port=<port>&token=<base64url>[&host=<host>]` (the agent's
 * `cardroid_keyagent::pairing`). Without [host] the key is the gateway of the phone's Wi-Fi.
 */
class Pairing(val host: String?, val port: Int, val token: ByteArray) {
    override fun equals(other: Any?) =
        other is Pairing && host == other.host && port == other.port && token.contentEquals(other.token)

    override fun hashCode() = ((host?.hashCode() ?: 0) * 31 + port) * 31 + token.contentHashCode()

    /** Never shows the token. */
    override fun toString() = "Pairing(host=${host ?: "Wi-Fi gateway"}, port=$port)"
}

private const val PREFIX = "cardroid://pair?"

/** The same link from keys flashed before the project was named Car Droid. */
private const val LEGACY_PREFIX = "aatv://pair?"

/** Reads a pairing link; unknown parameters are ignored, as the agent does. */
fun parsePairing(uri: String): Pairing {
    val prefix = listOf(PREFIX, LEGACY_PREFIX).firstOrNull { uri.startsWith(it) }
    require(prefix != null) { "This is not a Car Droid pairing code." }
    val params = uri.removePrefix(prefix).split('&').associate { p ->
        p.substringBefore('=') to p.substringAfter('=', "")
    }
    require(params["v"] == "1") { "This pairing code is from another version of the key's software." }
    val token = params["token"]?.takeIf { it.isNotEmpty() }?.let {
        runCatching { Base64.getUrlDecoder().decode(it) }.getOrNull()
    }
    require(token != null && token.isNotEmpty()) { "The pairing code carries no valid token." }
    val port = params["port"]?.toIntOrNull()
    require(port != null && port in 1..65535) { "The pairing code carries no valid port." }
    val host = params["host"]
    require(host == null || host.isNotEmpty()) { "The pairing code's address is empty." }
    return Pairing(host, port, token)
}
