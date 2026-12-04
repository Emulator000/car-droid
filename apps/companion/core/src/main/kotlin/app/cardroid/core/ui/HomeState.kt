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
    val title: String,
    val subtitle: String,
    val primary: Action,
    val secondary: Action? = null,
    val busy: Boolean = false,
    val problem: String? = null,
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

private fun Action.unanswered(): String = when (this) {
    Action.ShowOnCar -> "The key did not switch the car's screen. Hold the car screen's corner, or try again."
    Action.BackToAndroidAuto -> "The key did not switch back. Hold the car screen's corner to return to Android Auto."
    Action.TurnOn, Action.TryAgain -> "The car display did not start. Try again."
    Action.TurnOff -> "The car display did not stop. Try again."
    Action.SetUp -> "The helper did not start. Try the setup again."
}

/** The phone screen for [s] at [nowMs]. */
fun homeOf(s: Status, nowMs: Long): Home {
    val base = when {
        !s.helper -> Home(
            Phase.Setup,
            "Finish setting up",
            "The app's helper is not running. It lets the car display show your apps and take the car's touches.",
            Action.SetUp,
            secondary = if (s.running) Action.TurnOff else null,
        )
        !s.running -> Home(Phase.Off, "Car Droid is off", "Turn it on: it keeps its helper running for the car, inside Android Auto or with a Car Droid key.", Action.TurnOn)
        s.link == Link.Refused -> Home(Phase.Problem, "The key refused the app", "Check the key, then try again.", Action.TryAgain, Action.TurnOff, problem = s.problem)
        s.insideAndroidAutoNow && s.mode != Mode.Mirror && s.mode != Mode.PausedDriving ->
            Home(Phase.OnCar, "On the car", "Car Droid shows inside Android Auto.", Action.TurnOff)
        s.link == Link.Connected -> when (s.mode) {
            Mode.Mirror -> Home(Phase.OnCar, "On the car", "Your apps show on the car's screen. Hold its corner to return to Android Auto.", Action.BackToAndroidAuto, Action.TurnOff)
            Mode.PausedDriving -> Home(Phase.Paused, "Paused while driving", "The car is moving: video waits until it stops.", Action.BackToAndroidAuto, Action.TurnOff)
            else -> if (s.insideAndroidAuto) {
                Home(Phase.Ready, "Ready", "Connected to ${s.where ?: "the key"}. Car Droid opens inside Android Auto: tap it among Android Auto's apps.", Action.TurnOff)
            } else {
                Home(Phase.Ready, "Ready", "Connected to ${s.where ?: "the key"}. Show your apps on the car, or hold the car screen's corner.", Action.ShowOnCar, Action.TurnOff)
            }
        }
        // A key being reached: a short wait.
        s.link == Link.Pairing || s.link == Link.Connecting -> Home(
            Phase.Looking,
            if (s.link == Link.Pairing) "Pairing with the key…" else "Connecting to the key…",
            "Keep the phone connected to the key (wireless Android Auto).",
            Action.TurnOff,
            busy = true,
        )
        // No key in reach: normal, a key is optional. Any car with Android Auto works.
        else -> Home(
            Phase.Looking,
            "Ready for the car",
            "In the car, open Car Droid among Android Auto's apps (USB or wireless). A Car Droid key, if you have one, gives it the whole screen.",
            Action.TurnOff,
        )
    }.let { h ->
        // During setup the guide says what to do; the service's own complaints would only repeat it.
        if (h.phase == Phase.Setup) h.copy(problem = null, detail = null) else h.copy(problem = s.problem, detail = s.detail)
    }
    val p = s.pending ?: return base
    if (p.answered(s)) return base
    return if (nowMs - p.sinceMs < PENDING_TIMEOUT_MS) {
        base.copy(primary = p.action, busy = true)
    } else {
        base.copy(problem = p.action.unanswered())
    }
}
