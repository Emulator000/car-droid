// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

/**
 * Full screen an app takes by itself (it hides the system bars: a video, a song's wide player), and
 * the car's Back in it. The shell follows the app into it and Back brings the rail back; while the
 * app goes on hiding the bars, the shell does not follow it in again.
 *
 * Some apps close on Back from there instead of leaving their player. One seen doing so is in
 * [closers] (the app keeps them between drives): its full screen then ends without it hearing of Back.
 */
class OwnFullscreen(closers: Set<String> = emptySet()) {
    var closers: Set<String> = closers
        private set

    /** Apps whose full screen ended with Back and that still hide the bars, as far as known. */
    private val left = mutableSetOf<Int>()

    /** The app whose last Back was sent to it in its own full screen. */
    private var sentInFull: Int? = null

    /** The bars as [slot]'s app has them now: true when the shell goes (or stays) full screen with it. */
    fun takes(slot: Int, hidden: Boolean): Boolean {
        if (!hidden) left -= slot
        return hidden && slot !in left
    }

    /** Back ended the full screen [slot]'s app is in. */
    fun left(slot: Int) {
        left += slot
    }

    /** Whether Back goes to [pkg] in [slot]; [full]: the shell shows its own full screen now. */
    fun backReaches(slot: Int, pkg: String, full: Boolean): Boolean {
        val held = pkg in closers && (full || slot in left)
        sentInFull = slot.takeIf { full && !held }
        return !held
    }

    /** The last Back closed [pkg] in [slot], while it played: true when that is news to keep. */
    fun closedOnBack(slot: Int, pkg: String): Boolean {
        if (sentInFull != slot || pkg in closers) return false
        closers = closers + pkg
        return true
    }

    /** [slot] holds no app any more. */
    fun gone(slot: Int) {
        left -= slot
        if (sentInFull == slot) sentInFull = null
    }
}
