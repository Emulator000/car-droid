// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.setup

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class SetupGuideTest {
    private val everything = SetupFacts(
        termsAccepted = true,
        notifications = true,
        localNetwork = true,
        developerOptions = true,
        wirelessPaired = true,
        helper = true,
        keyPaired = true,
        androidAutoTile = true,
        accountsVisited = true,
    )

    private fun state(g: Guide, step: Step) = g.steps.first { it.step == step }.state

    @Test
    fun a_fresh_phone_starts_with_the_terms() {
        val g = guideOf(SetupFacts(localNetwork = false))
        assertEquals(Step.Terms, g.next)
        assertEquals(StepState.Next, state(g, Step.Terms))
        assertEquals(StepState.Later, state(g, Step.Notifications))
        assertFalse(g.complete)
    }

    @Test
    fun only_the_first_open_required_step_is_next() {
        val g = guideOf(SetupFacts(termsAccepted = true, notifications = true, localNetwork = true, developerOptions = false, wirelessPaired = false))
        assertEquals(Step.DeveloperOptions, g.next)
        assertEquals(StepState.Done, state(g, Step.Notifications))
        assertEquals(StepState.Next, state(g, Step.DeveloperOptions))
        assertEquals(StepState.Later, state(g, Step.WirelessDebugging))
        // Without a key the way to the car is Car Droid among Android Auto's apps: required, later.
        assertEquals(StepState.Optional, state(g, Step.Key))
        assertEquals(StepState.Later, state(g, Step.AndroidAutoTile))
        assertEquals(1, g.steps.count { it.state == StepState.Next })
    }

    @Test
    fun local_network_is_not_asked_before_android_17() {
        val g = guideOf(everything.copy(localNetwork = null))
        assertEquals(StepState.NotNeeded, state(g, Step.LocalNetwork))
        assertTrue(g.complete)
        // With a key paired the way to the car is done and nothing else is required for it.
        assertEquals(5, g.requiredTotal)
        assertEquals(6, guideOf(everything).requiredTotal)
    }

    @Test
    fun optional_steps_never_block_completion() {
        // With a Car Droid key the Android Auto step is optional (the key gives the full screen).
        val g = guideOf(everything.copy(androidAutoTile = false, accountsVisited = false))
        assertTrue(g.complete)
        assertNull(g.next)
        assertEquals(StepState.Optional, state(g, Step.AndroidAutoTile))
        assertEquals(StepState.Optional, state(g, Step.Accounts))
        assertEquals(0, g.requiredLeft)
    }

    @Test
    fun a_helper_started_from_a_pc_still_asks_for_wireless_debugging() {
        // Started over USB it runs now, but only wireless debugging brings it back after a reboot.
        val g = guideOf(everything.copy(wirelessPaired = false, helper = true))
        assertEquals(Step.WirelessDebugging, g.next)
        assertEquals(StepState.Done, state(g, Step.Helper))
    }

    @Test
    fun counts_what_is_left() {
        val g = guideOf(SetupFacts(termsAccepted = true, notifications = true, localNetwork = true))
        assertEquals(7, g.requiredTotal)
        assertEquals(4, g.requiredLeft)
        assertEquals(Step.DeveloperOptions, g.next)
    }

    @Test
    fun steps_keep_their_order() {
        assertEquals(Step.entries.toList(), guideOf(everything).steps.map { it.step })
    }

    @Test
    fun one_way_to_the_car_is_enough_and_the_key_is_never_required() {
        // Any car with Android Auto (USB or wireless): Car Droid among its apps completes the setup.
        val noKey = guideOf(everything.copy(keyPaired = false))
        assertTrue(noKey.complete)
        assertEquals(StepState.Optional, state(noKey, Step.Key))
        // A Car Droid key alone completes it too.
        assertTrue(guideOf(everything.copy(androidAutoTile = false)).complete)
        // Neither: Car Droid among Android Auto's apps is what the guide asks for.
        assertEquals(Step.AndroidAutoTile, guideOf(everything.copy(keyPaired = false, androidAutoTile = false)).next)
    }
}

class SetupGuideWifiTest {
    private val upToPairing = SetupFacts(termsAccepted = true, notifications = true, localNetwork = true, developerOptions = true)

    @Test
    fun pairing_waits_for_an_ordinary_wifi() {
        // On the key's Wi-Fi (no internet) or with no Wi-Fi, Android greys out wireless debugging.
        val g = guideOf(upToPairing.copy(ordinaryWifi = false))
        assertEquals(Step.WirelessDebugging, g.next)
        assertTrue(g.needsOrdinaryWifi)
        assertFalse(guideOf(upToPairing.copy(ordinaryWifi = true)).needsOrdinaryWifi)
    }

    @Test
    fun starting_the_helper_also_waits_for_it() {
        val g = guideOf(upToPairing.copy(wirelessPaired = true, ordinaryWifi = false))
        assertEquals(Step.Helper, g.next)
        assertTrue(g.needsOrdinaryWifi)
    }

    @Test
    fun the_way_to_the_car_does_not() {
        val g = guideOf(upToPairing.copy(wirelessPaired = true, helper = true, ordinaryWifi = false))
        assertEquals(Step.AndroidAutoTile, g.next)
        assertFalse(g.needsOrdinaryWifi)
    }

}
