// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.helper

import java.nio.file.Path
import kotlin.io.path.readLines
import kotlin.io.path.writeText
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir

class HelperStartTest {
    @Test
    fun the_helper_starts_detached_from_the_shell_that_started_it() {
        val apk = "/data/app/~~x-Y_0aBcDeFgHiJkLmNoPq==/app.cardroid-AbCdEfGh_IjKl-MnOpQrSt==/base.apk"
        val cmd = helperShellCommand(apk)
        assertTrue(cmd.contains("CLASSPATH='$apk' P=\$\$ setsid nohup sh -c '"), cmd)
        // Appended to, not overwritten: every try stays in the log.
        assertTrue(cmd.contains("' >>/data/local/tmp/cardroid-helper.log 2>&1 < /dev/null & "), cmd)
    }

    @Test
    fun every_try_leaves_its_lines_in_the_log(@TempDir dir: Path) {
        // Crashes twice, then ends cleanly; then a second start command, as the app's next retry.
        val runs = runWithStandIn(dir, "[ \"$(wc -l < 'RUNS')\" -ge 3 ] && exit 0\nexit 134\n")
        waitForRuns(runs, 3)
        val log = dir.resolve("helper.log").readLines()
        // Asked by adb's shell, then each try and how it ended, from the detached loop.
        assertEquals(1, log.count { it.endsWith("start asked") }, log.joinToString("\n"))
        assertEquals(3, log.count { it.contains("helper try") }, log.joinToString("\n"))
        assertEquals(2, log.count { it.endsWith("helper ended: 134") }, log.joinToString("\n"))
        assertEquals(1, log.count { it.endsWith("helper ended: 0") }, log.joinToString("\n"))
        runWithStandIn(dir, "exit 0\n")
        Thread.sleep(1_000)
        assertEquals(2, dir.resolve("helper.log").readLines().count { it.endsWith("start asked") })
    }

    @Test
    fun the_command_returns_only_once_the_helper_loop_runs_on_its_own(@TempDir dir: Path) {
        // Through the app's own adb connection the shell was killed as soon as the command
        // returned, before the loop had detached: "start asked" and never a try. The command now
        // waits for the loop's first try before it ends.
        val runs = runWithStandIn(dir, "sleep 5\nexit 0\n")
        val log = dir.resolve("helper.log").readLines()
        assertTrue(log.any { it.contains("helper try 0") }, "the loop had not started when the command returned: " + log)
        waitForRuns(runs, 1)
    }

    @Test
    fun a_full_log_is_moved_aside(@TempDir dir: Path) {
        dir.resolve("helper.log").writeText("x".repeat(70_000))
        val runs = runWithStandIn(dir, "exit 0\n")
        waitForRuns(runs, 1)
        assertTrue(dir.resolve("helper.log.1").toFile().length() >= 70_000)
        assertTrue(dir.resolve("helper.log").toFile().length() < 1_000)
    }

    /** Runs [helperShellCommand] on this computer with a stand-in app_process [script] in [dir]. */
    private fun runWithStandIn(dir: Path, script: String): Path {
        val apk = dir.resolve("base.apk").also { it.writeText("") }
        val runs = dir.resolve("runs").also { if (!it.toFile().exists()) it.writeText("") }
        val fake = dir.resolve("app_process")
        fake.writeText("#!/bin/sh\necho run >> '$runs'\n" + script.replace("APK", apk.toString()).replace("RUNS", runs.toString()))
        fake.toFile().setExecutable(true)
        val start = ProcessBuilder("sh", "-c", helperShellCommand(apk.toString(), dir.resolve("helper.log").toString()))
        start.environment()["PATH"] = "$dir:${System.getenv("PATH")}"
        assertEquals(0, start.start().waitFor())
        return runs
    }

    private fun waitForRuns(runs: Path, n: Int) {
        val until = System.currentTimeMillis() + 15_000
        while (runs.readLines().size < n && System.currentTimeMillis() < until) Thread.sleep(50)
        // Long enough for one more restart, had the loop gone on.
        Thread.sleep(1_500)
    }

    @Test
    fun a_crashed_helper_starts_again_and_a_clean_end_stops(@TempDir dir: Path) {
        // Crashes twice (134, as an abort in hwui gives), then ends cleanly (an update, or
        // another helper running already).
        val runs = runWithStandIn(dir, "[ \"$(wc -l < 'RUNS')\" -ge 3 ] && exit 0\nexit 134\n")
        waitForRuns(runs, 3)
        assertEquals(3, runs.readLines().size)
    }

    @Test
    fun a_helper_whose_apk_is_gone_is_not_started_again(@TempDir dir: Path) {
        // The app was removed: the APK is gone and the crash is not retried.
        val runs = runWithStandIn(dir, "rm -f 'APK'\nexit 134\n")
        waitForRuns(runs, 1)
        assertEquals(1, runs.readLines().size)
    }

    @Test
    fun retries_slow_down_and_stop_at_a_minute() {
        assertEquals(listOf(2_000L, 5_000, 15_000, 30_000, 60_000, 60_000), (0..5).map { helperRetryMs(it) })
        assertEquals(60_000L, helperRetryMs(1_000))
    }

    @Test
    fun a_start_that_hangs_does_not_block_the_next_ones() {
        // After a phone restart adb restarts for its TCP mode, and the library may never end the
        // stream: a start that waits for good would hold every retry behind it.
        assertFalse(startStillRunning(startedAtMs = null, nowMs = 5_000))
        assertTrue(startStillRunning(startedAtMs = 1_000, nowMs = 1_000 + HELPER_START_LIMIT_MS - 1))
        assertFalse(startStillRunning(startedAtMs = 1_000, nowMs = 1_000 + HELPER_START_LIMIT_MS))
    }
}
