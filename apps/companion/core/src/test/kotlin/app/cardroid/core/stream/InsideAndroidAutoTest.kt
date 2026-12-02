// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.stream

import app.cardroid.core.display.DisplaySpec
import app.cardroid.core.display.EncoderSpec
import app.cardroid.core.side.ControlCode
import app.cardroid.core.side.Mode
import app.cardroid.core.side.SessionEvent
import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.StreamOffer
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

/**
 * The user's choice to see Car Droid inside Android Auto even with a Car Droid key in the car,
 * and the car shell inside Android Auto holding the key path's display back while it lives.
 */
class InsideAndroidAutoTest {
    private val offer = StreamOffer(1280, 720, 30, 232, 66, 31, 4000, 48000, 2)
    private val create = Command.CreateDisplay(DisplaySpec.from(offer), EncoderSpec.from(offer))
    private val stopMirror = Command.Send(SideMsg.Control(ControlCode.StopMirror))
    private val startMirror = Command.Send(SideMsg.Control(ControlCode.StartMirror))

    private fun status(mode: Mode) =
        SessionEvent.StatusIn(SideMsg.Status(mode, mirrorAllowed = mode != Mode.PausedDriving, driving = mode == Mode.PausedDriving, night = false))

    private fun welcomedInside(): StreamController = StreamController().also {
        it.onInsideAndroidAuto(true)
        it.onPrivileged(true)
        it.onSession(SessionEvent.Welcomed(offer))
    }

    @Test
    fun inside_android_auto_the_key_path_builds_no_car_display() {
        val c = StreamController()
        c.onInsideAndroidAuto(true)
        c.onPrivileged(true)
        assertTrue(create !in c.onSession(SessionEvent.Welcomed(offer)))
    }

    @Test
    fun choosing_it_sends_the_car_back_and_releases_the_display() {
        val c = StreamController()
        c.onPrivileged(true)
        c.onSession(SessionEvent.Welcomed(offer))
        c.onSession(status(Mode.Mirror))
        val out = c.onInsideAndroidAuto(true)
        assertTrue(stopMirror in out)
        assertTrue(Command.ReleaseDisplay in out)
    }

    @Test
    fun choosing_full_screen_again_builds_the_display() {
        val c = welcomedInside()
        val out = c.onInsideAndroidAuto(false)
        assertTrue(create in out)
        assertTrue(Command.StartLauncher in out)
    }

    @Test
    fun the_same_choice_again_changes_nothing() {
        assertEquals(emptyList<Command>(), welcomedInside().onInsideAndroidAuto(true))
    }

    @Test
    fun a_full_screen_the_key_starts_goes_back_to_android_auto() {
        // "Car Droid" picked on the key's own screen: nothing would stream, the car would go black.
        assertTrue(stopMirror in welcomedInside().onSession(status(Mode.Mirror)))
    }

    @Test
    fun the_phones_show_on_car_does_nothing() {
        assertEquals(emptyList<Command>(), welcomedInside().onUserStart())
    }

    @Test
    fun a_mirror_cut_by_a_restart_does_not_resume() {
        val c = StreamController()
        c.resumeMirrorOnWelcome(nowMs = 5_000)
        c.onInsideAndroidAuto(true)
        c.onPrivileged(true)
        assertTrue(startMirror !in c.onSession(SessionEvent.Welcomed(offer), nowMs = 6_000))
    }

    @Test
    fun the_shell_inside_android_auto_holds_the_display_back_until_it_ends() {
        // Two car shells in one process bring the app down.
        val c = StreamController()
        c.onAutoShell(true)
        c.onPrivileged(true)
        assertTrue(create !in c.onSession(SessionEvent.Welcomed(offer)))
        assertEquals(listOf(create, Command.StartLauncher), c.onAutoShell(false))
    }

    @Test
    fun the_shell_inside_android_auto_takes_over_a_display_left_by_a_key_gone() {
        // A key unplugged leaves its display for a quick return: the car app inside Android Auto
        // (wired, no key) must not wait on it, showing "Starting…" forever.
        val c = StreamController()
        c.onPrivileged(true)
        c.onSession(SessionEvent.Welcomed(offer))
        c.onSession(SessionEvent.Lost)
        assertTrue(Command.ReleaseDisplay in c.onAutoShell(true))
        // And builds none while that shell lives, even when the key comes back.
        assertTrue(create !in c.onSession(SessionEvent.Welcomed(offer)))
    }
}
