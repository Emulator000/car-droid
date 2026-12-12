// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class OwnFullscreenTest {
    private val music = "com.example.music"
    private val full = OwnFullscreen()

    @Test
    fun an_app_that_hides_the_bars_takes_the_whole_screen() {
        assertTrue(full.takes(1, hidden = true))
        assertFalse(full.takes(1, hidden = false))
    }

    @Test
    fun left_with_back_it_stays_left_while_the_app_still_hides_the_bars() {
        full.left(1)
        repeat(5) { assertFalse(full.takes(1, hidden = true)) }
        // Another app's full screen is its own matter.
        assertTrue(full.takes(2, hidden = true))
    }

    @Test
    fun once_the_app_showed_the_bars_its_next_full_screen_counts_again() {
        full.left(1)
        assertFalse(full.takes(1, hidden = false))
        assertTrue(full.takes(1, hidden = true))
    }

    @Test
    fun back_reaches_an_app_in_full_screen_until_it_once_closed_the_app() {
        assertTrue(full.backReaches(1, music, full = true))
        full.left(1)
        assertTrue(full.closedOnBack(1, music))
        assertEquals(setOf(music), full.closers)
        full.gone(1)
        // Opened again (another slot): its full screen is left without the app hearing of Back.
        assertFalse(full.backReaches(3, music, full = true))
        full.left(3)
        assertFalse(full.backReaches(3, music, full = false))
        // Out of its own full screen Back is the app's again.
        full.takes(3, hidden = false)
        assertTrue(full.backReaches(3, music, full = false))
    }

    @Test
    fun an_app_closed_from_its_first_screen_is_not_remembered() {
        assertTrue(full.backReaches(1, music, full = false))
        assertFalse(full.closedOnBack(1, music))
        // A player left with one Back, the app closed with the next: the player minds Back.
        assertTrue(full.backReaches(1, music, full = true))
        full.left(1)
        full.takes(1, hidden = false)
        assertTrue(full.backReaches(1, music, full = false))
        assertFalse(full.closedOnBack(1, music))
        assertEquals(emptySet<String>(), full.closers)
    }

    @Test
    fun remembered_apps_hold_from_the_start_and_are_new_only_once() {
        val later = OwnFullscreen(setOf(music))
        assertFalse(later.backReaches(1, music, full = true))
        assertTrue(later.backReaches(2, "com.example.video", full = true))
        assertFalse(later.closedOnBack(1, music))
    }

    @Test
    fun a_closed_app_leaves_nothing_behind_for_the_next_in_its_place() {
        full.left(1)
        full.gone(1)
        assertTrue(full.takes(1, hidden = true))
    }
}
