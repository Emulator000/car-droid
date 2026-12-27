// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.stream

import app.cardroid.core.display.DisplaySpec
import app.cardroid.core.display.EncoderSpec
import app.cardroid.core.display.MainDisplay
import app.cardroid.core.display.PanelAction
import app.cardroid.core.side.ControlCode
import app.cardroid.core.side.Mode
import app.cardroid.core.side.Pointer
import app.cardroid.core.side.SessionEvent
import app.cardroid.core.side.ShownArea
import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.StreamOffer
import app.cardroid.core.side.TouchKind
import app.cardroid.core.ui.Line
import app.cardroid.core.ui.Words
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class StreamControllerTest {
    private val offer = StreamOffer(1280, 720, 30, 232, 66, 31, 4000, 48000, 2)
    private val create = Command.CreateDisplay(DisplaySpec.from(offer), EncoderSpec.from(offer))

    private fun status(mode: Mode) =
        SessionEvent.StatusIn(SideMsg.Status(mode, mirrorAllowed = mode != Mode.PausedDriving, driving = mode == Mode.PausedDriving, night = false))

    /** The helper ready and the key's offer in: the car display exists. */
    private fun withDisplay(): StreamController {
        val c = StreamController()
        c.onPrivileged(true)
        c.onSession(SessionEvent.Welcomed(offer))
        return c
    }

    /** Mirroring while the phone is in the user's hands (its screen on when the mirror began). */
    private fun mirroring(): StreamController = withDisplay().also { it.onSession(status(Mode.Mirror)) }

    /** Mirroring with the phone asleep in its mount: it is woken dark. */
    private fun mirroringAsleep(): StreamController = withDisplay().also {
        it.onMainDisplay(MainDisplay.DOZE)
        it.onSession(status(Mode.Mirror))
        it.onMainDisplay(MainDisplay.ON)
    }

    @Test
    fun welcome_creates_display_and_launcher() {
        val c = StreamController()
        c.onPrivileged(true)
        assertEquals(listOf(create, Command.StartLauncher), c.onSession(SessionEvent.Welcomed(offer)))
    }

    @Test
    fun welcome_waits_for_the_privileged_side() {
        val c = StreamController()
        assertTrue(c.onSession(SessionEvent.Welcomed(offer)).isEmpty())
        assertEquals(listOf(create, Command.StartLauncher), c.onPrivileged(true))
    }

    @Test
    fun mirror_from_the_car_starts_streaming_and_leaves_a_phone_in_use_alone() {
        val c = withDisplay()
        assertEquals(listOf(Command.Encode(true), Command.RequestKeyframe), c.onSession(status(Mode.Mirror)))
        assertTrue(c.onSession(status(Mode.Mirror)).isEmpty(), "the same status again changes nothing")
    }

    @Test
    fun mirror_with_the_phone_asleep_wakes_it_dark() {
        val c = withDisplay()
        assertTrue(c.onMainDisplay(MainDisplay.DOZE).isEmpty())
        assertEquals(
            listOf(
                Command.Encode(true),
                Command.RequestKeyframe,
                Command.Panel(listOf(PanelAction.WakeUp, PanelAction.KeepAwake, PanelAction.PanelOff)),
            ),
            c.onSession(status(Mode.Mirror)),
        )
        assertTrue(c.onMainDisplay(MainDisplay.ON).isEmpty(), "our own wake-up changes nothing")
    }

    @Test
    fun a_phone_in_use_goes_dark_instead_of_sleeping() {
        val c = mirroring()
        assertEquals(
            listOf(Command.Panel(listOf(PanelAction.WakeUp, PanelAction.KeepAwake, PanelAction.PanelOff))),
            c.onMainDisplay(MainDisplay.DOZE),
        )
    }

    @Test
    fun normal_stops_encoding_but_keeps_the_display() {
        val c = mirroringAsleep()
        assertEquals(
            listOf(Command.Encode(false), Command.Panel(listOf(PanelAction.LetSleep, PanelAction.PanelOn))),
            c.onSession(status(Mode.Normal)),
        )
    }

    @Test
    fun paused_for_driving_stops_the_encoder_and_keeps_the_panel_dark() {
        val c = mirroringAsleep()
        assertEquals(
            listOf(Command.Encode(false), Command.Panel(listOf(PanelAction.LetSleep))),
            c.onSession(status(Mode.PausedDriving)),
        )
    }

    @Test
    fun keyframe_request_reaches_the_encoder() {
        val c = mirroring()
        assertEquals(listOf(Command.RequestKeyframe), c.onSession(SessionEvent.ControlIn(ControlCode.RequestKeyframe)))
    }

    @Test
    fun touches_and_back_are_injected_on_the_car_display() {
        val c = mirroring()
        val touch = SideMsg.Touch(5, TouchKind.Down, 0, listOf(Pointer(0, 100, 200)))
        // The service sends each touch to the display under it (the car shell's layers).
        assertEquals(listOf(Command.Touch(touch)), c.onSession(SessionEvent.TouchIn(touch)))
        assertEquals(listOf(Command.InjectKey(4, true)), c.onSession(SessionEvent.KeyIn(SideMsg.Key(4, down = true, longpress = false))))
        assertTrue(c.onSession(SessionEvent.KeyIn(SideMsg.Key(3, down = true, longpress = false))).isEmpty(), "Home is the key's")
        assertTrue(withDisplay().onSession(SessionEvent.TouchIn(touch)).isEmpty(), "no touches outside the mirror")
    }

    @Test
    fun a_new_offer_rebuilds_display_and_encoder() {
        val c = mirroring()
        assertTrue(c.onSession(SessionEvent.Welcomed(offer)).isEmpty())
        val big = offer.copy(width = 1920, height = 1080, density = 320)
        assertEquals(
            listOf(
                Command.ReleaseDisplay,
                Command.CreateDisplay(DisplaySpec.from(big), EncoderSpec.from(big)),
                Command.StartLauncher,
                Command.Encode(true),
                Command.RequestKeyframe,
            ),
            c.onSession(SessionEvent.Welcomed(big)),
        )
    }

    @Test
    fun losing_the_privileged_side_ends_the_session() {
        val c = mirroringAsleep()
        val out = c.onPrivileged(false)
        assertEquals(Command.ReleaseDisplay, out[0])
        assertEquals(Command.Panel(listOf(PanelAction.LetSleep, PanelAction.PanelOn)), out[1])
        assertEquals(Command.Send(SideMsg.Bye), out[2])
        assertTrue(out[3] is Command.Notify)
    }

    @Test
    fun lost_key_keeps_the_display_and_gives_the_phone_back() {
        val c = mirroringAsleep()
        assertEquals(
            listOf(Command.Encode(false), Command.Panel(listOf(PanelAction.LetSleep, PanelAction.PanelOn))),
            c.onSession(SessionEvent.Lost),
        )
        // The same car again: the display stays, and the mirror the drop cut is asked for again.
        assertEquals(
            listOf(Command.Send(SideMsg.Control(ControlCode.StartMirror))),
            c.onSession(SessionEvent.Welcomed(offer)),
        )
    }

    @Test
    fun the_power_button_gives_the_phone_back_during_mirror() {
        val c = mirroringAsleep()
        // The phone went to sleep (its power button): wake it, light it, let it time out as usual.
        assertEquals(
            listOf(Command.Panel(listOf(PanelAction.WakeUp, PanelAction.LetSleep, PanelAction.PanelOn))),
            c.onMainDisplay(MainDisplay.DOZE),
        )
        assertTrue(c.onMainDisplay(MainDisplay.ON).isEmpty(), "the phone is in the user's hands: leave it lit")
    }

    @Test
    fun the_next_sleep_darkens_it_again() {
        val c = mirroringAsleep()
        c.onMainDisplay(MainDisplay.DOZE)
        c.onMainDisplay(MainDisplay.ON)
        // Power pressed again, or the phone timed out: wake it dark so the car keeps its touches.
        assertEquals(
            listOf(Command.Panel(listOf(PanelAction.WakeUp, PanelAction.KeepAwake, PanelAction.PanelOff))),
            c.onMainDisplay(MainDisplay.OFF),
        )
        assertTrue(c.onMainDisplay(MainDisplay.ON).isEmpty())
        // Leaving the mirror gives the phone back for good.
        assertEquals(listOf(Command.Encode(false), Command.Panel(listOf(PanelAction.LetSleep, PanelAction.PanelOn))), c.onSession(status(Mode.Normal)))
    }

    @Test
    fun a_display_with_its_own_power_group_leaves_the_phone_alone() {
        // On a virtual device of its own (as Android Auto's), the car display stays awake while
        // the phone locks and sleeps: the app never touches the phone's screen.
        val c = withDisplay()
        assertTrue(c.onDisplayGroup(own = true).isEmpty())
        assertTrue(c.onMainDisplay(MainDisplay.DOZE).isEmpty())
        assertEquals(listOf(Command.Encode(true), Command.RequestKeyframe), c.onSession(status(Mode.Mirror)))
        assertTrue(c.onMainDisplay(MainDisplay.OFF).isEmpty(), "locking the phone changes nothing")
        assertTrue(c.onMainDisplay(MainDisplay.ON).isEmpty())
    }

    @Test
    fun the_phones_buttons_ask_the_key() {
        val c = withDisplay()
        assertEquals(listOf(Command.Send(SideMsg.Control(ControlCode.StartMirror))), c.onUserStart())
        assertEquals(listOf(Command.Send(SideMsg.Control(ControlCode.StopMirror))), c.onUserStop())
    }

    @Test
    fun a_car_with_margins_gets_the_display_in_the_part_it_shows() {
        // The car shows the middle 1280x640 of its 1280x720 video: the shell lays out there, the
        // encoder still makes the whole video, and the car's touches (in the video's pixels)
        // reach the shell in its own.
        val area = ShownArea(0, 40, 1280, 680)
        val c = StreamController()
        c.onPrivileged(true)
        val out = c.onSession(SessionEvent.Welcomed(offer.copy(area = area)))
        assertEquals(
            Command.CreateDisplay(DisplaySpec.tablet(1280, 640, offer.density), EncoderSpec.from(offer), area),
            out[0],
        )
        c.onSession(status(Mode.Mirror))
        val touch = SideMsg.Touch(5, TouchKind.Down, 0, listOf(Pointer(0, 100, 40), Pointer(1, 1279, 679)))
        assertEquals(
            listOf(Command.Touch(touch.copy(pointers = listOf(Pointer(0, 100, 0), Pointer(1, 1279, 639))))),
            c.onSession(SessionEvent.TouchIn(touch)),
        )
        // Another part (the key told it again): another display.
        assertEquals(Command.ReleaseDisplay, c.onSession(SessionEvent.Welcomed(offer))[0])
    }

    @Test
    fun the_cars_media_buttons_reach_the_phones_player() {
        // Steering-wheel buttons while the car shows the phone apps: the key hands each one to the
        // app, and the media ones go to whatever plays on the phone, as from a headset.
        val c = mirroring()
        for (code in listOf(79, 85, 86, 87, 88, 89, 90, 126, 127)) {
            assertEquals(listOf(Command.MediaKey(code, down = true)), c.onSession(SessionEvent.KeyIn(SideMsg.Key(code, down = true, longpress = false))))
            assertEquals(listOf(Command.MediaKey(code, down = false)), c.onSession(SessionEvent.KeyIn(SideMsg.Key(code, down = false, longpress = false))))
        }
        // While Android Auto shows they are its own: the key does not hand them over then.
        assertTrue(withDisplay().onSession(SessionEvent.KeyIn(SideMsg.Key(87, down = true, longpress = false))).isEmpty())
    }

    @Test
    fun a_key_gone_for_long_ends_the_car_display() {
        // The car switched off or the key unplugged: the car's display and the apps on it end
        // once the key has stayed away a while, as when the user turns Car Droid off. Kept, they
        // kept the phone awake, and apps moved to the car stayed on a display nobody sees.
        val c = mirroring()
        c.onSession(SessionEvent.Lost, nowMs = 1_000)
        assertTrue(c.onTick(nowMs = 1_000 + KEEP_DISPLAY_WITHOUT_KEY_MS - 1).isEmpty())
        assertEquals(listOf(Command.ReleaseDisplay), c.onTick(nowMs = 1_000 + KEEP_DISPLAY_WITHOUT_KEY_MS))
        // Once, and nothing builds it again for the key that left (a helper restart, for one).
        assertTrue(c.onTick(nowMs = 1_000 + 2 * KEEP_DISPLAY_WITHOUT_KEY_MS).isEmpty())
        c.onPrivileged(false)
        assertTrue(create !in c.onPrivileged(true))
        // The key back: a new display, as at the first welcome.
        assertEquals(listOf(create, Command.StartLauncher), c.onSession(SessionEvent.Welcomed(offer), nowMs = 3 * KEEP_DISPLAY_WITHOUT_KEY_MS))
    }

    @Test
    fun a_key_back_in_time_keeps_the_car_display() {
        val c = withDisplay()
        c.onSession(SessionEvent.Lost, nowMs = 1_000)
        assertTrue(Command.ReleaseDisplay !in c.onSession(SessionEvent.Welcomed(offer), nowMs = 2_000))
        assertTrue(c.onTick(nowMs = 1_000 + 2 * KEEP_DISPLAY_WITHOUT_KEY_MS).isEmpty())
        // Without a car display (the helper down) there is nothing to end.
        val bare = StreamController()
        bare.onSession(SessionEvent.Welcomed(offer), nowMs = 1_000)
        bare.onSession(SessionEvent.Lost, nowMs = 2_000)
        assertTrue(bare.onTick(nowMs = 2_000 + KEEP_DISPLAY_WITHOUT_KEY_MS).isEmpty())
    }

    @Test
    fun a_short_drop_during_the_mirror_resumes_it() {
        // An update, a helper restart or a Wi-Fi blip: the key went back to Android Auto
        // meanwhile, so the app asks for the phone apps again when it is welcomed back.
        val c = mirroring()
        c.onSession(SessionEvent.Lost, nowMs = 1_000)
        val back = c.onSession(SessionEvent.Welcomed(offer), nowMs = 20_000)
        assertTrue(Command.Send(SideMsg.Control(ControlCode.StartMirror)) in back)
        // Once: the next welcome does not ask again.
        assertTrue(Command.Send(SideMsg.Control(ControlCode.StartMirror)) !in c.onSession(SessionEvent.Welcomed(offer), nowMs = 21_000))
    }

    @Test
    fun an_app_restarted_during_the_mirror_resumes_it() {
        // An update restarts the app: what it remembered (the mirror ran a moment ago) resumes it.
        val c = StreamController()
        c.resumeMirrorOnWelcome(nowMs = 5_000)
        c.onPrivileged(true)
        assertTrue(Command.Send(SideMsg.Control(ControlCode.StartMirror)) in c.onSession(SessionEvent.Welcomed(offer), nowMs = 15_000))
    }

    private val startMirror = Command.Send(SideMsg.Control(ControlCode.StartMirror))
    private val stopMirror = Command.Send(SideMsg.Control(ControlCode.StopMirror))

    @Test
    fun a_resume_waits_for_the_helper() {
        // With the helper down a resume would put the key in the mirror with nothing to stream,
        // and the car would get no picture from it.
        val c = StreamController()
        c.resumeMirrorOnWelcome(nowMs = 5_000)
        assertTrue(startMirror !in c.onSession(SessionEvent.Welcomed(offer), nowMs = 6_000))
        assertTrue(startMirror in c.onPrivileged(true, nowMs = 8_000))
        // Once.
        c.onPrivileged(false, nowMs = 9_000)
        assertTrue(startMirror !in c.onPrivileged(true, nowMs = 10_000))
    }

    @Test
    fun a_helper_back_long_after_the_drop_does_not_resume() {
        val c = StreamController()
        c.resumeMirrorOnWelcome(nowMs = 5_000)
        c.onSession(SessionEvent.Welcomed(offer), nowMs = 6_000)
        assertTrue(startMirror !in c.onPrivileged(true, nowMs = 70_000))
    }

    @Test
    fun the_phones_show_on_car_needs_the_helper() {
        val c = StreamController()
        c.onSession(SessionEvent.Welcomed(offer))
        val out = c.onUserStart()
        assertTrue(startMirror !in out)
        // Named, so the app says it in the user's language.
        assertTrue(Command.Notify(Words(Line.HelperNeeded)) in out)
    }

    @Test
    fun a_mirror_started_on_the_key_without_the_helper_goes_back_to_android_auto() {
        // The key's own "Car Droid" while nothing can stream: Android Auto at once, and the
        // reason on the phone.
        val c = StreamController()
        c.onSession(SessionEvent.Welcomed(offer))
        val out = c.onSession(status(Mode.Mirror))
        assertTrue(stopMirror in out)
        assertTrue(out.any { it is Command.Notify })
        // With the helper the mirror stays.
        assertTrue(stopMirror !in withDisplay().onSession(status(Mode.Mirror)))
    }

    @Test
    fun a_long_gap_or_the_users_android_auto_does_not_resume() {
        // A new drive starts from the key's own choice.
        val late = mirroring()
        late.onSession(SessionEvent.Lost, nowMs = 1_000)
        assertTrue(Command.Send(SideMsg.Control(ControlCode.StartMirror)) !in late.onSession(SessionEvent.Welcomed(offer), nowMs = 62_000))
        // The user chose Android Auto before the drop.
        val chose = mirroring()
        chose.onSession(status(Mode.Normal))
        chose.onSession(SessionEvent.Lost, nowMs = 1_000)
        assertTrue(Command.Send(SideMsg.Control(ControlCode.StartMirror)) !in chose.onSession(SessionEvent.Welcomed(offer), nowMs = 2_000))
    }

    @Test
    fun android_auto_keeps_drawing_when_its_map_is_in_the_launcher() {
        val keep = Command.Send(SideMsg.Control(ControlCode.KeepAndroidAuto))
        val c = StreamController()
        c.onPrivileged(true)
        assertTrue(keep !in c.onSession(SessionEvent.Welcomed(offer)), "off by default")
        // Turned on: asked at once, and again at every welcome.
        assertEquals(listOf(keep), c.onAndroidAutoMap(true))
        assertTrue(keep in c.onSession(SessionEvent.Welcomed(offer)))
        assertEquals(listOf(Command.Send(SideMsg.Control(ControlCode.ReleaseAndroidAuto))), c.onAndroidAutoMap(false))
        assertTrue(keep !in c.onSession(SessionEvent.Welcomed(offer)))
    }

    @Test
    fun the_mirror_starting_renews_android_autos_keep() {
        // After a key restart the first keep can come before the key can act on it: every switch
        // of the car to the phone apps asks again (the key answers only a change).
        val keep = Command.Send(SideMsg.Control(ControlCode.KeepAndroidAuto))
        val c = StreamController()
        c.onPrivileged(true)
        c.onAndroidAutoMap(true)
        c.onSession(SessionEvent.Welcomed(offer))
        val mirror = SessionEvent.StatusIn(SideMsg.Status(Mode.Mirror, mirrorAllowed = true, driving = false, night = false))
        assertTrue(keep in c.onSession(mirror))
        assertTrue(keep !in c.onSession(mirror), "only when the mirror starts")
        // Off: nothing.
        c.onAndroidAutoMap(false)
        c.onSession(SessionEvent.StatusIn(SideMsg.Status(Mode.Normal, mirrorAllowed = true, driving = false, night = false)))
        assertTrue(keep !in c.onSession(mirror))
    }

    @Test
    fun performance_mode_rebuilds_the_display_at_the_cars_full_rate() {
        val c = mirroring()
        val out = c.onPerformance(true)
        assertEquals(Command.ReleaseDisplay, out.first())
        val create = out.filterIsInstance<Command.CreateDisplay>().single()
        assertEquals(EncoderSpec.from(offer, performance = true), create.encoder)
        assertTrue(Command.Encode(true) in out, "the mirror goes on")
        assertTrue(c.onPerformance(true).isEmpty(), "no change, nothing to do")
    }

    @Test
    fun the_car_rail_goes_back_to_android_auto_home_and_back() {
        val c = mirroring()
        assertEquals(listOf(Command.Send(SideMsg.Control(ControlCode.StopMirror))), c.onCarControl(CarControl.AndroidAuto))
        assertEquals(listOf(Command.StartLauncher), c.onCarControl(CarControl.Home))
        assertEquals(listOf(Command.InjectKey(4, true), Command.InjectKey(4, false)), c.onCarControl(CarControl.Back))
    }

    @Test
    fun the_rail_does_nothing_without_a_car_display() {
        val c = StreamController()
        assertTrue(c.onCarControl(CarControl.Home).isEmpty())
        assertTrue(c.onCarControl(CarControl.Back).isEmpty())
    }

    @Test
    fun pairing_tokens_are_kept_and_a_stale_one_forgotten() {
        val c = StreamController()
        val token = ByteArray(32) { 1 }
        assertEquals(listOf(Command.StoreToken(token)), c.onSession(SessionEvent.PairedWith(token)))
        val out = c.onSession(SessionEvent.Rejected("bad token"))
        assertEquals(Command.ForgetToken, out[0])
        assertTrue(out[1] is Command.Notify)
    }

    @Test
    fun stopping_releases_everything_and_says_bye() {
        val c = mirroringAsleep()
        assertEquals(
            listOf(Command.ReleaseDisplay, Command.Panel(listOf(PanelAction.LetSleep, PanelAction.PanelOn)), Command.Send(SideMsg.Bye)),
            c.onStopService(),
        )
    }
}
