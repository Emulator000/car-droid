// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.helper

/**
 * The shell command that starts the app's helper from [apk] (the app's installed APK), detached
 * from the shell that runs it, so it outlives the adb stream that started it.
 *
 * A small shell loop under the shell user keeps it: a helper that crashes is started again (in the
 * car the app cannot, since wireless debugging needs an ordinary Wi-Fi), while a helper that ends
 * cleanly (an update started its successor, or another helper runs already) is not. The loop stops
 * when the APK is gone and after [HELPER_RESTARTS] starts.
 *
 * Every start leaves its lines in [log], appended: "start asked" from adb's own shell before the
 * loop is detached, then each try and how it ended from the loop. A log over [HELPER_LOG_MAX]
 * bytes is moved aside first.
 *
 * The command returns only once the loop has logged its first try (at most 3 s): the app's own
 * adb connection had its shell killed as soon as the command returned, before the loop was
 * detached, and the helper never started ("start asked" and no try in the log, for minutes after
 * adb restarted). The shell's own pid marks its loop's tries.
 */
fun helperShellCommand(apk: String, log: String = HELPER_LOG): String =
    "[ -f $log ] && [ \$(wc -c < $log) -gt $HELPER_LOG_MAX ] && mv -f $log $log.1; " +
        "echo \"\$(date +%FT%T) start asked\" >>$log; " +
        "CLASSPATH='$apk' P=\$\$ setsid nohup sh -c '" +
        "n=0; while [ -f \"\$CLASSPATH\" ] && [ \$n -lt $HELPER_RESTARTS ]; do " +
        "echo \"\$(date +%FT%T) helper try \$n (\$P)\"; app_process / app.cardroid.helper.HelperMain; r=\$?; " +
        "echo \"\$(date +%FT%T) helper ended: \$r\"; [ \$r -eq 0 ] && break; n=\$((n+1)); sleep 1; done" +
        "' >>$log 2>&1 < /dev/null & " +
        "i=0; while [ \$i -lt 30 ] && ! grep -qF \"helper try 0 (\$\$)\" $log; do sleep 0.1; i=\$((i+1)); done"

/** The helper's log is moved aside past this many bytes. */
const val HELPER_LOG_MAX = 65_536

/** How many times one start command runs the helper at most. */
const val HELPER_RESTARTS = 20

/** Where a started helper's own output goes, to see why one did not come up. */
const val HELPER_LOG = "/data/local/tmp/cardroid-helper.log"

/** How long to wait before the [attempt]-th try (from 0) to start the helper again. */
fun helperRetryMs(attempt: Int): Long = RETRY_MS[attempt.coerceIn(0, RETRY_MS.lastIndex)]

private val RETRY_MS = longArrayOf(2_000, 5_000, 15_000, 30_000, 60_000)

/**
 * The longest a helper start may take before the next one may begin. A start that hangs (adb
 * restarting under it, the library never ending a stream) must not keep every retry waiting.
 */
const val HELPER_START_LIMIT_MS = 45_000L

/** A helper start that began at [startedAtMs] (null: none) still holds back new ones at [nowMs]. */
fun startStillRunning(startedAtMs: Long?, nowMs: Long): Boolean =
    startedAtMs != null && nowMs - startedAtMs < HELPER_START_LIMIT_MS
