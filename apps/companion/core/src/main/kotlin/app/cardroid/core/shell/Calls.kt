// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

/**
 * What the launcher's phone button opens: the recent calls of the phone's own dialer. Android
 * asks for a call history with a VIEW of the calls' type ([CALL_HISTORY_TYPE]), which every
 * dialer that shows one answers; no dialer is named here, so any phone works the same way.
 */
sealed interface CallsTarget {
    /** The call history, through Android's request for it, in [component] (package/class). */
    data class History(val component: String) : CallsTarget

    /** The dialer itself, when it does not answer that request. */
    data class Dialer(val component: String) : CallsTarget
}

/** The type Android's request for the call history views (`CallLog.Calls.CONTENT_TYPE`). */
const val CALL_HISTORY_TYPE = "vnd.android.cursor.dir/calls"

/**
 * The phone button's target, from the apps answering the call-history request ([historyApps],
 * components in Android's order), the phone's default dialer ([defaultDialer], a package) and
 * that dialer's launcher activity ([dialerLauncher]): the default dialer's history first, then the
 * default dialer itself, then any app's history.
 */
fun callsTarget(historyApps: List<String>, defaultDialer: String?, dialerLauncher: String?): CallsTarget? {
    if (defaultDialer != null) {
        historyApps.firstOrNull { it.substringBefore('/') == defaultDialer }?.let { return CallsTarget.History(it) }
        dialerLauncher?.let { return CallsTarget.Dialer(it) }
    }
    return historyApps.firstOrNull()?.let { CallsTarget.History(it) }
}
