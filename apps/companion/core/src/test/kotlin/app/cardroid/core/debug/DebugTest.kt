// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.debug

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class DebugTest {
    @Test
    fun ten_quick_taps_on_the_version_turn_the_debug_page_on() {
        val t = TapSwitch(on = false)
        repeat(9) { assertFalse(t.tap(nowMs = it * 200L)) }
        assertTrue(t.tap(nowMs = 1_800), "the tenth tap switches")
        assertTrue(t.on)
    }

    @Test
    fun ten_more_quick_taps_turn_it_off_again() {
        val t = TapSwitch(on = true)
        repeat(9) { assertFalse(t.tap(nowMs = it * 200L)) }
        assertTrue(t.tap(nowMs = 1_800))
        assertFalse(t.on)
        // And on again: every ten quick taps switch.
        repeat(9) { t.tap(nowMs = 10_000L + it * 200) }
        assertTrue(t.tap(nowMs = 10_000L + 9 * 200))
        assertTrue(t.on)
    }

    @Test
    fun slow_taps_start_over() {
        val t = TapSwitch(on = false)
        repeat(9) { t.tap(nowMs = it * 200L) }
        // A pause longer than a quick series: counting starts again from this tap.
        val again = 1_600 + TapSwitch.PAUSE_MS + 1
        assertFalse(t.tap(nowMs = again))
        repeat(8) { assertFalse(t.tap(nowMs = again + (it + 1) * 200)) }
        assertTrue(t.tap(nowMs = again + 9 * 200))
        assertTrue(t.on)
    }

    @Test
    fun taps_left_say_how_far_the_user_is() {
        val t = TapSwitch(on = false)
        assertEquals(10, t.left)
        repeat(7) { t.tap(nowMs = it * 100L) }
        assertEquals(3, t.left)
        repeat(3) { t.tap(nowMs = 700L + it * 100) }
        assertEquals(10, t.left, "a new series starts after the switch")
    }

    @Test
    fun the_log_keeps_its_last_lines() {
        val log = LogRing(capacity = 3)
        log.addLine("one")
        log.add("two\nthree\nfour\n")
        assertEquals(listOf("two", "three", "four"), log.lines())
        assertEquals("two\nthree\nfour\n", log.text())
        log.clear()
        assertTrue(log.lines().isEmpty())
    }

    @Test
    fun a_line_cut_between_two_pieces_is_put_back_together() {
        // The key's log comes in pieces cut at line ends, but a piece may end mid-line.
        val log = LogRing(capacity = 10)
        log.add("first li")
        log.add("ne\nsecond line\n")
        assertEquals(listOf("first line", "second line"), log.lines())
    }
}
