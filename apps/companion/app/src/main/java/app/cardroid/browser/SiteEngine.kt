// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.browser

import android.content.Context
import androidx.core.content.edit

/** Services the car browser learned to hand to Chrome's engine (their player needs protected decoding). */
object SiteEngine {
    private const val PREFS = "site-engine"

    fun needsChrome(context: Context, host: String) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(host, false)

    fun learnNeedsChrome(context: Context, host: String) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putBoolean(host, true) }
    }
}
