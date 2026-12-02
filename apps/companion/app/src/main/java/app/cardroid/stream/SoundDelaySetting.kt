// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.stream

import android.content.Context
import app.cardroid.core.display.soundDelayMs

/**
 * How long the car's picture waits for its sound, in ms (Settings → "Sound and picture"): for a
 * car whose sound comes out later than its picture. The encoder reads [ms] for every frame, so a
 * change takes effect at once.
 */
object SoundDelaySetting {
    private const val PREFS = "car-display"
    private const val KEY = "sound-delay-ms"

    /** The current value, read by the encoder ([load] it once the app starts). */
    @Volatile
    var ms: Int = soundDelayMs(null)
        private set

    fun load(context: Context): Int {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        ms = soundDelayMs(if (prefs.contains(KEY)) prefs.getInt(KEY, 0) else null)
        return ms
    }

    fun set(context: Context, value: Int) {
        ms = soundDelayMs(value)
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putInt(KEY, ms).apply()
    }
}
