// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

/**
 * Whether a window of [dump] (`dumpsys window <package>`) on [displayId] asks to hide the system
 * bars, as an app's full-screen video does: Android lists the bars it wants hidden as
 * "non-default-visibility types", even on a display without bars. Both bars: Samsung's Settings
 * hides only its status bar in a short window, and is no video.
 */
fun hidesSystemBars(dump: String, displayId: Int): Boolean {
    var onDisplay = false
    for (line in dump.lineSequence()) {
        val t = line.trim()
        when {
            t.startsWith("Window #") -> onDisplay = false
            t.startsWith("mDisplayId=") -> onDisplay = t.substringAfter("mDisplayId=").substringBefore(' ').toIntOrNull() == displayId
            onDisplay && t.startsWith("Requested non-default-visibility types:") -> {
                val types = t.substringAfter(':').split(' ').filter { it.isNotBlank() }
                if ("statusBars" in types && "navigationBars" in types) return true
            }
        }
    }
    return false
}
