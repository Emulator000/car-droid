// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.ui

import android.content.Context
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import app.cardroid.R
import app.cardroid.core.ui.Action
import app.cardroid.core.ui.Line
import app.cardroid.core.ui.Words

/** The string resource of [this] line (strings_home.xml); [Line.Said] has none, its words come as they are. */
@StringRes
private fun Line.res(): Int = when (this) {
    Line.FinishSetup -> R.string.home_finish_setup
    Line.HelperNotRunning -> R.string.home_helper_not_running
    Line.Off -> R.string.home_off
    Line.TurnOnHint -> R.string.home_turn_on_hint
    Line.KeyRefused -> R.string.home_key_refused
    Line.CheckKey -> R.string.home_check_key
    Line.OnCar -> R.string.home_on_car
    Line.ShowsInsideAndroidAuto -> R.string.home_shows_inside_android_auto
    Line.AppsOnCar -> R.string.home_apps_on_car
    Line.PausedDriving -> R.string.home_paused_driving
    Line.CarMoving -> R.string.home_car_moving
    Line.Ready -> R.string.home_ready
    Line.ConnectedOpenInside -> R.string.home_connected_open_inside
    Line.ConnectedShowOnCar -> R.string.home_connected_show_on_car
    Line.PairingWithKey -> R.string.home_pairing_with_key
    Line.ConnectingToKey -> R.string.home_connecting_to_key
    Line.KeepConnected -> R.string.home_keep_connected
    Line.ReadyForCar -> R.string.home_ready_for_car
    Line.OpenAmongAndroidAutoApps -> R.string.home_open_among_android_auto_apps
    Line.KeyDidNotSwitch -> R.string.home_key_did_not_switch
    Line.KeyDidNotSwitchBack -> R.string.home_key_did_not_switch_back
    Line.DisplayDidNotStart -> R.string.home_display_did_not_start
    Line.DisplayDidNotStop -> R.string.home_display_did_not_stop
    Line.HelperDidNotStart -> R.string.home_helper_did_not_start
    Line.HelperNeeded -> R.string.home_helper_needed
    Line.KeyRefusedBecause -> R.string.home_key_refused_because
    Line.HelperStopped -> R.string.home_helper_stopped
    Line.NotPairingCode -> R.string.home_not_pairing_code
    Line.PairingOtherVersion -> R.string.home_pairing_other_version
    Line.PairingNoToken -> R.string.home_pairing_no_token
    Line.PairingNoPort -> R.string.home_pairing_no_port
    Line.PairingEmptyAddress -> R.string.home_pairing_empty_address
    Line.Said -> 0
}

/** [this] in the user's language, outside a composable (a notification, the status board). */
fun Words.text(context: Context): String = when (line) {
    Line.Said -> arg.orEmpty()
    Line.ConnectedOpenInside, Line.ConnectedShowOnCar -> context.getString(line.res(), arg ?: context.getString(R.string.home_the_key))
    Line.KeyRefusedBecause -> context.getString(line.res(), arg.orEmpty())
    else -> context.getString(line.res())
}

/** [this] in the user's language. */
@Composable
fun Words.text(): String = when (line) {
    Line.Said -> arg.orEmpty()
    Line.ConnectedOpenInside, Line.ConnectedShowOnCar -> stringResource(line.res(), arg ?: stringResource(R.string.home_the_key))
    Line.KeyRefusedBecause -> stringResource(line.res(), arg.orEmpty())
    else -> stringResource(line.res())
}

/** The main screen's button for [this] action. */
@Composable
fun Action.label(): String = stringResource(
    when (this) {
        Action.SetUp -> R.string.home_action_set_up
        Action.TurnOn -> R.string.home_action_turn_on
        Action.TurnOff -> R.string.home_action_turn_off
        Action.ShowOnCar -> R.string.home_action_show_on_car
        Action.BackToAndroidAuto -> R.string.home_action_back_to_android_auto
        Action.TryAgain -> R.string.home_action_try_again
    },
)
