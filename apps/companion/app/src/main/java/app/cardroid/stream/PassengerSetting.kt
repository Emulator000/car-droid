// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.stream

import android.content.Context

/**
 * Passenger use, for Car Droid inside Android Auto (with no key of ours to hold the key's own
 * setting): on only once the user has accepted it, in a question of its own (AGENTS.md rule 6).
 * While it is off, Car Droid's picture pauses as the car moves.
 */
object PassengerSetting {
    private const val PREFS = "car-display"
    private const val KEY = "passenger"
    private const val ASKED = "passenger-asked"

    fun on(context: Context) = prefs(context).getBoolean(KEY, false)

    /** Whether the user has answered the question (either way). */
    fun asked(context: Context) = prefs(context).getBoolean(ASKED, false)

    /** The user's answer: accepted turns passenger use on, declined leaves it off. */
    fun answer(context: Context, accepted: Boolean) {
        prefs(context).edit().putBoolean(KEY, accepted).putBoolean(ASKED, true).apply()
    }

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
