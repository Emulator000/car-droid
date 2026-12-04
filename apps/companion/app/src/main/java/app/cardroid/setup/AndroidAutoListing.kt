// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.setup

import app.cardroid.debug.AppLog
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import app.cardroid.car.CarDroidCarAppService
import app.cardroid.core.auto.InstallerLaunch
import app.cardroid.core.auto.PLAY_STORE
import app.cardroid.core.auto.attemptJudged
import app.cardroid.core.auto.byStartedInstaller
import app.cardroid.core.auto.listedByAndroidAuto
import app.cardroid.core.auto.nextLaunch
import app.cardroid.core.auto.relistAfterUpdate
import app.cardroid.helper.Helper

/**
 * Car Droid among Android Auto's apps, for the mode inside Android Auto: Android Auto lists a
 * Car App Library app only when Google Play installed it, so Car Droid installs itself again
 * through Android's own installer with Google Play named as installer (the user confirms the
 * update once). Who starts the installer decides whether Android keeps that name, and that
 * depends on the phone's build: the shell (the helper) on most, the app itself on some recent
 * builds. The launch that worked is remembered; one that lost the name gives way to the other.
 * The technique was learned from UnknownAuto (github.com/GitMag/UnknownAuto, MIT); no code of
 * it is used here.
 */
object AndroidAutoListing {
    enum class Start {
        /** Android's installer is up: the user confirms the update there. */
        Started,

        /** Android asks the user to let Car Droid install apps first; then start again. */
        NeedsPermission,

        /** Both launches lost Google Play's name on this phone. */
        Unavailable,

        /** The installer could not be started. */
        Failed,
    }

    private const val TAG = "cardroid-listing"
    private const val PREFS = "android-auto-listing"
    private const val WORKED = "worked"
    // A new name: launches marked lost before the update's source was checked may have been wrongly so.
    private const val LOST = "lost-2"
    private const val PENDING = "pending"
    private const val PENDING_SINCE = "pending-since"
    private const val PENDING_AT = "pending-at"

    /** Whether this build has the car app at all (the Play Store's has none). */
    fun hasCarApp(context: Context): Boolean = runCatching {
        context.packageManager.getServiceInfo(ComponentName(context, CarDroidCarAppService::class.java), 0)
    }.isSuccess

    /** Whether Android Auto lists Car Droid now, from Android's record of the install. */
    fun listed(context: Context): Boolean = runCatching {
        val s = context.packageManager.getInstallSourceInfo(context.packageName)
        listedByAndroidAuto(s.installingPackageName, s.initiatingPackageName)
    }.getOrDefault(false)

    /**
     * After an update: the launch that was tried kept Google Play's name or lost it. Called when
     * Car Droid's screen opens; an update restarts the app, so no result comes back otherwise.
     */
    fun settle(context: Context) {
        val p = prefs(context)
        val tried = p.getString(PENDING, null)?.let { runCatching { InstallerLaunch.valueOf(it) }.getOrNull() } ?: return
        val update = lastUpdate(context)
        if (update <= p.getLong(PENDING_SINCE, Long.MAX_VALUE)) return
        val edit = p.edit().remove(PENDING).remove(PENDING_SINCE).remove(PENDING_AT)
        if (!attemptJudged(p.getLong(PENDING_AT, 0L), update)) {
            // Another install, long after: it says nothing about the launch that was tried.
            edit.apply()
            AppLog.i(TAG) { "install by $tried: not judged (the update came long after)" }
            return
        }
        val by = runCatching { context.packageManager.getInstallSourceInfo(context.packageName).initiatingPackageName }.getOrNull()
        if (!byStartedInstaller(by, installer(context)?.packageName)) {
            // Installed another way meanwhile (adb, a browser): not the installer Car Droid started.
            edit.apply()
            AppLog.i(TAG) { "install by $tried: not judged (the update came from $by)" }
            return
        }
        if (listed(context)) {
            edit.putString(WORKED, tried.name)
            clearNotice(context)
        } else {
            edit.putStringSet(LOST, lost(context).map { it.name }.toSet() + tried.name)
            if (worked(context) == tried) edit.remove(WORKED)
        }
        edit.apply()
        AppLog.i(TAG) { "install by $tried: ${if (listed(context)) "kept" else "lost"} Google Play's name" }
    }

