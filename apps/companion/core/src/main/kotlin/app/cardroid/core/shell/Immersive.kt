// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

/**
 * Whether a window of [dump] (`dumpsys window <package>`) on [displayId] asks to hide the system
 * bars, as an app's full-screen video does, even on a display without bars. Android says it three
 * ways: from Android 14 the bars it wants hidden as "non-default-visibility types", on Android 13
 * each bar "invisible" among its "Requested visibilities", and on every version the old
 * system UI flags (`vsysui=`) of an app that still sets them (Chrome's video player). Both bars:
 * Samsung's Settings hides only its status bar in a short window, and is no video.
 */
fun hidesSystemBars(dump: String, displayId: Int): Boolean {
    var onDisplay = false
    for (line in dump.lineSequence()) {
        val t = line.trim()
        when {
            t.startsWith("Window #") -> onDisplay = false
            t.startsWith("mDisplayId=") -> onDisplay = t.substringAfter("mDisplayId=").substringBefore(' ').toIntOrNull() == displayId
            !onDisplay -> Unit
            t.startsWith("Requested non-default-visibility types:") -> {
                val types = t.substringAfter(':').split(' ').filter { it.isNotBlank() }
                if ("statusBars" in types && "navigationBars" in types) return true
            }
            t.startsWith("Requested visibilities:") -> {
                val hidden = t.substringAfter(':').split(',').map { it.trim() }
                    .filter { it.endsWith(": invisible") }
                    .map { it.substringBefore(':') }
                if ("ITYPE_STATUS_BAR" in hidden && "ITYPE_NAVIGATION_BAR" in hidden) return true
            }
            t.startsWith("vsysui=") -> {
                val flags = t.substringAfter('=').split(' ').filter { it.isNotBlank() }
                if ("FULLSCREEN" in flags && "HIDE_NAVIGATION" in flags) return true
            }
        }
    }
    return false
}
