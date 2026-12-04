// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.update

import android.content.Context
import android.content.pm.PackageManager
import androidx.annotation.StringRes
import androidx.core.content.edit
import app.cardroid.R
import app.cardroid.core.update.AppRelease
import app.cardroid.core.update.CHECK_EVERY_MS
import app.cardroid.core.update.appReleaseOf
import app.cardroid.core.update.checkDue
import app.cardroid.core.update.isNewer
import app.cardroid.core.update.latestReleaseJsonUrl
import app.cardroid.core.update.releaseFileUrl
import app.cardroid.debug.AppLog
import app.cardroid.setup.AndroidAutoListing
import app.cardroid.setup.OwnApkProvider
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.Executors

/**
 * Car Droid updates itself from its GitHub releases: each time it starts, and every quarter of an
 * hour at most while it runs (the user can turn it off), it downloads the latest release's
 * release.json, the list the website reads too. A newer app is downloaded only when the user asks, checked against the SHA-256 the
 * release lists and against the certificate this app is signed with, and installed through the
 * same step that keeps Car Droid among Android Auto's apps (Google Play named as installer): the
 * user confirms Android's update once. Nothing about the user is sent: GitHub sees an address
 * asking for a public page.
 */
object SelfUpdate {
    private const val TAG = "cardroid-update"
    private const val PREFS = "self-update"
    private const val ENABLED = "enabled"
    private const val LAST_CHECK = "last-check"
    private const val AGENT = "Car-Droid-update-check"
    private const val AVAILABLE = "available"

    /** What the phone screen shows about updates. */
    sealed interface State {
        data object None : State
        data class Available(val release: AppRelease, val apkUrl: String) : State
        data object Downloading : State

        /** Why the update did not install: the sentence [why] (a string resource), with [arg] if it takes one. */
        data class Failed(@StringRes val why: Int, val arg: String? = null) : State
    }

    /** A failure the update card names: [why] with [arg]; [message], in English, goes to the log. */
    private class Failure(@StringRes val why: Int, message: String, val arg: String? = null) : Exception(message)

    private val flow = MutableStateFlow<State>(State.None)
    val state: StateFlow<State> = flow

    /** The answer to a check the user asked for (Settings' Check now). */
    sealed interface Asked {
        data object Asking : Asked
        data class Latest(val installed: String) : Asked
        data class Newer(val version: String) : Asked
        data object Failed : Asked
    }

    private val askedFlow = MutableStateFlow<Asked?>(null)
    val asked: StateFlow<Asked?> = askedFlow
    private val worker = Executors.newSingleThreadExecutor()

    fun enabled(context: Context) = prefs(context).getBoolean(ENABLED, true)

    fun setEnabled(context: Context, on: Boolean) {
        prefs(context).edit { putBoolean(ENABLED, on) }
        if (on) checkIfDue(context, force = true) else flow.value = State.None
    }

    /** Whether this run of the app has asked GitHub yet. */
    @Volatile private var askedThisRun = false

    /**
     * Asks GitHub when it is time, off the main thread: at the app's first screen after it starts,
     * then every [CHECK_EVERY_MS] at most while it runs (or now, [force]).
     */
    fun checkIfDue(context: Context, force: Boolean = false) {
        val app = context.applicationContext
        if (!enabled(app)) return
        val now = System.currentTimeMillis()
        val due = !askedThisRun || checkDue(prefs(app).getLong(LAST_CHECK, 0L), now)
        askedThisRun = true
        if (!force && !due && flow.value !is State.Failed) {
            // Not time to ask again: what the last answer offered, after the app restarted.
            if (flow.value == State.None) restore(app)
            return
        }
        worker.execute {
            runCatching { check(app) }.onFailure { AppLog.w(TAG, "update check", it) }
            prefs(app).edit { putLong(LAST_CHECK, now) }
        }
    }

    /** Asks GitHub now, whether or not automatic checks are on, and keeps the answer for [asked]. */
    fun checkNow(context: Context) {
        val app = context.applicationContext
        if (askedFlow.value == Asked.Asking) return
        askedFlow.value = Asked.Asking
        worker.execute {
            val now = System.currentTimeMillis()
            val release = runCatching { check(app) }.onFailure { AppLog.w(TAG, "update check", it) }.getOrNull()
            prefs(app).edit { putLong(LAST_CHECK, now) }
            val installed = installedVersion(app)
            askedFlow.value = when {
                release == null -> Asked.Failed
                isNewer(release.version, installed) -> Asked.Newer(release.version.removePrefix("v"))
                else -> Asked.Latest(installed)
            }
        }
    }

    /** The latest release's app, offered when newer than this one; null when GitHub's list is unreadable. */
    private fun check(context: Context): AppRelease? {
        val release = appReleaseOf(get(latestReleaseJsonUrl())) ?: return null
        val apkUrl = releaseFileUrl(release.version, release.apk)
        val installed = installedVersion(context)
        AppLog.i(TAG) { "latest release ${release.version}, installed $installed" }
        val newer = isNewer(release.version, installed)
        // Up to date: a download left from an update done is not needed any more.
        if (!newer) OwnApkProvider.updateFile(context).delete()
        prefs(context).edit {
            if (newer) putString(AVAILABLE, listOf(release.version, release.apk, release.size, release.sha256, apkUrl).joinToString("\n")) else remove(AVAILABLE)
        }
        flow.value = if (newer) State.Available(release, apkUrl) else State.None
        return release
    }

