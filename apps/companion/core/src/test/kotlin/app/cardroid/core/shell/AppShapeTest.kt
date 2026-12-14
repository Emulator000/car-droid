// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class AppShapeTest {
    @Test
    fun an_app_fills_its_place_on_the_car() {
        assertTrue(fillsItsPlace(wanted = true, game = false, desktop = false))
    }

    @Test
    fun turned_off_every_app_keeps_its_own_shape() {
        assertFalse(fillsItsPlace(wanted = false, game = false, desktop = false))
    }

    @Test
    fun games_and_the_phones_desktop_keep_their_own_shape() {
        assertFalse(fillsItsPlace(wanted = true, game = true, desktop = false))
        assertFalse(fillsItsPlace(wanted = true, game = false, desktop = true))
    }

    @Test
    fun a_display_that_ignores_shapes_itself_needs_nothing_of_the_app() {
        for (sdk in 31..37) assertEquals(emptyList<Long>(), shapeChanges(sdk, displayIgnoresShapes = true, knowsAnyToUser = true))
    }

    @Test
    fun android_15_takes_the_change_that_leaves_the_phones_own_screen_alone() {
        assertEquals(listOf(ANY_ORIENTATION_TO_USER), shapeChanges(35, displayIgnoresShapes = false, knowsAnyToUser = true))
        // Android 16 without the display's own way, and the last updates of Android 14, too.
        assertEquals(listOf(ANY_ORIENTATION_TO_USER), shapeChanges(36, displayIgnoresShapes = false, knowsAnyToUser = true))
        assertEquals(listOf(ANY_ORIENTATION_TO_USER), shapeChanges(34, displayIgnoresShapes = false, knowsAnyToUser = true))
    }

    @Test
    fun android_14_takes_the_older_changes() {
        assertEquals(
            listOf(ANY_ORIENTATION, UNDEFINED_ORIENTATION_TO_NOSENSOR, FORCE_RESIZE),
            shapeChanges(34, displayIgnoresShapes = false, knowsAnyToUser = false),
        )
    }

    @Test
    fun before_android_14_there_is_no_way() {
        for (sdk in 31..33) assertEquals(emptyList<Long>(), shapeChanges(sdk, displayIgnoresShapes = false, knowsAnyToUser = false))
    }
}
