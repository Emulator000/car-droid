// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.side

/** Version of the side-channel protocol sent in [SideMsg.Hello]. */
const val SIDE_VERSION = 1

/** Largest accepted frame (type byte plus payload). */
const val MAX_SIDE_FRAME = 4 * 1024 * 1024

/**
 * The stream the key asks for: the car's video size and frame rate, the H.264 profile and
 * level, the bitrate ceiling and the PCM format. Unsigned wire integers are kept bit for bit.
 */
data class StreamOffer(
    val width: Int,
    val height: Int,
    val fps: Int,
    val density: Int,
    val profileIdc: Int,
    val levelIdc: Int,
    val maxBitrateKbps: Int,
    val audioSampleRate: Int,
    val audioChannels: Int,
    /**
     * The part of the video the car shows ([SideMsg.VideoArea]); null: all of it (a key that
     * does not tell). Not part of `Welcome` on the wire.
     */
    val area: ShownArea? = null,
)

/** The part of the offer's video the car shows, in its pixels: the video less the car's margins. */
data class ShownArea(val left: Int, val top: Int, val right: Int, val bottom: Int) {
    val width get() = right - left
    val height get() = bottom - top
}

/** One touch point, in the pixels of the video the car shows (the offer's size). */
data class Pointer(val id: Int, val x: Int, val y: Int)

/** Wire order matches the agent's `TouchKind`. */
enum class TouchKind { Down, Up, Move, PointerDown, PointerUp }

/** Wire order matches the agent's `ControlCode`. */
/**
 * Wire order matches the agent's `ControlCode`. [KeyLogOn]: the key sends its log (its black box,
 * then its lines as they come) in [SideMsg.KeyLog] until [KeyLogOff], for the debug page.
 */
enum class ControlCode { StartMirror, StopMirror, RequestKeyframe, KeepAndroidAuto, ReleaseAndroidAuto, KeyLogOn, KeyLogOff }

/** Wire order matches the agent's `Mode`. */
enum class Mode { Normal, Mirror, PausedDriving }

/** A side-channel message (`crates/cardroid-keyagent/src/side.rs`, version 1). */
sealed interface SideMsg {
    data class Hello(val version: Int, val client: String) : SideMsg

    class Challenge(val nonce: ByteArray) : SideMsg {
        override fun equals(other: Any?) = other is Challenge && nonce.contentEquals(other.nonce)
        override fun hashCode() = nonce.contentHashCode()
        override fun toString() = "Challenge(${nonce.size} bytes)"
    }

    class Auth(val mac: ByteArray) : SideMsg {
        override fun equals(other: Any?) = other is Auth && mac.contentEquals(other.mac)
        override fun hashCode() = mac.contentHashCode()
        override fun toString() = "Auth(${mac.size} bytes)"
    }

    data class Welcome(val offer: StreamOffer) : SideMsg

    data class Reject(val reason: String) : SideMsg

    /**
     * An access unit (Annex B), or the codec configuration. [timestampUs] is the phone's
     * boot-time clock in microseconds (`elapsedRealtime`), the clock Android Auto stamps its
     * sound with, so the agent can hold the picture to the sound.
     */
    class Video(val timestampUs: Long, val keyframe: Boolean, val codecConfig: Boolean, val data: ByteArray) : SideMsg {
        override fun equals(other: Any?) =
            other is Video && timestampUs == other.timestampUs && keyframe == other.keyframe &&
                codecConfig == other.codecConfig && data.contentEquals(other.data)

        override fun hashCode() = (timestampUs.hashCode() * 31 + data.contentHashCode()) * 4 +
            (if (keyframe) 2 else 0) + (if (codecConfig) 1 else 0)

        override fun toString() = "Video(ts=$timestampUs, key=$keyframe, config=$codecConfig, ${data.size} bytes)"
    }

    class Audio(val pcm: ByteArray) : SideMsg {
        override fun equals(other: Any?) = other is Audio && pcm.contentEquals(other.pcm)
        override fun hashCode() = pcm.contentHashCode()
        override fun toString() = "Audio(${pcm.size} bytes)"
    }

    /**
     * Key → companion: the car's touches during the mirror. Companion → key: a touch on Android
     * Auto's map in the launcher, on the spot of Android Auto's picture, which the key hands to
     * Android Auto (drawing behind the mirror) as the car's.
     */
    data class Touch(val timestampUs: Long, val kind: TouchKind, val actionIndex: Int, val pointers: List<Pointer>) : SideMsg

    data class Key(val keycode: Int, val down: Boolean, val longpress: Boolean) : SideMsg

    data class Status(val mode: Mode, val mirrorAllowed: Boolean, val driving: Boolean, val night: Boolean) : SideMsg

    data class Control(val code: ControlCode) : SideMsg

    data class Speed(val mmPerS: Long) : SideMsg

    /**
     * Companion → key: the part of Android Auto's picture the launcher shows (its map in a
     * window), in the video's pixels; the whole picture when it shows all of it or none. The key
     * tells Android Auto, drawing behind the mirror, that the rest is covered, so the map keeps its
     * cards and buttons in the shown part.
     */
    data class AndroidAutoView(val left: Int, val top: Int, val right: Int, val bottom: Int) : SideMsg

    data class Ping(val n: Long) : SideMsg

    data class Pong(val n: Long) : SideMsg

    data object Bye : SideMsg

    /** Sent instead of [Auth] by an app without a token: asks a key with `auto_pair` for it. */
    data object PairRequest : SideMsg

    /** Key → app, after [ControlCode.KeyLogOn]: lines of the key's log, each ending in a newline. */
    data class KeyLog(val text: String) : SideMsg

    /**
     * App → key, once authenticated: which part of the video does the car show? A key that knows
     * answers with [VideoArea] after [Welcome]; an older one skips the question.
     */
    data object AreaRequest : SideMsg

    /**
     * Key → app, answering [AreaRequest]: the part of the offer's video the car shows, in its
     * pixels (the car's margins left out). The car's touches land in it.
     */
    data class VideoArea(val left: Int, val top: Int, val right: Int, val bottom: Int) : SideMsg

    /** The key's token, answering [PairRequest]; the app stores it and sends [Auth]. */
    class Paired(val token: ByteArray) : SideMsg {
        override fun equals(other: Any?) = other is Paired && token.contentEquals(other.token)
        override fun hashCode() = token.contentHashCode()
        override fun toString() = "Paired(${token.size}-byte token)"
    }
}

/** A frame that cannot be decoded; the connection should be closed. */
class SideException(val reason: String) : Exception(reason)
