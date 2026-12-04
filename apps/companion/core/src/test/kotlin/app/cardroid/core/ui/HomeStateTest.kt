// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.ui

import app.cardroid.core.side.Mode
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class HomeStateTest {
    private val ready = Status(running = true, helper = true, link = Link.Connected, where = "the key on this Wi-Fi", mode = Mode.Normal)

    @Test
    fun without_the_helper_setup_comes_first() {
        val h = homeOf(Status(helper = false), nowMs = 0)
        assertEquals(Phase.Setup, h.phase)
        assertEquals(Action.SetUp, h.primary)
    }

    @Test
    fun stopped_offers_to_turn_on() {
        val h = homeOf(Status(helper = true), nowMs = 0)
        assertEquals(Phase.Off, h.phase)
        assertEquals(Action.TurnOn, h.primary)
        assertFalse(h.busy)
    }

    @Test
    fun connecting_to_a_key_spins_and_offers_to_turn_off() {
        for (link in listOf(Link.Connecting, Link.Pairing)) {
            val h = homeOf(ready.copy(link = link, mode = null), nowMs = 0)
            assertTrue(h.busy, "$link")
            assertEquals(Action.TurnOff, h.primary, "$link")
        }
    }

    @Test
    fun no_key_in_reach_is_ready_for_android_auto_not_a_search() {
        // Car Droid works in any car with Android Auto (USB or wireless); a key is optional, so no
        // key around is calm: ready, no spinner, not "looking for the key".
        val h = homeOf(ready.copy(link = Link.Looking, mode = null, where = null), nowMs = 0)
        assertEquals(Phase.Looking, h.phase)
        assertFalse(h.busy)
        assertEquals(Words(Line.ReadyForCar), h.title)
        assertEquals(Action.TurnOff, h.primary)
    }

    @Test
    fun inside_android_auto_now_is_on_the_car() {
        val h = homeOf(ready.copy(link = Link.Looking, mode = null, insideAndroidAutoNow = true), nowMs = 0)
        assertEquals(Phase.OnCar, h.phase)
        assertEquals(Action.TurnOff, h.primary)
    }

    @Test
    fun connected_offers_the_car_and_mirroring_offers_android_auto_back() {
        assertEquals(Action.ShowOnCar, homeOf(ready, 0).primary)
        assertEquals(Phase.Ready, homeOf(ready, 0).phase)
        val on = homeOf(ready.copy(mode = Mode.Mirror), 0)
        assertEquals(Phase.OnCar, on.phase)
        assertEquals(Action.BackToAndroidAuto, on.primary)
        assertEquals(Phase.Paused, homeOf(ready.copy(mode = Mode.PausedDriving), 0).phase)
    }

    @Test
    fun a_request_spins_until_the_key_answers_then_times_out() {
        val asked = ready.copy(pending = Pending(Action.ShowOnCar, sinceMs = 1_000))
        val waiting = homeOf(asked, nowMs = 3_000)
        assertTrue(waiting.busy)
        assertEquals(Action.ShowOnCar, waiting.primary)
        assertNull(waiting.problem)
        val late = homeOf(asked, nowMs = 1_000 + PENDING_TIMEOUT_MS)
        assertFalse(late.busy)
        assertEquals(Words(Line.KeyDidNotSwitch), late.problem)
        // Done when the key reports the mirror.
        assertFalse(homeOf(asked.copy(mode = Mode.Mirror), nowMs = 3_000).busy)
    }

    @Test
    fun a_refusal_is_a_problem_with_try_again() {
        val h = homeOf(ready.copy(link = Link.Refused, problem = "The key refused the app: bad token", mode = null), 0)
        assertEquals(Phase.Problem, h.phase)
        assertEquals(Action.TryAgain, h.primary)
        assertEquals(Words(Line.Said, "The key refused the app: bad token"), h.problem)
    }

    @Test
    fun calm_details_stay_details() {
        val h = homeOf(ready.copy(link = Link.Looking, detail = "no route to host", mode = null), 0)
        assertEquals("no route to host", h.detail)
        assertNull(h.problem)
    }

    @Test
    fun during_setup_the_guide_speaks_not_the_service() {
        // The service reports why it cannot find the key without the helper: the setup guide
        // already says what to do, so the header shows no error of its own.
        val h = homeOf(Status(running = true, helper = false, problem = "the helper is not running, so the key's Wi-Fi cannot be found", detail = "looking"), 0)
        assertEquals(Phase.Setup, h.phase)
        assertNull(h.problem)
        assertNull(h.detail)
    }

    @Test
    fun inside_android_auto_by_choice_offers_no_full_screen() {
        // The user chose Car Droid inside Android Auto even with the key: the car opens it there.
        val h = homeOf(ready.copy(insideAndroidAuto = true), 0)
        assertEquals(Phase.Ready, h.phase)
        assertEquals(Action.TurnOff, h.primary)
        assertEquals(null, h.secondary)
    }

    @Test
    fun where_the_key_is_fills_the_ready_line() {
        val h = homeOf(ready, 0)
        assertEquals(Words(Line.Ready), h.title)
        assertEquals(Words(Line.ConnectedShowOnCar, "the key on this Wi-Fi"), h.subtitle)
        // Unknown: the app says "the key".
        assertEquals(Words(Line.ConnectedOpenInside, null), homeOf(ready.copy(where = null, insideAndroidAuto = true), 0).subtitle)
    }
}
