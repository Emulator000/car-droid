// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.side

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets

// Frame: [len u32 BE][type u8][payload]; integers big-endian, booleans one byte (0 or 1),
// strings u16-length UTF-8, blobs u32-length. Type codes as in the agent.
private const val T_HELLO = 1
private const val T_CHALLENGE = 2
private const val T_AUTH = 3
private const val T_WELCOME = 4
private const val T_REJECT = 5
private const val T_VIDEO = 6
private const val T_AUDIO = 7
private const val T_TOUCH = 8
private const val T_KEY = 9
private const val T_STATUS = 10
private const val T_CONTROL = 11
private const val T_SPEED = 12
private const val T_PING = 13
private const val T_PONG = 14
private const val T_BYE = 15
private const val T_PAIR_REQUEST = 16
private const val T_PAIRED = 17
private const val T_ANDROID_AUTO_VIEW = 18
private const val T_KEY_LOG = 19
private const val T_AREA_REQUEST = 20
private const val T_VIDEO_AREA = 21
private const val POINTER_LEN = 12

/** Every message type this app speaks: others (a newer key's) are skipped. */
private val KNOWN_TYPES = T_HELLO..T_VIDEO_AREA

/** Encodes side-channel messages into frames. */
object SideCodec {
    fun encode(msg: SideMsg): ByteArray {
        val w = Writer()
        when (msg) {
            is SideMsg.Hello -> w.u8(T_HELLO).u16(msg.version).string(msg.client)
            is SideMsg.Challenge -> w.u8(T_CHALLENGE).bytes(msg.nonce)
            is SideMsg.Auth -> w.u8(T_AUTH).bytes(msg.mac)
            is SideMsg.Welcome -> with(msg.offer) {
                w.u8(T_WELCOME).u32(width).u32(height).u8(fps).u32(density).u8(profileIdc).u8(levelIdc)
                    .u32(maxBitrateKbps).u32(audioSampleRate).u8(audioChannels)
            }
            is SideMsg.Reject -> w.u8(T_REJECT).string(msg.reason)
            is SideMsg.Video ->
                w.u8(T_VIDEO).u64(msg.timestampUs).bool(msg.keyframe).bool(msg.codecConfig).blob(msg.data)
            is SideMsg.Audio -> w.u8(T_AUDIO).blob(msg.pcm)
            is SideMsg.Touch -> {
                w.u8(T_TOUCH).u64(msg.timestampUs).u8(msg.kind.ordinal).u8(msg.actionIndex).u16(msg.pointers.size)
                for (p in msg.pointers) w.u32(p.id).u32(p.x).u32(p.y)
            }
            is SideMsg.Key -> w.u8(T_KEY).u32(msg.keycode).bool(msg.down).bool(msg.longpress)
            is SideMsg.Status ->
                w.u8(T_STATUS).u8(msg.mode.ordinal).bool(msg.mirrorAllowed).bool(msg.driving).bool(msg.night)
            is SideMsg.Control -> w.u8(T_CONTROL).u8(msg.code.ordinal)
            is SideMsg.Speed -> w.u8(T_SPEED).u32(msg.mmPerS.toInt())
            is SideMsg.AndroidAutoView -> w.u8(T_ANDROID_AUTO_VIEW).u16(msg.left).u16(msg.top).u16(msg.right).u16(msg.bottom)
            is SideMsg.Ping -> w.u8(T_PING).u64(msg.n)
            is SideMsg.Pong -> w.u8(T_PONG).u64(msg.n)
            SideMsg.Bye -> w.u8(T_BYE)
            SideMsg.PairRequest -> w.u8(T_PAIR_REQUEST)
            is SideMsg.Paired -> w.u8(T_PAIRED).blob(msg.token)
            is SideMsg.KeyLog -> w.u8(T_KEY_LOG).string(msg.text)
            SideMsg.AreaRequest -> w.u8(T_AREA_REQUEST)
            is SideMsg.VideoArea -> w.u8(T_VIDEO_AREA).u16(msg.left).u16(msg.top).u16(msg.right).u16(msg.bottom)
        }
        return w.frame()
    }

    private class Writer {
        private val out = ByteArrayOutputStream()
        fun u8(v: Int) = apply { out.write(v and 0xff) }
        fun u16(v: Int) = apply { out.write(ByteBuffer.allocate(2).putShort(v.toShort()).array()) }
        fun u32(v: Int) = apply { out.write(ByteBuffer.allocate(4).putInt(v).array()) }
        fun u64(v: Long) = apply { out.write(ByteBuffer.allocate(8).putLong(v).array()) }
        fun bool(v: Boolean) = u8(if (v) 1 else 0)
        fun bytes(b: ByteArray) = apply { out.write(b) }
        fun blob(b: ByteArray) = u32(b.size).bytes(b)

        /** Strings longer than u16 are cut at a character boundary, as the agent does. */
        fun string(s: String) = apply {
            var b = s.toByteArray(StandardCharsets.UTF_8)
            if (b.size > 0xffff) {
                var end = 0xffff
                while (end > 0 && (b[end].toInt() and 0xc0) == 0x80) end--
                b = b.copyOf(end)
            }
            u16(b.size).bytes(b)
        }

        fun frame(): ByteArray {
            val body = out.toByteArray()
            return ByteBuffer.allocate(4 + body.size).putInt(body.size).put(body).array()
        }
    }
}

