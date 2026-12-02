// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.auto

import app.cardroid.core.ui.Link

/** Whether a Car Droid key is in this car, as far as Car Droid can tell yet. */
enum class KeyPresence { Here, Away, Unsure }

/**
 * A Car Droid key in the car, from the key link over time, for Car Droid inside Android Auto: a
 * linked key shows Car Droid full screen, so the car app must not start a second car shell while
 * the link may still come. The car app may look as little as 20 ms before the key links, and two
 * shells in one process bring the app down.
 *
 * Linked: here at once. Looking for the key (or connecting, pairing): unsure, away after
 * [LOOKING_MS] (a key paired once, another car). No link (stopped, refused): unsure for
 * [SETTLE_MS] after the later of [begin] and the last change, then away.
 */
class KeyWatch {
    private var beganMs = 0L
    private var link = Link.Stopped
    private var linkSinceMs = 0L

    /** The car app's screen began, or the helper came (the key service starts with it). */
    fun begin(nowMs: Long) {
        beganMs = nowMs
    }

    fun link(l: Link, nowMs: Long) {
        if (l == link) return
        link = l
        linkSinceMs = nowMs
    }

    fun presence(nowMs: Long): KeyPresence = when (link) {
        Link.Connected -> KeyPresence.Here
        Link.Looking, Link.Connecting, Link.Pairing ->
            if (nowMs - linkSinceMs >= LOOKING_MS) KeyPresence.Away else KeyPresence.Unsure
        Link.Stopped, Link.Refused ->
            if (nowMs - maxOf(beganMs, linkSinceMs) >= SETTLE_MS) KeyPresence.Away else KeyPresence.Unsure
    }

    companion object {
        const val SETTLE_MS = 2_000L
        const val LOOKING_MS = 6_000L
    }
}
