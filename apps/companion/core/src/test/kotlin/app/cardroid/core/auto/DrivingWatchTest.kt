// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.auto

import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class DrivingWatchTest {
    @Test
    fun no_speed_is_moving() {
        // A car that reports no speed (or a refused permission) never shows the picture alone.
        assertTrue(DrivingWatch().moving(nowMs = 0))
    }

    @Test
    fun moving_at_once_from_1_4_m_s() {
        val w = DrivingWatch()
        w.speed(0f, 0)
        w.speed(0f, 3_000)
        assertFalse(w.moving(3_000))
        w.speed(1.4f, 3_100)
        assertTrue(w.moving(3_100))
    }

    @Test
    fun stopped_only_after_3_s_below_0_5_m_s() {
        val w = DrivingWatch()
        w.speed(10f, 0)
        w.speed(0.4f, 1_000)
        assertTrue(w.moving(3_900))
        w.speed(0.4f, 4_000)
        assertFalse(w.moving(4_000))
    }

    @Test
    fun a_stale_reading_is_unknown_and_unknown_is_moving() {
        val w = DrivingWatch()
        w.speed(0f, 0)
        w.speed(0f, 3_000)
        assertTrue(w.moving(8_100))
    }

    @Test
    fun passenger_mode_alone_shows_the_picture_while_moving() {
        assertTrue(picturePaused(moving = true, passengerMode = false))
        assertFalse(picturePaused(moving = true, passengerMode = true))
        assertFalse(picturePaused(moving = false, passengerMode = false))
    }
}