    /** The update the last answer offered, while it is still newer than the app installed. */
    private fun restore(context: Context) {
        val p = prefs(context).getString(AVAILABLE, null)?.split("\n")?.takeIf { it.size == 5 } ?: return
        val release = AppRelease(p[0], p[1], p[2].toLongOrNull() ?: return, p[3])
        if (isNewer(release.version, installedVersion(context))) flow.value = State.Available(release, p[4])
    }

    /** Downloads the update, checks it, and starts Android's installer on it (the user confirms there). */
    fun install(context: Context) {
        val app = context.applicationContext
        val available = flow.value as? State.Available ?: return
        flow.value = State.Downloading
        worker.execute {
            val result = runCatching {
                val file = OwnApkProvider.updateFile(app)
                download(available.apkUrl, file, available.release)
                if (!sameSigner(app, file)) throw Failure(R.string.phone_update_failed_signer, "the download is not signed as Car Droid is")
                AndroidAutoListing.start(app, OwnApkProvider.UPDATE_URI)
            }
            result.onFailure { AppLog.w(TAG, "update", it) }
            flow.value = when (val start = result.getOrNull()) {
                AndroidAutoListing.Start.Started -> available
                null -> failed(result.exceptionOrNull())
                else -> State.Failed(R.string.phone_update_failed_installer, start.toString())
            }
        }
    }

    /** What the update card says about [e]: our sentence for a failure of ours, else Android's own words. */
    private fun failed(e: Throwable?): State.Failed {
        val message = e?.message
        return when {
            e is Failure -> State.Failed(e.why, e.arg)
            message != null -> State.Failed(R.string.phone_update_failed_other, message.replaceFirstChar { it.uppercase() })
            else -> State.Failed(R.string.phone_update_failed_download)
        }
    }

    private fun download(url: String, file: File, release: AppRelease) {
        file.parentFile?.mkdirs()
        val part = File(file.path + ".part")
        val digest = MessageDigest.getInstance("SHA-256")
        open(url).inputStream.use { input ->
            part.outputStream().use { out ->
                val buf = ByteArray(64 * 1024)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    digest.update(buf, 0, n)
                    out.write(buf, 0, n)
                }
            }
        }
        val sum = digest.digest().joinToString("") { "%02x".format(it) }
        if (part.length() != release.size || sum != release.sha256) {
            part.delete()
            throw Failure(R.string.phone_update_failed_checksum, "the download does not match the release's checksum")
        }
        if (!part.renameTo(file)) throw Failure(R.string.phone_update_failed_keep, "could not keep the download")
    }

    /** The downloaded APK is signed with the certificate this app is signed with (Android checks it again). */
    private fun sameSigner(context: Context, apk: File): Boolean {
        val pm = context.packageManager
        // An APK file's signing info comes back empty on some versions without the older flag too.
        @Suppress("DEPRECATION")
        val flags = PackageManager.GET_SIGNING_CERTIFICATES or PackageManager.GET_SIGNATURES
        val archive = signers(pm.getPackageArchiveInfo(apk.path, flags))
        val own = signers(pm.getPackageInfo(context.packageName, flags))
        if (archive.none { it in own }) android.util.Log.w(TAG, "signers: download ${archive.size}, app ${own.size}, none shared")
        return archive.any { it in own }
    }

    /** The SHA-256 of each certificate an app is signed with (its history included). */
    @Suppress("DEPRECATION")
    private fun signers(info: android.content.pm.PackageInfo?): Set<List<Byte>> {
        val s = info?.signingInfo
        val certs = when {
            s != null && s.hasMultipleSigners() -> s.apkContentsSigners
            s != null && s.signingCertificateHistory != null -> s.signingCertificateHistory
            else -> info?.signatures
        } ?: return emptySet()
        return certs.map { MessageDigest.getInstance("SHA-256").digest(it.toByteArray()).toList() }.toSet()
    }

    private fun installedVersion(context: Context) =
        context.packageManager.getPackageInfo(context.packageName, 0).versionName ?: "0"

    private fun open(url: String): HttpURLConnection =
        (URL(url).openConnection() as HttpURLConnection).apply {
            connectTimeout = 15_000
            readTimeout = 30_000
            instanceFollowRedirects = true
            // GitHub's page for the latest release moves when a release comes out.
            useCaches = false
            setRequestProperty("User-Agent", AGENT)
            if (responseCode !in 200..299) throw Failure(R.string.phone_update_failed_github, "GitHub answered $responseCode", responseCode.toString())
        }

    private fun get(url: String): String = open(url).inputStream.bufferedReader().use { it.readText() }

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
