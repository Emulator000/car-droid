// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.auto

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class AutoScreenStateTest {
    @Test
    fun a_key_of_ours_means_full_screen_instead() {
        // A flashed key shows Car Droid full screen: no second, smaller copy inside Android Auto.
        assertEquals(AutoScreenState.KeyFullScreen, autoScreenState(insideWithKey = false, keyDisplay = false, helperRunning = true, key = KeyPresence.Here, touchscreen = true))
        assertEquals(AutoScreenState.KeyFullScreen, autoScreenState(insideWithKey = false, keyDisplay = false, helperRunning = false, key = KeyPresence.Here, touchscreen = false))
    }

    @Test
    fun a_car_without_touch_gets_a_message() {
        assertEquals(AutoScreenState.NoTouchscreen, autoScreenState(insideWithKey = false, keyDisplay = false, helperRunning = true, key = KeyPresence.Away, touchscreen = false))
    }

    @Test
    fun no_helper_means_a_message() {
        assertEquals(AutoScreenState.NeedsHelper, autoScreenState(insideWithKey = false, keyDisplay = false, helperRunning = false, key = KeyPresence.Away, touchscreen = true))
        assertEquals(AutoScreenState.NeedsHelper, autoScreenState(insideWithKey = false, keyDisplay = false, helperRunning = false, key = KeyPresence.Unsure, touchscreen = true))
    }

    @Test
    fun a_key_not_settled_yet_means_waiting_not_a_second_shell() {
        assertEquals(AutoScreenState.Waiting, autoScreenState(insideWithKey = false, keyDisplay = false, helperRunning = true, key = KeyPresence.Unsure, touchscreen = true))
    }

    @Test
    fun otherwise_the_shell() {
        assertEquals(AutoScreenState.ShowShell, autoScreenState(insideWithKey = false, keyDisplay = false, helperRunning = true, key = KeyPresence.Away, touchscreen = true))
    }

    @Test
    fun the_users_choice_shows_it_inside_android_auto_with_a_key_too() {
        assertEquals(AutoScreenState.ShowShell, autoScreenState(insideWithKey = true, keyDisplay = false, helperRunning = true, key = KeyPresence.Here, touchscreen = true))
        // No key path display will come then: no need to wait for the key.
        assertEquals(AutoScreenState.ShowShell, autoScreenState(insideWithKey = true, keyDisplay = false, helperRunning = true, key = KeyPresence.Unsure, touchscreen = true))
    }

    @Test
    fun the_key_paths_display_still_there_means_waiting() {
        // One car shell per process: the key path's goes first.
        assertEquals(AutoScreenState.Waiting, autoScreenState(insideWithKey = true, keyDisplay = true, helperRunning = true, key = KeyPresence.Here, touchscreen = true))
        assertEquals(AutoScreenState.Waiting, autoScreenState(insideWithKey = false, keyDisplay = true, helperRunning = true, key = KeyPresence.Away, touchscreen = true))
    }
}
