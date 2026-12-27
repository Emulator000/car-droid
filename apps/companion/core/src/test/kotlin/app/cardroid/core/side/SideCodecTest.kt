// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.side

import app.cardroid.core.Vectors
import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.assertThrows

class SideCodecTest {
    private val messageVectors =
        Vectors.all.filterKeys { !it.startsWith("hmac_") && !it.startsWith("pairing_") }

    private fun decode(bytes: ByteArray): SideMsg {
        val d = SideDecoder()
        d.push(bytes)
        val msg = requireNotNull(d.next()) { "no message" }
        assertNull(d.next())
        return msg
    }

    @Test
    fun every_vector_decodes_and_encodes_back() {
        assertEquals(34, messageVectors.size)
        for ((name, bytes) in messageVectors) {
            assertArrayEquals(bytes, SideCodec.encode(decode(bytes)), name)
        }
    }

    @Test
    fun decoded_values_match_the_agent() {
        assertEquals(SideMsg.Hello(1, "companion 1.0"), decode(Vectors["hello"]))
        assertEquals(
            SideMsg.Welcome(StreamOffer(1280, 720, 30, 160, 66, 31, 4000, 48000, 2)),
            decode(Vectors["welcome"]),
        )
        assertEquals(
            SideMsg.Video(2_384_370_862_121, keyframe = true, codecConfig = false, data = byteArrayOf(0, 0, 0, 1, 0x65, 1, 2)),
            decode(Vectors["video"]),
        )
        assertEquals(
            SideMsg.Touch(99, TouchKind.PointerDown, 1, listOf(Pointer(0, 10, 20), Pointer(1, 30, 40))),
            decode(Vectors["touch_pointer_down"]),
        )
        assertEquals(TouchKind.Down, (decode(Vectors["touch_down"]) as SideMsg.Touch).kind)
        assertEquals(TouchKind.Up, (decode(Vectors["touch_up"]) as SideMsg.Touch).kind)
        assertEquals(TouchKind.Move, (decode(Vectors["touch_move"]) as SideMsg.Touch).kind)
        assertEquals(TouchKind.PointerUp, (decode(Vectors["touch_pointer_up"]) as SideMsg.Touch).kind)
        assertEquals(SideMsg.Key(4, down = true, longpress = false), decode(Vectors["key"]))
        assertEquals(SideMsg.Status(Mode.Normal, mirrorAllowed = true, driving = false, night = true), decode(Vectors["status_normal"]))
        assertEquals(Mode.Mirror, (decode(Vectors["status_mirror"]) as SideMsg.Status).mode)
        assertEquals(
            SideMsg.Status(Mode.PausedDriving, mirrorAllowed = false, driving = true, night = true),
            decode(Vectors["status_paused"]),
        )
        assertEquals(SideMsg.Control(ControlCode.StartMirror), decode(Vectors["control_start"]))
        assertEquals(SideMsg.Control(ControlCode.StopMirror), decode(Vectors["control_stop"]))
        assertEquals(SideMsg.Control(ControlCode.RequestKeyframe), decode(Vectors["control_keyframe"]))
        assertEquals(SideMsg.Control(ControlCode.KeepAndroidAuto), decode(Vectors["control_keep_android_auto"]))
        assertEquals(SideMsg.Control(ControlCode.ReleaseAndroidAuto), decode(Vectors["control_release_android_auto"]))
        assertEquals(SideMsg.Speed(13_889), decode(Vectors["speed"]))
        assertEquals(SideMsg.AndroidAutoView(0, 10, 776, 0x0102), decode(Vectors["android_auto_view"]))
        assertEquals(SideMsg.Pong(0x0102_0304_0506_0708), decode(Vectors["pong"]))
        assertEquals(SideMsg.Bye, decode(Vectors["bye"]))
        assertEquals(SideMsg.PairRequest, decode(Vectors["pair_request"]))
        assertEquals(SideMsg.Paired(ByteArray(32) { it.toByte() }), decode(Vectors["paired"]))
        assertEquals(SideMsg.Control(ControlCode.KeyLogOn), decode(Vectors["control_key_log_on"]))
        assertEquals(SideMsg.Control(ControlCode.KeyLogOff), decode(Vectors["control_key_log_off"]))
        assertEquals(
            SideMsg.KeyLog("[   12.345] INFO key_agent::run: agent event=Mode(Mirror)\n"),
            decode(Vectors["key_log"]),
        )
        assertEquals(SideMsg.AreaRequest, decode(Vectors["area_request"]))
        assertEquals(SideMsg.VideoArea(0, 180, 1920, 0x0384), decode(Vectors["video_area"]))
    }

    @Test
    fun byte_at_a_time_decoding_works() {
        val all = messageVectors.values.toList()
        val d = SideDecoder()
        val got = mutableListOf<SideMsg>()
        for (frame in all) for (b in frame) {
            d.push(byteArrayOf(b))
            d.next()?.let { got += it }
        }
        assertEquals(all.map { decode(it) }, got)
    }

    @Test
    fun a_message_of_a_newer_key_is_skipped() {
        // A type this app does not know (a newer key's): skipped, the link goes on.
        val d = SideDecoder()
        d.push(byteArrayOf(0, 0, 0, 3, 0x99.toByte(), 1, 2))
        d.push(Vectors["bye"])
        assertEquals(SideMsg.Bye, d.next())
        assertNull(d.next())
    }

    @Test
    fun oversized_malformed_and_truncated_frames_are_refused() {
        fun refuses(bytes: ByteArray) {
            val d = SideDecoder()
            d.push(bytes)
            assertThrows<SideException> { d.next() }
        }
        refuses(byteArrayOf(0x00, 0x40, 0x00, 0x01, 6)) // 4 MiB + 1
        refuses(byteArrayOf(0, 0, 0, 2, 4, 0)) // welcome cut short
        refuses(byteArrayOf(0, 0, 0, 0)) // empty frame
        refuses(byteArrayOf(0, 0, 0, 2, 15, 0)) // bye with a trailing byte
        val badBool = Vectors["key"].copyOf().also { it[9] = 2 }
        refuses(badBool)
        // A frame still arriving is not an error.
        val d = SideDecoder()
        d.push(Vectors["welcome"].copyOf(10))
        assertNull(d.next())
    }

    @Test
    fun hmac_matches_the_agent() {
        assertArrayEquals(Vectors["hmac_mac"], authMac(Vectors["hmac_token"], Vectors["hmac_nonce"]))
    }
}
