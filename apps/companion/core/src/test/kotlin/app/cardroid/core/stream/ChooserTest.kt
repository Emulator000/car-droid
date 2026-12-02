// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.stream

import app.cardroid.core.side.ControlCode
import app.cardroid.core.side.Mode
import app.cardroid.core.side.SessionEvent
import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.StreamOffer
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

/**
 * The choice on the car when the key welcomes the app: Android Auto or Car Droid, drawn by the
 * app full screen (to the car only pictures in Android Auto's stream, as the key relays it).
 */
class ChooserTest {
    private val offer = StreamOffer(800, 480, 30, 170, 66, 31, 8000, 48000, 2)

    private fun status(mode: Mode, allowed: Boolean = true) =
        SessionEvent.StatusIn(SideMsg.Status(mode, mirrorAllowed = allowed, driving = !allowed, night = false))

    private fun welcomed(c: StreamController, nowMs: Long): List<Command> =
        c.onSession(SessionEvent.Welcomed(offer), nowMs) + c.onSession(status(Mode.Normal), nowMs)

    private fun chooses(out: List<Command>) =
        Command.ShowChooser in out && Command.Send(SideMsg.Control(ControlCode.StartMirror)) in out

    private fun ready() = StreamController().also { it.onPrivileged(true) }

    @Test
    fun the_key_welcoming_the_app_offers_the_choice() {
        assertTrue(chooses(welcomed(ready(), 1_000)))
    }

    @Test
    fun no_choice_while_the_car_moves() {
        val c = ready()
        val out = c.onSession(SessionEvent.Welcomed(offer), 1_000) + c.onSession(status(Mode.Normal, allowed = false), 1_000)
        assertFalse(Command.ShowChooser in out)
        // The chance passed for this connection: parking later opens nothing by itself.
        assertFalse(Command.ShowChooser in c.onSession(status(Mode.Normal), 5_000))
    }

    @Test
    fun no_choice_inside_android_auto_or_without_the_helper() {
        val inside = ready().also { it.onInsideAndroidAuto(true) }
        assertFalse(Command.ShowChooser in welcomed(inside, 1_000))
        assertFalse(Command.ShowChooser in welcomed(StreamController(), 1_000))
    }

    @Test
    fun a_short_drop_brings_no_second_choice() {
        val c = ready()
        assertTrue(chooses(welcomed(c, 1_000)))
        c.onSession(SessionEvent.Lost, 30_000)
        assertFalse(Command.ShowChooser in welcomed(c, 40_000))
        c.onSession(SessionEvent.Lost, 60_000)
        // A new car session, minutes later: the choice again.
        assertTrue(chooses(welcomed(c, 1_000 + CHOOSER_GAP_MS)))
    }

    @Test
    fun the_choice_waits_ten_seconds() {
        assertTrue(CHOOSER_TIMEOUT_MS == 10_000L)
    }
}
