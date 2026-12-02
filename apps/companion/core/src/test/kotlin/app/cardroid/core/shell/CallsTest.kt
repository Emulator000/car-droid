// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

class CallsTest {
    private val samsung = "com.samsung.android.dialer/.DialtactsActivity"
    private val google = "com.google.android.dialer/.extensions.GoogleDialtactsActivity"

    @Test
    fun the_default_dialer_shows_its_call_history() {
        // Another app answering the same request comes first in Android's list: the dialer wins.
        val target = callsTarget(listOf(google, samsung), defaultDialer = "com.samsung.android.dialer", dialerLauncher = null)
        assertEquals(CallsTarget.History(samsung), target)
    }

    @Test
    fun a_default_dialer_without_the_history_request_opens_itself() {
        val target = callsTarget(listOf(google), defaultDialer = "org.example.dialer", dialerLauncher = "org.example.dialer/.Main")
        assertEquals(CallsTarget.Dialer("org.example.dialer/.Main"), target)
    }

    @Test
    fun without_a_default_dialer_any_app_showing_the_history_does() {
        assertEquals(CallsTarget.History(google), callsTarget(listOf(google, samsung), defaultDialer = null, dialerLauncher = null))
    }

    @Test
    fun a_phone_without_a_dialer_has_nothing_to_open() {
        assertNull(callsTarget(emptyList(), defaultDialer = null, dialerLauncher = null))
        assertNull(callsTarget(emptyList(), defaultDialer = "org.example.dialer", dialerLauncher = null))
    }
}
