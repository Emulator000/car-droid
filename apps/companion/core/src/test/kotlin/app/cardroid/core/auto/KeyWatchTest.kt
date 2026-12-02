// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.auto

import app.cardroid.core.ui.Link
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class KeyWatchTest {
    @Test
    fun a_linked_key_is_here_at_once() {
        val w = KeyWatch()
        w.begin(0)
        w.link(Link.Connected, 10)
        assertEquals(KeyPresence.Here, w.presence(10))
    }

    @Test
    fun no_link_yet_is_unsure_until_it_settles() {
        // The helper may appear and the car app look as little as 20 ms before the key links.
        val w = KeyWatch()
        w.begin(0)
        assertEquals(KeyPresence.Unsure, w.presence(500))
        assertEquals(KeyPresence.Away, w.presence(KeyWatch.SETTLE_MS))
    }

    @Test
    fun a_new_start_of_the_key_service_waits_again() {
        val w = KeyWatch()
        w.begin(0)
        assertEquals(KeyPresence.Away, w.presence(5_000))
        w.begin(5_000)
        assertEquals(KeyPresence.Unsure, w.presence(5_100))
    }

    @Test
    fun looking_for_a_key_that_never_answers_means_away() {
        // A key paired once, another car: the service keeps looking on this Wi-Fi.
        val w = KeyWatch()
        w.begin(0)
        w.link(Link.Looking, 100)
        assertEquals(KeyPresence.Unsure, w.presence(3_000))
        assertEquals(KeyPresence.Away, w.presence(100 + KeyWatch.LOOKING_MS))
    }

    @Test
    fun a_key_that_goes_away_is_unsure_again_then_away() {
        val w = KeyWatch()
        w.begin(0)
        w.link(Link.Connected, 100)
        w.link(Link.Stopped, 1_000)
        assertEquals(KeyPresence.Unsure, w.presence(1_500))
        assertEquals(KeyPresence.Away, w.presence(1_000 + KeyWatch.SETTLE_MS))
    }

    @Test
    fun the_same_link_again_keeps_its_start() {
        val w = KeyWatch()
        w.begin(0)
        w.link(Link.Looking, 0)
        w.link(Link.Looking, 4_000)
        assertEquals(KeyPresence.Away, w.presence(KeyWatch.LOOKING_MS))
    }
}
