// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.debug

import android.content.Context
import android.util.Log
import app.cardroid.BuildConfig
import app.cardroid.core.debug.LogRing
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.CopyOnWriteArrayList

/**
 * The app's log. Warnings and errors always reach logcat. Routine lines cost nothing unless the
 * build is a debug build or the user turned debug logging on (the debug page): the message is
 * not even built then, so release and staging builds spend nothing on it while streaming.
 * While on, every line also goes to [ring], which the debug page shows live.
 */
object AppLog {
    @Volatile
    var on: Boolean = BuildConfig.DEBUG
        private set

    val ring = LogRing()
    private val listeners = CopyOnWriteArrayList<() -> Unit>()
    private val clock = ThreadLocal.withInitial { SimpleDateFormat("HH:mm:ss.SSS", Locale.ROOT) }

    /** Reads the user's choice; any entry point may call it, more than once. */
    fun init(context: Context) {
        on = BuildConfig.DEBUG || DebugSettings.logging(context)
    }

    /** The debug page's switch (debug builds log anyway). */
    fun set(context: Context, wanted: Boolean) {
        DebugSettings.setLogging(context, wanted)
        on = BuildConfig.DEBUG || wanted
        if (on) line('I', "cardroid-debug", "debug logging on", null)
    }

    inline fun i(tag: String, message: () -> String) {
        if (on) line('I', tag, message(), null)
    }

    inline fun d(tag: String, message: () -> String) {
        if (on) line('D', tag, message(), null)
    }

    fun w(tag: String, message: String, error: Throwable? = null) {
        Log.w(tag, message, error)
        if (on) keep('W', tag, message, error)
    }

    fun e(tag: String, message: String, error: Throwable? = null) {
        Log.e(tag, message, error)
        if (on) keep('E', tag, message, error)
    }

    @PublishedApi
    internal fun line(level: Char, tag: String, message: String, error: Throwable?) {
        when (level) {
            'D' -> Log.d(tag, message, error)
            else -> Log.i(tag, message, error)
        }
        keep(level, tag, message, error)
    }

    private fun keep(level: Char, tag: String, message: String, error: Throwable?) {
        val cause = error?.let { ": ${it.javaClass.simpleName}: ${it.message}" } ?: ""
        ring.addLine("${clock.get()!!.format(Date())} $level/$tag: $message$cause")
        listeners.forEach { it() }
    }

    fun listen(l: () -> Unit) {
        listeners += l
    }

    fun unlisten(l: () -> Unit) {
        listeners -= l
    }
}
