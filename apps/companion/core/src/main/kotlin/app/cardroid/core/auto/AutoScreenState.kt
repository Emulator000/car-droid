// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.auto

/** What Car Droid shows when opened from Android Auto's launcher. */
enum class AutoScreenState {
    /** The car shell in Android Auto's map area. */
    ShowShell,

    /** The helper is not running: how to start it (Car Droid on the phone, on an ordinary Wi-Fi). */
    NeedsHelper,

    /** A Car Droid key is in the car: Car Droid is full screen there, not in a smaller copy. */
    KeyFullScreen,

    /** Android Auto gives no taps on a car without a touchscreen: Car Droid says so. */
    NoTouchscreen,

    /** A key may still link (KeyWatch): no shell until that settles, never two at once. */
    Waiting,
}

/**
 * [insideWithKey]: the user's choice to see Car Droid inside Android Auto even with a Car Droid
 * key in the car (the key path then builds no display). [keyDisplay]: the key path's car display
 * still exists; one car shell per process, so this one waits for it to go.
 */
fun autoScreenState(
    insideWithKey: Boolean,
    keyDisplay: Boolean,
    helperRunning: Boolean,
    key: KeyPresence,
    touchscreen: Boolean,
): AutoScreenState = when {
    key == KeyPresence.Here && !insideWithKey -> AutoScreenState.KeyFullScreen
    !touchscreen -> AutoScreenState.NoTouchscreen
    !helperRunning -> AutoScreenState.NeedsHelper
    keyDisplay -> AutoScreenState.Waiting
    key == KeyPresence.Unsure && !insideWithKey -> AutoScreenState.Waiting
    else -> AutoScreenState.ShowShell
}
