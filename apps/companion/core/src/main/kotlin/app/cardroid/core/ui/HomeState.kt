// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.ui

import app.cardroid.core.side.Mode

/** Where the link to the key stands. */
enum class Link { Stopped, Looking, Connecting, Pairing, Connected, Refused }

/** What the user can do from the phone's screen. */
enum class Action { SetUp, TurnOn, TurnOff, ShowOnCar, BackToAndroidAuto, TryAgain }

/** A button the user pressed, waiting for the key (or the service) to answer. */
data class Pending(val action: Action, val sinceMs: Long)

/** Everything the car display service reports, kept current while it runs. */
data class Status(
    val running: Boolean = false,
    val helper: Boolean = false,
    val link: Link = Link.Stopped,
    /** "the key on this Wi-Fi" or "the agent at <host>". */
    val where: String? = null,
    val mode: Mode? = null,
    /** The car display's size while it exists. */
    val display: String? = null,
    /** A real problem, in words for the user. */
    val problem: String? = null,
    /** Why the key is not reached yet, while that is still normal. */
    val detail: String? = null,
    val pending: Pending? = null,
    /** The user's choice: Car Droid inside Android Auto even with a Car Droid key (no full screen). */
    val insideAndroidAuto: Boolean = false,
    /** Car Droid shows inside Android Auto now (its car app, on any car with Android Auto). */
    val insideAndroidAutoNow: Boolean = false,
)

/**
 * Car Droid's phone screen stays out of the phone's recent apps while Car Droid is on the car
 * (inside Android Auto, or a key connected), as Android Auto keeps out of them: a swipe or "Close
 * all" there cannot close it by mistake. Off the car it is listed as any app (setup moves between
 * it and Android's settings).
 */
fun phoneScreenHidden(s: Status) = s.insideAndroidAutoNow || s.link == Link.Connected

/** The phone screen's state, one at a time. */
enum class Phase { Setup, Off, Looking, Ready, OnCar, Paused, Problem }

/** What the phone's screen shows: a title, a line, one main action, and whether it is busy. */
data class Home(
    val phase: Phase,
    val title: Words,
    val subtitle: Words,
    val primary: Action,
    val secondary: Action? = null,
    val busy: Boolean = false,
    val problem: Words? = null,
    /** Why the key is not reached yet, in the service's words. */
    val detail: String? = null,
)

/** How long a pressed button waits for the key before the screen says it did not answer. */
const val PENDING_TIMEOUT_MS = 8_000L

private fun Pending.answered(s: Status): Boolean = when (action) {
    Action.ShowOnCar -> s.mode == Mode.Mirror || s.mode == Mode.PausedDriving
    Action.BackToAndroidAuto -> s.mode != Mode.Mirror && s.mode != Mode.PausedDriving
    Action.TurnOn, Action.TryAgain -> s.running && s.link != Link.Stopped && s.link != Link.Refused
    Action.TurnOff -> !s.running
    Action.SetUp -> s.helper
}

private fun Action.unanswered(): Words = Words(
    when (this) {
        Action.ShowOnCar -> Line.KeyDidNotSwitch
        Action.BackToAndroidAuto -> Line.KeyDidNotSwitchBack
        Action.TurnOn, Action.TryAgain -> Line.DisplayDidNotStart
        Action.TurnOff -> Line.DisplayDidNotStop
        Action.SetUp -> Line.HelperDidNotStart
    },
)

private fun said(text: String?) = text?.let { Words(Line.Said, it) }

/** The phone screen for [s] at [nowMs]. */
fun homeOf(s: Status, nowMs: Long): Home {
    val base = when {
        !s.helper -> Home(
            Phase.Setup,
            Words(Line.FinishSetup),
            Words(Line.HelperNotRunning),
            Action.SetUp,
            secondary = if (s.running) Action.TurnOff else null,
        )
        !s.running -> Home(Phase.Off, Words(Line.Off), Words(Line.TurnOnHint), Action.TurnOn)
        s.link == Link.Refused -> Home(Phase.Problem, Words(Line.KeyRefused), Words(Line.CheckKey), Action.TryAgain, Action.TurnOff)
        s.insideAndroidAutoNow && s.mode != Mode.Mirror && s.mode != Mode.PausedDriving ->
            Home(Phase.OnCar, Words(Line.OnCar), Words(Line.ShowsInsideAndroidAuto), Action.TurnOff)
        s.link == Link.Connected -> when (s.mode) {
            Mode.Mirror -> Home(Phase.OnCar, Words(Line.OnCar), Words(Line.AppsOnCar), Action.BackToAndroidAuto, Action.TurnOff)
            Mode.PausedDriving -> Home(Phase.Paused, Words(Line.PausedDriving), Words(Line.CarMoving), Action.BackToAndroidAuto, Action.TurnOff)
            // The blank is where the key is (the app says "the key" when the service does not know).
            else -> if (s.insideAndroidAuto) {
                Home(Phase.Ready, Words(Line.Ready), Words(Line.ConnectedOpenInside, s.where), Action.TurnOff)
            } else {
                Home(Phase.Ready, Words(Line.Ready), Words(Line.ConnectedShowOnCar, s.where), Action.ShowOnCar, Action.TurnOff)
            }
        }
        // A key being reached: a short wait.
        s.link == Link.Pairing || s.link == Link.Connecting -> Home(
            Phase.Looking,
            Words(if (s.link == Link.Pairing) Line.PairingWithKey else Line.ConnectingToKey),
            Words(Line.KeepConnected),
            Action.TurnOff,
            busy = true,
        )
        // No key in reach: normal, a key is optional. Any car with Android Auto works.
        else -> Home(Phase.Looking, Words(Line.ReadyForCar), Words(Line.OpenAmongAndroidAutoApps), Action.TurnOff)
    }.let { h ->
        // During setup the guide says what to do; the service's own complaints would only repeat it.
        if (h.phase == Phase.Setup) h.copy(problem = null, detail = null) else h.copy(problem = said(s.problem), detail = s.detail)
    }
    val p = s.pending ?: return base
    if (p.answered(s)) return base
    return if (nowMs - p.sinceMs < PENDING_TIMEOUT_MS) {
        base.copy(primary = p.action, busy = true)
    } else {
        base.copy(problem = p.action.unanswered())
    }
}
