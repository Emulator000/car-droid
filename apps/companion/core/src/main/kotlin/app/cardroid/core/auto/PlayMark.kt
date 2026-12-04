// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.auto

/** Google Play, as Android records an installer. */
const val PLAY_STORE = "com.android.vending"

private const val SHELL = "com.android.shell"

/**
 * Whether Android Auto lists Car Droid's car app, from Android's record of the install.
 * Android Auto lists a Car App Library app only when Google Play installed it; its developer
 * "Unknown sources" does not cover these apps (developer.android.com/training/cars/testing),
 * and an install from the shell (adb) does not count even when it names Google Play.
 * On recent Android versions the system installer as both initiator and installer is refused
 * too.
 */
fun listedByAndroidAuto(installing: String?, initiating: String?): Boolean =
    installing == PLAY_STORE && initiating != null && initiating != SHELL

/**
 * Who starts Android's own installer on Car Droid's APK with Google Play named as installer.
 * Which of the two keeps that name depends on the phone's Android build: the shell (the helper)
 * on most, the app itself on some recent builds.
 */
enum class InstallerLaunch { Shell, App }

/**
 * The launch to try next: the one that kept the mark on this phone before; otherwise the shell
 * when the helper runs, then the app; never one that already lost the mark here. Null when none
 * is left.
 */
fun nextLaunch(worked: InstallerLaunch?, lost: Set<InstallerLaunch>, helperRunning: Boolean): InstallerLaunch? {
    if (worked != null && worked !in lost) return worked
    val order = if (helperRunning) listOf(InstallerLaunch.Shell, InstallerLaunch.App) else listOf(InstallerLaunch.App)
    return order.firstOrNull { it !in lost }
}

/**
 * After an update: Car Droid offers to put itself back among Android Auto's apps when the step
 * had worked on this phone and the update dropped Google Play's name (a GitHub APK opened in a
 * file manager, adb). Never for a build without the car app (the Play Store's).
 */
fun relistAfterUpdate(hasCarApp: Boolean, workedBefore: Boolean, listed: Boolean): Boolean =
    hasCarApp && workedBefore && !listed

/** How soon after Car Droid started Android's installer the update must come to be its result. */
const val ATTEMPT_WINDOW_MS = 10 * 60_000L

/**
 * Whether the update at [updatedAtMs] is the result of the installer Car Droid started at
 * [launchedAtMs] (both wall clock): only one soon after it. Another install later (adb, a
 * GitHub APK) says nothing about which launch keeps Google Play's name on this phone.
 */
/**
 * Whether the update came from Android's installer that Car Droid started ([installerPackage]):
 * one installed another way meanwhile (adb, a browser, an app store) says nothing about the
 * launch that was tried, and counting it marked launches that work as lost.
 */
fun byStartedInstaller(initiating: String?, installerPackage: String?): Boolean =
    initiating != null && initiating == installerPackage

fun attemptJudged(launchedAtMs: Long, updatedAtMs: Long): Boolean =
    updatedAtMs >= launchedAtMs && updatedAtMs - launchedAtMs <= ATTEMPT_WINDOW_MS
