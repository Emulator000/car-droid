// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.debug

/**
 * The hidden switch of the debug page: ten quick taps on the version row turn it on, ten more
 * turn it off. A pause longer than [PAUSE_MS] starts the count again.
 */
class TapSwitch(on: Boolean, private val needed: Int = 10) {
    private var count = 0
    private var lastMs: Long? = null
    var on = on
        private set

    /** Taps still needed to switch. */
    val left: Int get() = needed - count

    /** A tap at [nowMs]; true when this tap switched. */
    fun tap(nowMs: Long): Boolean {
        val last = lastMs
        if (last != null && nowMs - last > PAUSE_MS) count = 0
        lastMs = nowMs
        count++
        if (count < needed) return false
        count = 0
        on = !on
        return true
    }

    companion object {
        const val PAUSE_MS = 1_500L
    }
}

/**
 * The last [capacity] lines of a log, for the debug page. Text comes in pieces that may end in
 * the middle of a line (the key's log is cut at 16 KB): an unfinished line waits for its end.
 */
class LogRing(private val capacity: Int = 3_000) {
    private val lines = ArrayDeque<String>()
    private val partial = StringBuilder()

    @Synchronized
    fun add(text: String) {
        partial.append(text)
        var start = 0
        while (true) {
            val nl = partial.indexOf("\n", start)
            if (nl < 0) break
            push(partial.substring(start, nl))
            start = nl + 1
        }
        partial.delete(0, start)
    }

    /** One whole line (the app's own log). */
    @Synchronized
    fun addLine(line: String) = push(line)

    private fun push(line: String) {
        lines.addLast(line)
        while (lines.size > capacity) lines.removeFirst()
    }

    @Synchronized
    fun lines(): List<String> = lines.toList()

    @Synchronized
    fun text(): String = lines.joinToString("") { "$it\n" }

    @Synchronized
    fun clear() {
        lines.clear()
        partial.setLength(0)
    }
}
