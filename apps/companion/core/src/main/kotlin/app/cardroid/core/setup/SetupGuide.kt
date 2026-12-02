// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.setup

/** One step of the phone's setup, in the order the guide walks them. */
enum class Step {
    /** The safety terms. */
    Terms,

    /** Notifications: the app's status, and where the wireless-debugging pairing code is typed. */
    Notifications,

    /** Android 17's local-network permission: the app talks to the key over its Wi-Fi. */
    LocalNetwork,

    /** Developer options, which wireless debugging lives in. */
    DeveloperOptions,

    /** The one-time pairing with wireless debugging, so the app starts its helper by itself. */
    WirelessDebugging,

    /** The helper itself, running. */
    Helper,

    /** Optional: a Car Droid key (full screen), paired by itself on its Wi-Fi or with a QR code. */
    Key,

    /**
     * Car Droid among Android Auto's apps (any car with Android Auto, over USB or wireless):
     * required unless a Car Droid key is paired, which is a way to the car on its own.
     */
    AndroidAutoTile,

    /** Optional: signing in to the streaming services once, in Chrome. */
    Accounts,
}

/**
 * Optional steps. One way to the car is required and either is enough: Car Droid among Android
 * Auto's apps (any car with Android Auto), or a Car Droid key (full screen); the key never is.
 */
private fun SetupFacts.optional(step: Step): Boolean = when (step) {
    Step.Accounts, Step.Key -> true
    Step.AndroidAutoTile -> keyPaired
    else -> false
}

/** What the phone reports about each step. */
data class SetupFacts(
    val termsAccepted: Boolean = false,
    val notifications: Boolean = false,
    /** Null where Android has no local-network permission (before Android 17). */
    val localNetwork: Boolean? = null,
    val developerOptions: Boolean = false,
    val wirelessPaired: Boolean = false,
    val helper: Boolean = false,
    val keyPaired: Boolean = false,
    /** Android Auto has opened Car Droid's tile once, so its "Unknown sources" is on. */
    val androidAutoTile: Boolean = false,
    val accountsVisited: Boolean = false,
    /**
     * The phone is on an ordinary Wi-Fi with internet: Android offers wireless debugging only
     * there, not on the key's Wi-Fi (no internet) nor without Wi-Fi.
     */
    val ordinaryWifi: Boolean = true,
)

/** Where a step stands. */
enum class StepState {
    Done,

    /** The first required step left: the one the guide asks for now. */
    Next,

    /** A required step after the next one. */
    Later,

    /** An optional step not done. */
    Optional,

    /** A step this phone does not need. */
    NotNeeded,
}

data class StepView(val step: Step, val state: StepState)

/** The guide: every step with its state, the next one (null when setup is complete) and the count. */
data class Guide(
    val steps: List<StepView>,
    val next: Step?,
    val requiredLeft: Int,
    val requiredTotal: Int,
    /** The next step needs wireless debugging, which waits for an ordinary Wi-Fi. */
    val needsOrdinaryWifi: Boolean = false,
) {
    val complete: Boolean get() = next == null
}

/** The steps that talk to Android's wireless debugging. */
private val OVER_WIRELESS_DEBUGGING = setOf(Step.WirelessDebugging, Step.Helper)

private fun SetupFacts.done(step: Step): Boolean? = when (step) {
    Step.Terms -> termsAccepted
    Step.Notifications -> notifications
    Step.LocalNetwork -> localNetwork
    Step.DeveloperOptions -> developerOptions
    Step.WirelessDebugging -> wirelessPaired
    Step.Helper -> helper
    Step.Key -> keyPaired
    Step.AndroidAutoTile -> androidAutoTile
    Step.Accounts -> accountsVisited
}

/** The guide for [f]: required steps in order, the first one not done is next. */
fun guideOf(f: SetupFacts): Guide {
    var next: Step? = null
    var left = 0
    var total = 0
    val steps = Step.entries.map { step ->
        val done = f.done(step)
        val state = when {
            done == null -> StepState.NotNeeded
            done -> StepState.Done
            f.optional(step) -> StepState.Optional
            next == null -> StepState.Next.also { next = step }
            else -> StepState.Later
        }
        if (done != null && !f.optional(step)) {
            total++
            if (!done) left++
        }
        StepView(step, state)
    }
    return Guide(steps, next, left, total, needsOrdinaryWifi = next in OVER_WIRELESS_DEBUGGING && !f.ordinaryWifi)
}
