// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class LauncherLayoutTest {
    @Test
    fun automatic_puts_the_halves_side_by_side_where_the_launcher_is_wide_enough() {
        // Inside Android Auto at 1280x720: 711 dp, less the 64 dp rail and 16 dp of padding.
        assertTrue(sideBySide(LauncherLayout.AUTO, 631))
        // Inside Android Auto at 800x480, and in Android Auto's own split: one column.
        assertFalse(sideBySide(LauncherLayout.AUTO, 587))
        assertFalse(sideBySide(LauncherLayout.AUTO, 420))
        // A key's full screen.
        assertTrue(sideBySide(LauncherLayout.AUTO, 1496))
    }

    @Test
    fun a_choice_holds_whatever_the_width() {
        assertTrue(sideBySide(LauncherLayout.SIDE_BY_SIDE, 420))
        assertFalse(sideBySide(LauncherLayout.ONE_COLUMN, 1496))
    }

    @Test
    fun a_stored_name_reads_back_and_anything_else_is_automatic() {
        for (l in LauncherLayout.entries) assertEquals(l, LauncherLayout.of(l.name))
        assertEquals(LauncherLayout.AUTO, LauncherLayout.of(null))
        assertEquals(LauncherLayout.AUTO, LauncherLayout.of("GRID"))
    }
}
