// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.side

import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/** HMAC-SHA256 of the key's challenge [nonce], keyed with the pairing [token]. */
fun authMac(token: ByteArray, nonce: ByteArray): ByteArray =
    Mac.getInstance("HmacSHA256").run {
        init(SecretKeySpec(token, "HmacSHA256"))
        doFinal(nonce)
    }