/** Splits a byte stream into side-channel messages. */
class SideDecoder {
    private var buf = ByteArray(0)
    private var len = 0

    fun push(bytes: ByteArray, off: Int = 0, count: Int = bytes.size - off) {
        if (len + count > buf.size) buf = buf.copyOf(maxOf(len + count, buf.size * 2, 1024))
        System.arraycopy(bytes, off, buf, len, count)
        len += count
    }

    /**
     * The next whole message, or null while one is still arriving. A message of a type this app
     * does not know (a newer key's) is skipped, as the key skips the app's: the link goes on.
     */
    fun next(): SideMsg? {
        while (true) {
            if (len < 4) return null
            val frameLen = ByteBuffer.wrap(buf, 0, 4).int.toLong() and 0xffff_ffffL
            if (frameLen > MAX_SIDE_FRAME) throw SideException("frame of $frameLen bytes exceeds the limit")
            val total = 4 + frameLen.toInt()
            if (len < total) return null
            val frame = buf.copyOfRange(4, total)
            System.arraycopy(buf, total, buf, 0, len - total)
            len -= total
            if (frame.isEmpty()) throw SideException("empty frame")
            val type = frame[0].toInt() and 0xff
            if (type !in KNOWN_TYPES) continue
            return decodeFrame(type, Reader(frame, 1))
        }
    }

    private class Reader(private val b: ByteArray, private var pos: Int) {
        val remaining get() = b.size - pos
        private fun need(n: Int) {
            if (remaining < n) throw SideException("truncated payload")
        }
        fun u8(): Int { need(1); return b[pos++].toInt() and 0xff }
        fun u16(): Int { need(2); return ByteBuffer.wrap(b, pos, 2).short.toInt().and(0xffff).also { pos += 2 } }
        fun u32(): Int { need(4); return ByteBuffer.wrap(b, pos, 4).int.also { pos += 4 } }
        fun u64(): Long { need(8); return ByteBuffer.wrap(b, pos, 8).long.also { pos += 8 } }
        fun bool(): Boolean = when (u8()) {
            0 -> false
            1 -> true
            else -> throw SideException("boolean is not 0 or 1")
        }
        fun bytes(n: Int): ByteArray { need(n); return b.copyOfRange(pos, pos + n).also { pos += n } }
        fun blob(): ByteArray {
            val n = u32().toLong() and 0xffff_ffffL
            if (n > remaining) throw SideException("truncated payload")
            return bytes(n.toInt())
        }
        fun string(): String {
            val raw = bytes(u16())
            return try {
                StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(raw)).toString()
            } catch (_: CharacterCodingException) {
                throw SideException("invalid UTF-8")
            }
        }
    }

    private fun <T> Array<T>.byWire(i: Int, what: String): T = getOrNull(i) ?: throw SideException("unknown $what")

    private fun decodeFrame(type: Int, r: Reader): SideMsg {
        val msg = when (type) {
            T_HELLO -> SideMsg.Hello(r.u16(), r.string())
            T_CHALLENGE -> SideMsg.Challenge(r.bytes(16))
            T_AUTH -> SideMsg.Auth(r.bytes(32))
            T_WELCOME -> SideMsg.Welcome(
                StreamOffer(
                    width = r.u32(), height = r.u32(), fps = r.u8(), density = r.u32(),
                    profileIdc = r.u8(), levelIdc = r.u8(), maxBitrateKbps = r.u32(),
                    audioSampleRate = r.u32(), audioChannels = r.u8(),
                ),
            )
            T_REJECT -> SideMsg.Reject(r.string())
            T_VIDEO -> SideMsg.Video(r.u64(), r.bool(), r.bool(), r.blob())
            T_AUDIO -> SideMsg.Audio(r.blob())
            T_TOUCH -> {
                val ts = r.u64()
                val kind = TouchKind.entries.toTypedArray().byWire(r.u8(), "touch kind")
                val index = r.u8()
                val count = r.u16()
                if (r.remaining < count * POINTER_LEN) throw SideException("pointer count exceeds payload")
                SideMsg.Touch(ts, kind, index, List(count) { Pointer(r.u32(), r.u32(), r.u32()) })
            }
            T_KEY -> SideMsg.Key(r.u32(), r.bool(), r.bool())
            T_STATUS -> SideMsg.Status(Mode.entries.toTypedArray().byWire(r.u8(), "mode"), r.bool(), r.bool(), r.bool())
            T_CONTROL -> SideMsg.Control(ControlCode.entries.toTypedArray().byWire(r.u8(), "control code"))
            T_SPEED -> SideMsg.Speed(r.u32().toLong() and 0xffff_ffffL)
            T_PING -> SideMsg.Ping(r.u64())
            T_PONG -> SideMsg.Pong(r.u64())
            T_BYE -> SideMsg.Bye
            T_PAIR_REQUEST -> SideMsg.PairRequest
            T_PAIRED -> SideMsg.Paired(r.blob())
            T_ANDROID_AUTO_VIEW -> SideMsg.AndroidAutoView(r.u16(), r.u16(), r.u16(), r.u16())
            T_KEY_LOG -> SideMsg.KeyLog(r.string())
            T_AREA_REQUEST -> SideMsg.AreaRequest
            T_VIDEO_AREA -> SideMsg.VideoArea(r.u16(), r.u16(), r.u16(), r.u16())
            else -> throw SideException("unknown message type $type")
        }
        if (r.remaining != 0) throw SideException("trailing bytes")
        return msg
    }
}
