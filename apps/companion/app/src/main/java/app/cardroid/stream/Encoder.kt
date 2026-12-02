// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.stream

import app.cardroid.debug.AppLog
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.view.Surface
import app.cardroid.core.display.EncoderSpec
import app.cardroid.core.display.bootTimeUs
import app.cardroid.core.side.SideMsg

/**
 * The hardware H.264 encoder the car display renders into. Its output goes to [sink] while
 * [encode] is on (the car shows the mirror; outside it the display is detached and nothing is
 * drawn); the codec configuration always does, so the key knows it before the mirror starts.
 * Timestamps move to the boot-time clock Android Auto's sound uses.
 */
class Encoder(spec: EncoderSpec, private val sink: (SideMsg.Video) -> Unit) {
    private val thread = HandlerThread("cardroid-encoder").apply { start() }
    private val codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
    val surface: Surface

    @Volatile private var on = false
    @Volatile private var config: ByteArray? = null

    /** When the last frame went to the car (elapsed realtime), null before the first one. */
    @Volatile private var lastFrameMs: Long? = null
    private val stillKeyframeMs = spec.stillKeyframeMs
    private val handler = Handler(thread.looper)

    /** A still screen sends nothing: a keyframe now and then keeps the car's picture alive. */
    private val stillWatch: Runnable = object : Runnable {
        override fun run() {
            val now = SystemClock.elapsedRealtime()
            if (on && app.cardroid.core.display.stillNeedsKeyframe(lastFrameMs, now, stillKeyframeMs)) {
                lastFrameMs = now
                requestKeyframe()
            }
            handler.postDelayed(this, STILL_CHECK_MS)
        }
    }

    init {
        codec.setCallback(object : MediaCodec.Callback() {
            override fun onInputBufferAvailable(codec: MediaCodec, index: Int) = Unit
            override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) = Unit
            override fun onError(codec: MediaCodec, e: MediaCodec.CodecException) {
                AppLog.e(TAG, "encoder", e)
            }

            override fun onOutputBufferAvailable(codec: MediaCodec, index: Int, info: MediaCodec.BufferInfo) {
                val bytes = runCatching {
                    val buf = codec.getOutputBuffer(index) ?: return@runCatching null
                    buf.position(info.offset)
                    buf.limit(info.offset + info.size)
                    ByteArray(info.size).also { buf.get(it) }
                }.getOrNull()
                codec.releaseOutputBuffer(index, false)
                if (bytes == null || bytes.isEmpty()) return
                if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
                    config = bytes
                    sink(SideMsg.Video(0, keyframe = false, codecConfig = true, data = bytes))
                } else if (on) {
                    lastFrameMs = SystemClock.elapsedRealtime()
                    val bootMinusMono = SystemClock.elapsedRealtimeNanos() - System.nanoTime()
                    sink(
                        SideMsg.Video(
                            bootTimeUs(info.presentationTimeUs, bootMinusMono, SoundDelaySetting.ms),
                            keyframe = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0,
                            codecConfig = false,
                            data = bytes,
                        ),
                    )
                }
            }
        }, Handler(thread.looper))
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, spec.width, spec.height).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
            setInteger(MediaFormat.KEY_BIT_RATE, spec.bitrateBps)
            setInteger(MediaFormat.KEY_FRAME_RATE, spec.fps)
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, spec.iFrameIntervalS)
            val modes = codec.codecInfo.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC).encoderCapabilities
            if (modes?.isBitrateModeSupported(spec.bitrateMode) == true) {
                setInteger(MediaFormat.KEY_BITRATE_MODE, spec.bitrateMode)
            } else {
                AppLog.w(TAG, "the encoder has no bitrate mode ${spec.bitrateMode}: its own")
            }
            setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, spec.repeatPreviousFrameUs)
            setInteger(MediaFormat.KEY_PROFILE, spec.profile)
            setInteger(MediaFormat.KEY_LEVEL, spec.level)
        }
        runCatching { codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE) }.onFailure {
            // Some encoders refuse an explicit level: let them pick within the profile.
            AppLog.w(TAG, "encoder refused profile/level ${spec.profile}/${spec.level}", it)
            format.removeKey(MediaFormat.KEY_LEVEL)
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        }
        surface = codec.createInputSurface()
        codec.start()
        handler.postDelayed(stillWatch, STILL_CHECK_MS)
    }

    /** Send frames (the car shows the mirror) or not. */
    fun encode(on: Boolean) {
        this.on = on
        if (on) {
            config?.let { sink(SideMsg.Video(0, keyframe = false, codecConfig = true, data = it)) }
            requestKeyframe()
        }
    }

    fun requestKeyframe() = params(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0)

    fun release() {
        handler.removeCallbacks(stillWatch)
        runCatching { codec.stop() }
        runCatching { codec.release() }
        surface.release()
        thread.quitSafely()
    }

    private fun params(key: String, value: Int) {
        runCatching { codec.setParameters(Bundle().apply { putInt(key, value) }) }
            .onFailure { AppLog.w(TAG, "encoder parameter $key", it) }
    }

    private companion object {
        const val TAG = "cardroid-encoder"

        /** How often the still picture is checked. */
        const val STILL_CHECK_MS = 500L
    }
}
