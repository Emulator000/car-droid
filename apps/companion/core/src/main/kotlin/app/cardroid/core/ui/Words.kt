// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.ui

/**
 * A sentence the core decides to show, by name: the app holds its words in each language (its
 * string resources, one per line, checked whole by the compiler where it maps them), so the core
 * stays plain Kotlin and says what to tell the user, the app how it reads.
 */
enum class Line {
    // The phone's main screen: a title and a line under it for each state.
    FinishSetup, HelperNotRunning,
    Off, TurnOnHint,
    KeyRefused, CheckKey,
    OnCar, ShowsInsideAndroidAuto, AppsOnCar,
    PausedDriving, CarMoving,
    Ready, ConnectedOpenInside, ConnectedShowOnCar,
    PairingWithKey, ConnectingToKey, KeepConnected,
    ReadyForCar, OpenAmongAndroidAutoApps,

    // A button pressed and not answered in time.
    KeyDidNotSwitch, KeyDidNotSwitchBack, DisplayDidNotStart, DisplayDidNotStop, HelperDidNotStart,

    // The car display service's notices.
    HelperNeeded, KeyRefusedBecause, HelperStopped,

    // A pairing code (QR) that cannot be read.
    NotPairingCode, PairingOtherVersion, PairingNoToken, PairingNoPort, PairingEmptyAddress,

    /** Words already in the user's language (the service's own): [Words.arg] as it is. */
    Said,
}

/** [line] with its one blank filled by [arg]: where the key is, why it refused; null where none. */
data class Words(val line: Line, val arg: String? = null)
