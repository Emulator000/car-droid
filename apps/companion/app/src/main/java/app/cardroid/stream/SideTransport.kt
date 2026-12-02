// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.stream

import app.cardroid.core.side.SideCodec
import app.cardroid.core.side.SideDecoder
import app.cardroid.core.side.SideMsg
import java.io.BufferedOutputStream
import java.net.Socket
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

/**
 * The side-channel connection: a reader thread that
 * decodes the key's messages, and a writer thread with a queue. When the Wi-Fi is slow and
 * frames pile up, video other than keyframes is dropped and [send] says so, so the caller
 * can ask the encoder for a keyframe.
 */
class SideTransport(
    private val socket: Socket,
    private val onMessage: (SideMsg) -> Unit,
    private val onClosed: () -> Unit,
) {
    /** Encoded frames, each with whether it counts as queued video. */
    private val queue = LinkedBlockingQueue<Pair<ByteArray, Boolean>>()
    private val queuedVideo = AtomicInteger()
    private val closed = AtomicBoolean(false)

    init {
        thread(name = "cardroid-side-read", isDaemon = true) {
            val decoder = SideDecoder()
            val input = socket.getInputStream()
            val buf = ByteArray(64 * 1024)
            runCatching {
                while (!closed.get()) {
                    val n = input.read(buf)
                    if (n < 0) break
                    decoder.push(buf, 0, n)
                    while (true) onMessage(decoder.next() ?: break)
                }
            }
            close()
        }
        thread(name = "cardroid-side-write", isDaemon = true) {
            val out = BufferedOutputStream(socket.getOutputStream(), 64 * 1024)
            runCatching {
                while (!closed.get()) {
                    val (frame, video) = queue.take()
                    if (frame.isEmpty()) break
                    out.write(frame)
                    if (video) queuedVideo.decrementAndGet()
                    if (queue.isEmpty()) out.flush()
                }
            }
            close()
        }
    }

    /** Queues [msg]; false when a video frame was dropped because the link is behind. */
    fun send(msg: SideMsg): Boolean {
        if (closed.get()) return false
        val video = msg is SideMsg.Video && !msg.codecConfig
        if (video) {
            if (!(msg as SideMsg.Video).keyframe && queuedVideo.get() >= MAX_QUEUED_FRAMES) return false
            queuedVideo.incrementAndGet()
        }
        queue.put(SideCodec.encode(msg) to video)
        return true
    }

    fun close() {
        if (!closed.compareAndSet(false, true)) return
        queue.put(ByteArray(0) to false)
        runCatching { socket.close() }
        onClosed()
    }

    private companion object {
        /** About a second of video at 30 fps. */
        const val MAX_QUEUED_FRAMES = 30
    }
}
