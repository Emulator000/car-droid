// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core

import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.assertThrows

class PairingTest {
    private val token = ByteArray(32) { it.toByte() }

    @Test
    fun parses_the_agents_vectors() {
        val key = parsePairing(String(Vectors["pairing_uri_key"], Charsets.UTF_8))
        assertNull(key.host)
        assertEquals(5289, key.port)
        assertArrayEquals(token, key.token)
        val withHost = parsePairing(String(Vectors["pairing_uri_desk"], Charsets.UTF_8))
        assertEquals("127.0.0.1", withHost.host)
        assertEquals(Pairing("127.0.0.1", 5289, token), withHost)
    }

    @Test
    fun reads_the_links_of_keys_flashed_before_the_rename() {
        val legacy = String(Vectors["pairing_uri_key"], Charsets.UTF_8).replaceFirst("cardroid://", "aatv://")
        assertEquals(parsePairing(String(Vectors["pairing_uri_key"], Charsets.UTF_8)), parsePairing(legacy))
    }

    @Test
    fun refuses_what_the_agent_refuses() {
        val bad = listOf(
            "https://pair?v=1&port=5289&token=AAEC",
            "cardroid://pair?v=2&port=5289&token=AAEC",
            "cardroid://pair?port=5289&token=AAEC",
            "cardroid://pair?v=1&port=5289&token=",
            "cardroid://pair?v=1&port=5289",
            "cardroid://pair?v=1&port=5289&token=!!",
            "cardroid://pair?v=1&port=0&token=AAEC",
            "cardroid://pair?v=1&port=70000&token=AAEC",
            "cardroid://pair?v=1&token=AAEC",
            "cardroid://pair?v=1&port=5289&token=AAEC&host=",
        )
        for (uri in bad) assertThrows<IllegalArgumentException>(uri) { parsePairing(uri) }
    }
}
