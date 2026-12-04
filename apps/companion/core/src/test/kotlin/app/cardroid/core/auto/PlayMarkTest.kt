// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.auto

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class PlayMarkTest {
    @Test
    fun installed_from_the_play_store_is_listed() {
        assertTrue(listedByAndroidAuto(installing = PLAY_STORE, initiating = PLAY_STORE))
    }

    @Test
    fun the_system_installer_starting_a_play_install_is_listed() {
        assertTrue(listedByAndroidAuto(installing = PLAY_STORE, initiating = "com.google.android.packageinstaller"))
    }

    @Test
    fun an_adb_install_is_not_listed_even_naming_the_play_store() {
        // `pm install -i com.android.vending` leaves the shell as the initiator.
        assertFalse(listedByAndroidAuto(installing = PLAY_STORE, initiating = "com.android.shell"))
        assertFalse(listedByAndroidAuto(installing = null, initiating = "com.android.shell"))
    }

    @Test
    fun the_system_installer_without_the_play_store_is_not_listed() {
        // Some Android builds drop the mark when the shell starts the installer.
        assertFalse(listedByAndroidAuto(installing = "com.google.android.packageinstaller", initiating = "com.google.android.packageinstaller"))
        assertFalse(listedByAndroidAuto(installing = null, initiating = null))
    }

    @Test
    fun first_the_shell_when_the_helper_runs_else_the_app() {
        assertEquals(InstallerLaunch.Shell, nextLaunch(worked = null, lost = emptySet(), helperRunning = true))
        assertEquals(InstallerLaunch.App, nextLaunch(worked = null, lost = emptySet(), helperRunning = false))
    }

    @Test
    fun a_launch_that_lost_the_mark_gives_way_to_the_other() {
        assertEquals(InstallerLaunch.App, nextLaunch(worked = null, lost = setOf(InstallerLaunch.Shell), helperRunning = true))
        assertEquals(InstallerLaunch.Shell, nextLaunch(worked = null, lost = setOf(InstallerLaunch.App), helperRunning = true))
    }

    @Test
    fun none_left_when_both_lost_it_or_the_shell_is_missing() {
        assertNull(nextLaunch(worked = null, lost = InstallerLaunch.entries.toSet(), helperRunning = true))
        assertNull(nextLaunch(worked = null, lost = setOf(InstallerLaunch.App), helperRunning = false))
    }

    @Test
    fun the_launch_that_worked_on_this_phone_comes_first() {
        assertEquals(InstallerLaunch.App, nextLaunch(worked = InstallerLaunch.App, lost = emptySet(), helperRunning = true))
        assertEquals(InstallerLaunch.Shell, nextLaunch(worked = InstallerLaunch.Shell, lost = setOf(InstallerLaunch.App), helperRunning = true))
    }

    @Test
    fun an_update_that_dropped_the_mark_is_offered_back_once_it_had_worked() {
        // A GitHub APK opened in a file manager, or adb: Android Auto lists Car Droid no more.
        assertTrue(relistAfterUpdate(hasCarApp = true, workedBefore = true, listed = false))
        // Still listed (the step itself, or Google Play): nothing to say.
        assertFalse(relistAfterUpdate(hasCarApp = true, workedBefore = true, listed = true))
        // Never set up, or a build without the car app (the Play Store's): not ours to ask.
        assertFalse(relistAfterUpdate(hasCarApp = true, workedBefore = false, listed = false))
        assertFalse(relistAfterUpdate(hasCarApp = false, workedBefore = true, listed = false))
    }

    @Test
    fun an_attempt_is_judged_only_by_an_update_soon_after_it() {
        // An unrelated install minutes later must not judge an attempt that worked: Car Droid
        // would forget the launch that works on the phone.
        assertTrue(attemptJudged(launchedAtMs = 1_000_000, updatedAtMs = 1_030_000))
        assertFalse(attemptJudged(launchedAtMs = 1_000_000, updatedAtMs = 1_000_000 + ATTEMPT_WINDOW_MS + 1))
        assertFalse(attemptJudged(launchedAtMs = 1_000_000, updatedAtMs = 900_000))
    }

    @Test
    fun only_an_update_from_the_installer_car_droid_started_is_judged() {
        val installer = "com.google.android.packageinstaller"
        assertEquals(true, byStartedInstaller(installer, installer))
        // adb, a browser or another store installed it meanwhile: not the launch that was tried.
        assertEquals(false, byStartedInstaller("com.android.shell", installer))
        assertEquals(false, byStartedInstaller("com.android.chrome", installer))
        assertEquals(false, byStartedInstaller(null, installer))
        assertEquals(false, byStartedInstaller(installer, null))
    }
}
