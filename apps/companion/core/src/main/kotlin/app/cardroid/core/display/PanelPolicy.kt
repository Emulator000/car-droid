// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.display

import app.cardroid.core.side.Mode

/** The power state of the phone's own display (display 0). */
enum class MainDisplay { ON, DOZE, OFF }

/** What the app does with the phone's wake state and its panel. */
enum class PanelAction {
    /** Hold the wake lock: the car display sleeps with the phone, and touches with it. */
    KeepAwake,

    /** Release the wake lock: the phone sleeps on its usual timeout. */
    LetSleep,

    /** Power the phone's panel off without putting the phone to sleep. */
    PanelOff,

    /** Give the phone its panel back. */
    PanelOn,

    /** The phone went to sleep (its power button): wake it. */
    WakeUp,
}

/**
 * While the car shows the mirror, the phone stays awake with its panel dark (and locked);
 * in Normal it is the phone's again; paused for driving, it may sleep but its panel never
 * lights up in the mount while the car moves.
 */
fun panelActions(mode: Mode?, main: MainDisplay, carDisplay: Boolean): List<PanelAction> = when {
    mode == Mode.Mirror && carDisplay && main == MainDisplay.ON -> listOf(PanelAction.KeepAwake, PanelAction.PanelOff)
    mode == Mode.Mirror && carDisplay -> listOf(PanelAction.WakeUp, PanelAction.KeepAwake, PanelAction.PanelOff)
    mode == Mode.PausedDriving && carDisplay -> listOf(PanelAction.LetSleep)
    else -> listOf(PanelAction.LetSleep, PanelAction.PanelOn)
}

/** The encoder runs only while the car shows the mirror. */
fun shouldEncode(mode: Mode?): Boolean = mode == Mode.Mirror
