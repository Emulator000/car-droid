// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.auto

/**
 * Whether the car moves, from the speed Android Auto reports (Car Droid inside Android Auto, where
 * no key of ours reads the car's sensors). The rule is the key agent's, in
 * `crates/cardroid-keyagent/src/policy.rs`: moving at once from [MOVING_FROM_MPS]; stopped only
 * after [STOPPED_FOR_MS] below [STOPPED_BELOW_MPS]; between the two the last decision holds. No
 * reading, or one older than [STALE_MS], is unknown, and unknown counts as moving.
 */
class DrivingWatch {
    private var lastReadingMs: Long? = null
    private var stoppedSinceMs: Long? = null
    private var stopped = false

    /** A speed reading in m/s at [nowMs]; null when the car reports none. */
    fun speed(mps: Float?, nowMs: Long) {
        if (mps == null) {
            lastReadingMs = null
            stoppedSinceMs = null
            stopped = false
            return
        }
        lastReadingMs = nowMs
        when {
            mps >= MOVING_FROM_MPS -> {
                stopped = false
                stoppedSinceMs = null
            }
            mps < STOPPED_BELOW_MPS -> if (stoppedSinceMs == null) stoppedSinceMs = nowMs
            else -> stoppedSinceMs = null
        }
    }

    /** Whether the car counts as moving at [nowMs]. */
    fun moving(nowMs: Long): Boolean {
        val last = lastReadingMs ?: return true
        if (nowMs - last > STALE_MS) return true
        val since = stoppedSinceMs
        if (since != null && nowMs - since >= STOPPED_FOR_MS) stopped = true
        return !stopped
    }

    companion object {
        const val MOVING_FROM_MPS = 1.4f
        const val STOPPED_BELOW_MPS = 0.5f
        const val STOPPED_FOR_MS = 3_000L
        const val STALE_MS = 5_000L
    }
}

/**
 * Car Droid's picture pauses while the car moves, unless the user accepted passenger use
 * (AGENTS.md rule 6: a deliberate choice, never a default).
 */
fun picturePaused(moving: Boolean, passengerMode: Boolean): Boolean = moving && !passengerMode
