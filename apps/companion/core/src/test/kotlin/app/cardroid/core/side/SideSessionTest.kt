// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.side

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class SideSessionTest {
    private val token = ByteArray(32) { it.toByte() }
    private val nonce = ByteArray(16) { (0xa0 + it).toByte() }
    private val offer = StreamOffer(1280, 720, 30, 160, 66, 31, 4000, 48000, 2)

    /** A session that has answered the challenge and got the offer and the car's whole video at [t] ms. */
    private fun welcomed(t: Long = 0): SideSession {
        val s = SideSession(token, "test")
        s.start(t)
        s.onMessage(SideMsg.Challenge(nonce), t)
        s.onMessage(SideMsg.Welcome(offer), t)
        s.onMessage(SideMsg.VideoArea(0, 0, 1280, 720), t)
        return s
    }

    @Test
    fun handshake_answers_the_challenge_with_the_mac() {
        val s = SideSession(token, "companion")
        assertEquals(listOf(SideMsg.Hello(SIDE_VERSION, "companion")), s.start(0))
        val out = s.onMessage(SideMsg.Challenge(nonce), 10)
        // With the answer, the question which part of the video the car shows.
        assertEquals(listOf(SideMsg.Auth(authMac(token, nonce)), SideMsg.AreaRequest), out.send)
        assertTrue(out.events.isEmpty())
        // The offer waits for the key's answer, and comes with it.
        assertTrue(s.onMessage(SideMsg.Welcome(offer), 20).events.isEmpty())
        val area = ShownArea(0, 40, 1280, 680)
        val welcome = s.onMessage(SideMsg.VideoArea(0, 40, 1280, 680), 21)
        assertEquals(listOf(SessionEvent.Welcomed(offer.copy(area = area))), welcome.events)
    }

    @Test
    fun an_older_key_that_never_answers_shows_the_whole_video() {
        val s = SideSession(token, "companion")
        s.start(0)
        s.onMessage(SideMsg.Challenge(nonce), 10)
        assertTrue(s.onMessage(SideMsg.Welcome(offer), 20).events.isEmpty())
        // What the key sends meanwhile waits behind the offer, in its order.
        val status = SideMsg.Status(Mode.Normal, mirrorAllowed = true, driving = false, night = false)
        assertTrue(s.onMessage(status, 30).events.isEmpty())
        assertTrue(s.onTick(20 + AREA_WAIT_MS - 1).events.isEmpty())
        assertEquals(
            listOf(SessionEvent.Welcomed(offer), SessionEvent.StatusIn(status)),
            s.onTick(20 + AREA_WAIT_MS).events,
        )
        // Another car's offer later waits the same way.
        val other = offer.copy(width = 800, height = 480)
        assertTrue(s.onMessage(SideMsg.Welcome(other), 1_000).events.isEmpty())
        assertEquals(
            listOf(SessionEvent.Welcomed(other.copy(area = ShownArea(0, 0, 800, 480)))),
            s.onMessage(SideMsg.VideoArea(0, 0, 800, 480), 1_001).events,
        )
    }

    @Test
    fun reject_is_reported() {
        val s = SideSession(token, "companion")
        s.start(0)
        s.onMessage(SideMsg.Challenge(nonce), 10)
        val out = s.onMessage(SideMsg.Reject("bad token"), 20)
        assertEquals(listOf(SessionEvent.Rejected("bad token")), out.events)
        // A closed session stays quiet.
        assertTrue(s.onTick(10_000).send.isEmpty())
    }

    @Test
    fun pings_every_second_after_auth() {
        val s = SideSession(token, "companion")
        s.start(0)
        assertTrue(s.onTick(1_500).send.isEmpty(), "no ping before Auth")
        s.onMessage(SideMsg.Challenge(nonce), 2_000)
        assertTrue(s.onTick(2_500).send.isEmpty())
        assertEquals(listOf(SideMsg.Ping(1)), s.onTick(3_000).send)
        assertTrue(s.onTick(3_500).send.isEmpty())
        s.onMessage(SideMsg.Welcome(offer), 3_600)
        s.onMessage(SideMsg.VideoArea(0, 0, 1280, 720), 3_600)
        assertEquals(listOf(SideMsg.Ping(2)), s.onTick(4_000).send)
    }

    @Test
    fun reconnects_after_silence() {
        val s = welcomed(0)
        s.onMessage(SideMsg.Pong(1), 1_000)
        assertTrue(s.onTick(5_999).events.isEmpty())
        assertEquals(listOf(SessionEvent.Lost), s.onTick(6_000).events)
        assertTrue(s.onTick(7_000).events.isEmpty(), "Lost is reported once")
        assertEquals(listOf(500L, 1_000, 2_000, 4_000, 8_000, 8_000), (0..5).map { backoffMs(it) })
        assertEquals(8_000L, backoffMs(100))
    }

    @Test
    fun inputs_become_events() {
        val s = welcomed()
        val touch = SideMsg.Touch(99, TouchKind.Down, 0, listOf(Pointer(0, 10, 20)))
        val key = SideMsg.Key(4, down = true, longpress = false)
        val status = SideMsg.Status(Mode.Mirror, mirrorAllowed = true, driving = false, night = false)
        assertEquals(listOf(SessionEvent.TouchIn(touch)), s.onMessage(touch, 10).events)
        assertEquals(listOf(SessionEvent.KeyIn(key)), s.onMessage(key, 20).events)
        assertEquals(listOf(SessionEvent.StatusIn(status)), s.onMessage(status, 30).events)
        assertEquals(
            listOf(SessionEvent.ControlIn(ControlCode.RequestKeyframe)),
            s.onMessage(SideMsg.Control(ControlCode.RequestKeyframe), 40).events,
        )
        val big = offer.copy(width = 1920, height = 1080)
        assertTrue(s.onMessage(SideMsg.Welcome(big), 50).events.isEmpty())
        assertEquals(
            listOf(SessionEvent.Welcomed(big.copy(area = ShownArea(0, 0, 1920, 1080)))),
            s.onMessage(SideMsg.VideoArea(0, 0, 1920, 1080), 51).events,
        )
        assertEquals(listOf(SessionEvent.Lost), s.onMessage(SideMsg.Bye, 60).events)
    }

    @Test
    fun the_keys_log_reaches_the_app() {
        // The debug page: the key's black box, then its lines as they come.
        val s = welcomed()
        assertEquals(
            listOf(SessionEvent.KeyLogIn("[    1.000] a line\n")),
            s.onMessage(SideMsg.KeyLog("[    1.000] a line\n"), 10).events,
        )
    }

    @Test
    fun a_key_that_never_welcomes_is_left_and_retried() {
        // Authenticated and answering pings, but no Welcome (the key was not ready for the
        // companion): after 10 s the app gives up and reconnects.
        val s = SideSession(token, "companion")
        s.start(0)
        s.onMessage(SideMsg.Challenge(nonce), 1_000)
        for (t in 2_000L..9_000L step 1_000) {
            s.onTick(t)
            s.onMessage(SideMsg.Pong(t / 1_000), t)
        }
        assertTrue(s.onTick(9_999).events.isEmpty())
        assertEquals(listOf(SessionEvent.Lost), s.onTick(10_000).events)
        // A welcomed session has no such limit.
        val w = welcomed(0)
        w.onMessage(SideMsg.Pong(1), 9_000)
        assertTrue(w.onTick(10_000).events.isEmpty())
    }

    @Test
    fun pong_is_silent() {
        val s = welcomed()
        val out = s.onMessage(SideMsg.Pong(3), 10)
        assertTrue(out.send.isEmpty() && out.events.isEmpty())
        assertEquals(listOf(SideMsg.Pong(7)), s.onMessage(SideMsg.Ping(7), 20).send)
    }

    @Test
    fun unexpected_handshake_messages_close_the_session() {
        val s = SideSession(token, "companion")
        s.start(0)
        val out = s.onMessage(SideMsg.Welcome(offer), 10)
        assertEquals(1, out.events.size)
        assertTrue(out.events[0] is SessionEvent.Rejected)
    }

    @Test
    fun stop_says_bye() {
        val s = welcomed()
        assertEquals(listOf(SideMsg.Bye), s.stop())
        assertTrue(s.onTick(60_000).send.isEmpty())
    }

    @Test
    fun pairs_automatically_when_it_has_no_token() {
        val s = SideSession(null, "companion")
        s.start(0)
        val asked = s.onMessage(SideMsg.Challenge(nonce), 10)
        assertEquals(listOf(SideMsg.PairRequest), asked.send)
        val got = s.onMessage(SideMsg.Paired(token), 20)
        assertEquals(listOf(SessionEvent.PairedWith(token)), got.events)
        assertEquals(listOf(SideMsg.Auth(authMac(token, nonce)), SideMsg.AreaRequest), got.send)
        assertTrue(s.onMessage(SideMsg.Welcome(offer), 30).events.isEmpty())
        assertEquals(listOf(SessionEvent.Welcomed(offer)), s.onTick(30 + AREA_WAIT_MS).events)
    }

    @Test
    fun a_refused_pairing_is_reported() {
        val s = SideSession(null, "companion")
        s.start(0)
        s.onMessage(SideMsg.Challenge(nonce), 10)
        val out = s.onMessage(SideMsg.Reject("pairing needs the QR code from cardroid-key pairing-qr"), 20)
        assertEquals(listOf(SessionEvent.Rejected("pairing needs the QR code from cardroid-key pairing-qr")), out.events)
    }
}
