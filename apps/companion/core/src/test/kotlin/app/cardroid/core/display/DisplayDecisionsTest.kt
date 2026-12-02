// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.display

import app.cardroid.core.side.Mode
import app.cardroid.core.side.Pointer
import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.StreamOffer
import app.cardroid.core.side.TouchKind
import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class DisplayDecisionsTest {
    private val offer = StreamOffer(1280, 720, 30, 232, 66, 31, 4000, 48000, 2)

    @Test
    fun density_keeps_600_dp_on_the_short_side() {
        assertEquals(DisplaySpec(1280, 720, 192), DisplaySpec.from(offer))
        assertEquals(160, DisplaySpec.from(offer.copy(density = 160)).densityDpi)
        assertEquals(DisplaySpec(1920, 1080, 288), DisplaySpec.from(offer.copy(width = 1920, height = 1080, density = 320)))
    }

    @Test
    fun a_different_offer_needs_a_new_display() {
        assertTrue(needsNewDisplay(null, offer))
        assertFalse(needsNewDisplay(offer, offer.copy()))
        assertTrue(needsNewDisplay(offer, offer.copy(width = 1920, height = 1080)))
        assertTrue(needsNewDisplay(offer, offer.copy(fps = 60)))
        assertTrue(needsNewDisplay(offer, offer.copy(levelIdc = 40)))
        assertFalse(needsNewDisplay(offer, offer.copy(audioSampleRate = 44100)))
    }

    @Test
    fun profiles_and_levels_map_to_mediacodec() {
        fun pl(p: Int, l: Int) = EncoderSpec.from(offer.copy(profileIdc = p, levelIdc = l)).let { it.profile to it.level }
        assertEquals(1 to 0x200, pl(66, 31))
        assertEquals(8 to 0x2000, pl(100, 42))
        assertEquals(2 to 0x800, pl(77, 40))
        assertEquals(1 to 0x200, pl(0, 0))
        val e = EncoderSpec.from(offer)
        assertEquals(EncoderSpec(1280, 720, 30, 4_000_000, 1, 0x200, 60, 500_000), e)
    }

    @Test
    fun performance_mode_takes_the_cars_full_frame_rate() {
        // Opt-in, battery no object: the car's own frame rate, at the bitrate Android Auto itself
        // sends a screen of that size (here above the key's ceiling, so the ceiling).
        val e = EncoderSpec.from(offer.copy(fps = 60, maxBitrateKbps = 8000), performance = true)
        assertEquals(60, e.fps)
        assertEquals(8_000_000, e.bitrateBps)
        // 1280x720 at 30 fps: Android Auto's 2556 kbit/s for 800x480 at 30, scaled by 2.4.
        assertEquals(6_134_000, EncoderSpec.from(offer.copy(maxBitrateKbps = 8000), performance = true).bitrateBps)
    }

    @Test
    fun full_screen_follows_the_cars_frame_rate_within_5_mbit() {
        // The key passes Car Droid's frames into Android Auto's stream at the rate the car asked
        // Android Auto for: 60 where the car offers it, else 30. Android Auto's own
        // video pauses meanwhile, so the key's Wi-Fi has room; the bitrate stays within 5 Mbit/s.
        val e = EncoderSpec.from(offer.copy(fps = 60, maxBitrateKbps = 8000))
        assertEquals(60, e.fps)
        assertEquals(5_000_000, e.bitrateBps)
        assertEquals(30, EncoderSpec.from(offer.copy(fps = 30, maxBitrateKbps = 8000)).fps)
        assertEquals(24, EncoderSpec.from(offer.copy(fps = 24, maxBitrateKbps = 3000)).fps)
        assertEquals(3_000_000, EncoderSpec.from(offer.copy(fps = 24, maxBitrateKbps = 3000)).bitrateBps)
    }

    @Test
    fun a_small_car_screen_gets_a_bitrate_its_size_needs() {
        // An 800x480 head unit at 30 fps behind a car USB hub can carry Android Auto's own
        // 2.56 Mbit/s and still stall under 5-8 Mbit/s: the budget follows the pixels.
        val small = offer.copy(width = 800, height = 480, fps = 30, maxBitrateKbps = 8000)
        // 5 Mbit/s is 1280x720 at 30 fps; 800x480 has 5/12 of its pixels.
        assertEquals(2_083_000, EncoderSpec.from(small).bitrateBps)
        // Performance mode: Android Auto's own bitrate for that screen, never the key's ceiling.
        assertEquals(2_556_000, EncoderSpec.from(small, performance = true).bitrateBps)
        assertEquals(30, EncoderSpec.from(small, performance = true).fps)
    }

    @Test
    fun the_encoder_holds_a_constant_rate_so_its_keyframes_stay_small() {
        // A strict head unit may go to its own home screen 1-2 s after such a picture shows. A
        // variable rate lets Car Droid's keyframes reach 135-185 KB, where Android Auto's own
        // stay near 80 KB: a constant rate holds the keyframes down too.
        assertEquals(EncoderSpec.BITRATE_MODE_CBR, EncoderSpec.from(offer).bitrateMode)
        assertEquals(EncoderSpec.BITRATE_MODE_CBR, EncoderSpec.from(offer, performance = true).bitrateMode)
    }

    @Test
    fun the_encoder_keeps_android_autos_rhythm() {
        // Android Auto over a cable: a keyframe at the start, on focus
        // changes and every 1800 frames; on a still screen two tiny frames a second. The key relays
        // Car Droid's frames into Android Auto's own stream: they should look the same.
        val spec = EncoderSpec.from(offer)
        assertEquals(60, spec.iFrameIntervalS)
        assertEquals(500_000L, spec.repeatPreviousFrameUs)
        assertEquals(EncoderSpec.BITRATE_MODE_CBR, spec.bitrateMode)
    }

    @Test
    fun a_still_picture_still_reaches_the_car_every_two_seconds() {
        // A still launcher makes the encoder send nothing, and a strict head unit may close the
        // link (cutting the key's power) after about 17 s without a frame. Android Auto never
        // goes that long.
        val every = EncoderSpec.from(offer).stillKeyframeMs
        assertEquals(2_000L, every)
        assertFalse(stillNeedsKeyframe(lastFrameMs = 10_000, nowMs = 10_000 + every - 1, everyMs = every))
        assertTrue(stillNeedsKeyframe(lastFrameMs = 10_000, nowMs = 10_000 + every, everyMs = every))
        // Nothing yet: the first frame comes with the start, no need to ask.
        assertFalse(stillNeedsKeyframe(lastFrameMs = null, nowMs = 99_000, everyMs = every))
    }

    @Test
    fun pointer_actions_carry_their_index() {
        val ps = listOf(Pointer(0, 10, 20), Pointer(3, 30, 40))
        fun action(kind: TouchKind, index: Int) = toMotion(SideMsg.Touch(1, kind, index, ps)).action
        assertEquals(0, action(TouchKind.Down, 0))
        assertEquals(1, action(TouchKind.Up, 0))
        assertEquals(2, action(TouchKind.Move, 0))
        assertEquals(0x105, action(TouchKind.PointerDown, 1))
        assertEquals(0x106, action(TouchKind.PointerUp, 1))
        val m = toMotion(SideMsg.Touch(1, TouchKind.Move, 0, ps))
        assertArrayEquals(intArrayOf(0, 3), m.pointerIds)
        assertArrayEquals(floatArrayOf(10f, 30f), m.xs)
        assertArrayEquals(floatArrayOf(20f, 40f), m.ys)
    }

    @Test
    fun mirror_with_the_phone_awake_turns_the_panel_off() {
        assertEquals(listOf(PanelAction.KeepAwake, PanelAction.PanelOff), panelActions(Mode.Mirror, MainDisplay.ON, carDisplay = true))
    }

    @Test
    fun sleep_during_mirror_wakes_the_phone() {
        val wake = listOf(PanelAction.WakeUp, PanelAction.KeepAwake, PanelAction.PanelOff)
        assertEquals(wake, panelActions(Mode.Mirror, MainDisplay.DOZE, carDisplay = true))
        assertEquals(wake, panelActions(Mode.Mirror, MainDisplay.OFF, carDisplay = true))
    }

    @Test
    fun normal_mode_gives_the_phone_back() {
        val back = listOf(PanelAction.LetSleep, PanelAction.PanelOn)
        assertEquals(back, panelActions(Mode.Normal, MainDisplay.ON, carDisplay = true))
        assertEquals(back, panelActions(null, MainDisplay.ON, carDisplay = true))
        assertEquals(back, panelActions(Mode.Mirror, MainDisplay.ON, carDisplay = false))
    }

    @Test
    fun paused_for_driving_keeps_the_panel_dark() {
        assertEquals(listOf(PanelAction.LetSleep), panelActions(Mode.PausedDriving, MainDisplay.ON, carDisplay = true))
    }

    @Test
    fun encoding_only_while_mirroring() {
        assertTrue(shouldEncode(Mode.Mirror))
        assertFalse(shouldEncode(Mode.PausedDriving))
        assertFalse(shouldEncode(Mode.Normal))
        assertFalse(shouldEncode(null))
    }

    @Test
    fun video_timestamps_move_to_the_boot_clock() {
        // The phone slept 1 467 255.9 s in total: boot time is ahead of monotonic by that much.
        assertEquals(2_384_370_862_121L, bootTimeUs(916_814_962_121L, 1_467_555_900_000_000L))
    }

    @Test
    fun the_picture_waits_for_a_car_whose_sound_comes_later() {
        // The key holds each picture until Android Auto's sound reaches its stamp: stamping it
        // later holds it back by that much, while sound plays (on some head units about half a
        // second).
        assertEquals(2_384_370_862_121L + 500_000, bootTimeUs(916_814_962_121L, 1_467_555_900_000_000L, soundDelayMs = 500))
        assertEquals(SOUND_DELAY_DEFAULT_MS, soundDelayMs(null))
        // In steps of 50, from 0 to 800 (the key holds a picture a second at most).
        assertEquals(450, soundDelayMs(470))
        assertEquals(500, soundDelayMs(480))
        assertEquals(0, soundDelayMs(-20))
        assertEquals(SOUND_DELAY_MAX_MS, soundDelayMs(5_000))
        assertEquals(800, SOUND_DELAY_MAX_MS)
    }
}
