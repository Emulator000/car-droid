// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.ui

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class PhoneScreenHiddenTest {
    @Test
    fun the_phone_screen_leaves_the_recent_apps_only_while_car_droid_is_on_the_car() {
        // Off the car (setup, nothing connected): listed as any app.
        assertEquals(false, phoneScreenHidden(Status()))
        assertEquals(false, phoneScreenHidden(Status(running = true, link = Link.Looking)))
        // Inside Android Auto, or with a key connected: out of the list.
        assertEquals(true, phoneScreenHidden(Status(insideAndroidAutoNow = true)))
        assertEquals(true, phoneScreenHidden(Status(running = true, link = Link.Connected)))
        // The user's choice of Android Auto alone is not being there.
        assertEquals(false, phoneScreenHidden(Status(insideAndroidAuto = true)))
    }
}