    /**
     * Starts Android's installer on Car Droid's own APK (or on [apk], an update it downloaded and
     * checked), the way this phone keeps Google Play's name.
     */
    fun start(context: Context, apk: Uri = OwnApkProvider.URI): Start {
        val helper = Helper.service
        val launch = nextLaunch(worked(context), lost(context), helperRunning = helper != null) ?: return Start.Unavailable
        val installer = installer(context) ?: return Start.Failed
        if (launch == InstallerLaunch.App && !context.packageManager.canRequestPackageInstalls()) {
            runCatching {
                context.startActivity(
                    Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                )
            }
            return Start.NeedsPermission
        }
        prefs(context).edit()
            .putString(PENDING, launch.name)
            .putLong(PENDING_SINCE, lastUpdate(context))
            .putLong(PENDING_AT, System.currentTimeMillis())
            .apply()
        val ok = when (launch) {
            InstallerLaunch.Shell -> runCatching { helper?.startPlayInstall(installer.flattenToString(), apk.toString()) == true }.getOrDefault(false)
            InstallerLaunch.App -> runCatching {
                context.startActivity(installIntent(apk).setComponent(installer).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION))
            }.isSuccess
        }
        AppLog.i(TAG) { "installer started by $launch: $ok" }
        if (!ok && launch == InstallerLaunch.Shell) {
            // Refused for the shell on this phone: never this way again, the app's own way now.
            prefs(context).edit().putStringSet(LOST, lost(context).map { it.name }.toSet() + launch.name).remove(PENDING).apply()
            return start(context, apk)
        }
        return if (ok) Start.Started else Start.Failed
    }

    /** Car Droid's screen opened from that notification starts the step at once. */
    const val ACTION_SET_UP = "app.cardroid.SET_UP_ANDROID_AUTO"
    private const val CHANNEL = "android-auto"
    private const val NOTIFICATION = 7

    /**
     * After an update: if it dropped Google Play's name on a phone where the step had worked, a
     * notification offers to put Car Droid back among Android Auto's apps (one Update).
     */
    fun afterUpdate(context: Context) {
        val offer = relistAfterUpdate(hasCarApp(context), workedBefore = worked(context) != null, listed = listed(context))
        val nm = context.getSystemService(NotificationManager::class.java)
        if (!offer) {
            nm.cancel(NOTIFICATION)
            return
        }
        AppLog.i(TAG) { "the update dropped Google Play's name: offering to set it again" }
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(app.cardroid.R.string.setup_listing_channel), NotificationManager.IMPORTANCE_DEFAULT),
        )
        val open = PendingIntent.getActivity(
            context, 0,
            Intent(ACTION_SET_UP).setClassName(context, "app.cardroid.MainActivity").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        nm.notify(
            NOTIFICATION,
            Notification.Builder(context, CHANNEL)
                .setSmallIcon(app.cardroid.R.drawable.ic_launcher_monochrome)
                .setContentTitle(context.getString(app.cardroid.R.string.setup_listing_dropped_title))
                .setContentText(context.getString(app.cardroid.R.string.setup_listing_dropped_text))
                .setContentIntent(open)
                .setAutoCancel(true)
                .build(),
        )
    }

    /**
     * [afterUpdate] once per update, from whichever part of Car Droid starts first: Android does
     * not always deliver the update broadcast (Android Auto may restart the app first).
     */
    fun checkOnce(context: Context) {
        // The step's own update is judged whenever Car Droid starts after it, not only when its
        // Settings row is on screen (otherwise an old attempt could be judged much later).
        runCatching { settle(context) }.onFailure { AppLog.w(TAG, "settle", it) }
        val p = prefs(context)
        val update = lastUpdate(context)
        if (p.getLong(CHECKED_UPDATE, 0L) == update) return
        p.edit().putLong(CHECKED_UPDATE, update).apply()
        runCatching { afterUpdate(context) }.onFailure { AppLog.w(TAG, "after the update", it) }
    }

    private const val CHECKED_UPDATE = "checked-update"

    /** The notification is no longer needed (the step started, or Car Droid is listed again). */
    fun clearNotice(context: Context) {
        context.getSystemService(NotificationManager::class.java).cancel(NOTIFICATION)
    }

    /** Forgets what this phone did (another try from the start). */
    fun reset(context: Context) {
        prefs(context).edit().clear().apply()
    }

    fun lost(context: Context): Set<InstallerLaunch> =
        prefs(context).getStringSet(LOST, emptySet()).orEmpty().mapNotNull { runCatching { InstallerLaunch.valueOf(it) }.getOrNull() }.toSet()

    private fun worked(context: Context): InstallerLaunch? =
        prefs(context).getString(WORKED, null)?.let { runCatching { InstallerLaunch.valueOf(it) }.getOrNull() }

    /** The same request as the helper's (PrivilegedService.startPlayInstall), from the app. */
    private fun installIntent(apk: Uri = OwnApkProvider.URI) = Intent(Intent.ACTION_INSTALL_PACKAGE)
        .setDataAndType(apk, OwnApkProvider.APK_TYPE)
        .putExtra(Intent.EXTRA_INSTALLER_PACKAGE_NAME, PLAY_STORE)
        .putExtra(Intent.EXTRA_NOT_UNKNOWN_SOURCE, true)
        .putExtra("android.intent.extra.INSTALL_REASON", 1)

    /** Android's own installer (a system app), whichever vendor's it is. */
    private fun installer(context: Context): ComponentName? = context.packageManager
        .queryIntentActivities(installIntent(), PackageManager.MATCH_SYSTEM_ONLY)
        .firstOrNull()?.activityInfo?.let { ComponentName(it.packageName, it.name) }

    private fun lastUpdate(context: Context) =
        context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
