// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.display

import app.cardroid.core.side.StreamOffer

/**
 * The H.264 encoder's settings for an offer, with MediaCodec's constant values for the profile
 * and level (`MediaCodecInfo.CodecProfileLevel`), so the JVM tests need no Android classes.
 */
data class EncoderSpec(
    val width: Int,
    val height: Int,
    val fps: Int,
    val bitrateBps: Int,
    val profile: Int,
    val level: Int,
    /**
     * Android Auto's own rhythm over a cable: a keyframe at the start, on request
     * and every 1800 frames, a minute at 30 fps. The key puts Car Droid's frames into Android
     * Auto's stream; [Encoder.requestKeyframe] still gives one at once when the car needs it.
     */
    val iFrameIntervalS: Int = 60,
    /** A still screen still sends frames this often: Android Auto sends two tiny ones a second. */
    val repeatPreviousFrameUs: Long = 500_000,
    /**
     * A constant rate, as Android Auto's own: a variable one let keyframes of a still launcher
     * reach 135-185 KB at 800x480 (Android Auto's stay near 80 KB), and a strict head unit may
     * leave the projection right after such a picture shows.
     */
    val bitrateMode: Int = BITRATE_MODE_CBR,
    /**
     * A still picture still reaches the car this often (a keyframe asked for when the encoder sent
     * nothing): with a constant rate the encoder sends nothing for a still screen, and a strict
     * head unit may close the link (cutting the key's power) after about 17 s without a frame.
     */
    val stillKeyframeMs: Long = 2_000,
) {
    companion object {
        /** `MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR`. */
        const val BITRATE_MODE_CBR = 2

        private const val BASELINE = 1
        private const val MAIN = 2
        private const val HIGH = 8
        private const val LEVEL_31 = 0x200


        /**
         * Plenty for 1280x720 at 30 fps, and leaves room on the key's 2.4 GHz Wi-Fi; a smaller
         * car gets its share of it by pixels per second ([REFERENCE_PIXELS_PER_S]).
         */
        const val MAX_BITRATE_KBPS = 5000
        private const val REFERENCE_PIXELS_PER_S = 1280L * 720 * 30

        /**
         * What Android Auto itself sends an 800x480 car at 30 fps: a car's USB link is built for
         * Android Auto's rate, so performance mode takes this much per pixel and no more. A head
         * unit behind a car USB hub can carry this rate and still stall under 5-8 Mbit/s.
         */
        const val ANDROID_AUTO_KBPS = 2556
        private const val ANDROID_AUTO_PIXELS_PER_S = 800L * 480 * 30

        private val levels = mapOf(
            10 to 0x1, 11 to 0x4, 12 to 0x8, 13 to 0x10, 20 to 0x20, 21 to 0x40, 22 to 0x80,
            30 to 0x100, 31 to 0x200, 32 to 0x400, 40 to 0x800, 41 to 0x1000, 42 to 0x2000,
            50 to 0x4000, 51 to 0x8000, 52 to 0x10000,
        )

        /**
         * The car's own frame rate, the one it asked Android Auto for (60 where it offers it): the
         * key puts these frames into Android Auto's stream, whose own video pauses meanwhile.
         * [performance] (opt-in, battery no object): the bitrate Android Auto sends a screen of
         * that size; otherwise within [MAX_BITRATE_KBPS]. Either way the bitrate follows the car's
         * pixels per second and stays within the key's offer.
         */
        fun from(offer: StreamOffer, performance: Boolean = false): EncoderSpec {
            val fps = offer.fps
            val pixelsPerS = offer.width.toLong() * offer.height * fps
            val kbps = if (performance) {
                ANDROID_AUTO_KBPS * pixelsPerS / ANDROID_AUTO_PIXELS_PER_S
            } else {
                minOf(MAX_BITRATE_KBPS.toLong(), MAX_BITRATE_KBPS * pixelsPerS / REFERENCE_PIXELS_PER_S)
            }
            return EncoderSpec(
                width = offer.width,
                height = offer.height,
                fps = fps,
                bitrateBps = minOf(kbps, offer.maxBitrateKbps.toLong()).toInt() * 1000,
                profile = profileOf(offer.profileIdc),
                level = levels[offer.levelIdc] ?: LEVEL_31,
            )
        }

        private fun profileOf(profileIdc: Int) = when (profileIdc) {
            77 -> MAIN
            100 -> HIGH
            else -> BASELINE
        }
    }
}

/**
 * A frame's MediaCodec timestamp (monotonic, from the display's surface) in the phone's
 * boot-time clock, which Android Auto stamps its sound with: [bootMinusMonotonicNs] is
 * `SystemClock.elapsedRealtimeNanos() - System.nanoTime()`, fixed while the phone is awake.
 */
fun bootTimeUs(presentationTimeUs: Long, bootMinusMonotonicNs: Long, soundDelayMs: Int = 0): Long =
    presentationTimeUs + bootMinusMonotonicNs / 1000 + soundDelayMs * 1000L

/**
 * How long the picture waits for a car whose sound comes out later than its picture, in ms: the
 * key holds each picture until Android Auto's sound reaches its stamp, so a picture stamped this
 * much later waits this much longer, and only while sound plays. The user's setting ([raw], null:
 * not set) in steps of [SOUND_DELAY_STEP_MS] up to [SOUND_DELAY_MAX_MS] (the key holds a picture
 * a second at most).
 */
fun soundDelayMs(raw: Int?): Int {
    val ms = raw ?: return SOUND_DELAY_DEFAULT_MS
    val steps = Math.round(ms.toDouble() / SOUND_DELAY_STEP_MS).toInt()
    return (steps * SOUND_DELAY_STEP_MS).coerceIn(0, SOUND_DELAY_MAX_MS)
}

const val SOUND_DELAY_STEP_MS = 50
const val SOUND_DELAY_MAX_MS = 800

/** Some head units play their sound about half a second after the picture. */
const val SOUND_DELAY_DEFAULT_MS = 500

/** The encoder sent its last frame at [lastFrameMs] (null: none yet): a keyframe is due at [nowMs]. */
fun stillNeedsKeyframe(lastFrameMs: Long?, nowMs: Long, everyMs: Long): Boolean =
    lastFrameMs != null && nowMs - lastFrameMs >= everyMs
