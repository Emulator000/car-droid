// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.adb

import app.cardroid.debug.AppLog
import app.cardroid.helper.Helper
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.annotation.StringRes
import androidx.core.content.edit
import app.cardroid.R
import app.cardroid.core.helper.helperShellCommand
import io.github.muntashirakon.adb.AbsAdbConnectionManager
import io.github.muntashirakon.adb.android.AdbMdns
import java.util.concurrent.Executors
import app.cardroid.core.helper.startStillRunning

/**
 * Starts the app's helper without a PC, through the phone's own wireless debugging (the
 * in-house route, no Shizuku): paired once with the code Android shows, the app then switches
 * wireless debugging on, connects to the phone's own adbd and runs the helper detached.
 */
object WirelessHelper {
    /** How long a started helper has to answer before the start counts as failed. */
    private const val ANSWER_TIMEOUT_MS = 10_000L

    private const val TAG = "cardroid-wireless"
    private const val CHANNEL = "pairing"
    private const val NOTIFICATION = 2
    const val KEY_CODE = "code"
    private val worker = Executors.newSingleThreadExecutor()
    /** When the running helper start began (elapsed realtime), null when none runs. */
    @Volatile
    private var startedAt: Long? = null
    @Volatile private var pairingPort = -1
    @Volatile private var mdns: AdbMdns? = null

    private class Manager(context: Context) : AbsAdbConnectionManager() {
        private val keys = AdbKeys(context)

        init {
            setApi(Build.VERSION.SDK_INT)
        }

        override fun getPrivateKey() = keys.privateKey
        override fun getCertificate() = keys.certificate
        override fun getDeviceName() = "Car Droid companion"
    }

    fun isPaired(context: Context) = prefs(context).getBoolean("paired", false)

    /**
     * One-time pairing: waits for Android's "Pair device with pairing code" dialog (its pairing
     * service appears on the network) and asks for the code in a notification, which can be
     * answered without leaving the dialog.
     */
    fun beginPairing(context: Context) {
        val app = context.applicationContext
        mdns?.stop()
        mdns = AdbMdns(app, AdbMdns.SERVICE_TYPE_TLS_PAIRING) { _, port ->
            if (port > 0) {
                pairingPort = port
                notifyAskCode(app)
            }
        }.also { it.start() }
        notify(app, R.string.setup_pairing_started_title, R.string.setup_pairing_started_text, ask = false)
    }

    /** The code the user typed in the notification. */
    fun pairWith(context: Context, code: String) {
        val app = context.applicationContext
        worker.execute {
            val port = pairingPort.takeIf { it > 0 } ?: findPairingPort(app)
            val ok = port > 0 && runCatching { Manager(app).use { it.pair(port, code.trim()) } }
                .onFailure { AppLog.w(TAG, "pairing", it) }.getOrDefault(false)
            if (ok) {
                prefs(app).edit { putBoolean("paired", true) }
                mdns?.stop()
                mdns = null
                notify(app, R.string.setup_pairing_paired_title, R.string.setup_pairing_paired_text, ask = false)
                start(app)
            } else {
                notifyAskCode(app, retry = true)
            }
        }
    }

    /** The open pairing dialog's port, found on the network within a few seconds, or -1. */
    private fun findPairingPort(context: Context): Int {
        val found = java.util.concurrent.CountDownLatch(1)
        var port = -1
        val m = AdbMdns(context, AdbMdns.SERVICE_TYPE_TLS_PAIRING) { _, p ->
            if (p > 0) {
                port = p
                found.countDown()
            }
        }
        m.start()
        found.await(5, java.util.concurrent.TimeUnit.SECONDS)
        m.stop()
        return port
    }

    /**
     * Switches wireless debugging on (the helper granted the app the right once) and starts the
     * helper through the phone's own adbd. Returns at once; at most one attempt runs.
     */
    /** Whether a start is under way, and why the last one did not bring the helper up. */
    @Volatile var startFailure: String? = null
        private set
    val isStarting: Boolean
        get() = startStillRunning(startedAt, android.os.SystemClock.elapsedRealtime())

    fun start(context: Context) {
        val app = context.applicationContext
        if (Helper.service != null) return
        if (!isPaired(app)) return
        // One start at a time, but one that hangs (adb restarting under it) no longer holds the
        // next ones back: each start runs on a thread of its own.
        val now = android.os.SystemClock.elapsedRealtime()
        synchronized(this) {
            if (startStillRunning(startedAt, now)) return
            startedAt = now
        }
        val attempt = now
        startFailure = null
        Thread({
            try {
                // First adb on this phone's own loopback (adb's TCP mode): no network needed, so the
                // helper comes back also in a car without Wi-Fi (wired Android Auto), after the USB
                // plug restarted adbd and ended it. Port 5555 survives that restart.
                var via = "the phone's own adb port"
                var manager = local(app)
                if (manager == null) {
                    via = "wireless debugging"
                    runCatching { Settings.Global.putInt(app.contentResolver, "adb_wifi_enabled", 1) }
                        .onFailure { AppLog.i(TAG) { "cannot switch wireless debugging on: ${it.message}" } }
                    // After a USB change restarted adbd the setting can still say on while nothing
                    // listens ("Timed out while trying to find a valid host address and port"): off
                    // and on again brings it back, then once more.
                    val wifi = connected(app) ?: run {
                        restartWirelessDebugging(app)
                        connected(app)
                    } ?: throw StartError(R.string.setup_helper_error_no_wireless_debugging, "no wireless debugging on this network")
                    // Over Wi-Fi (at home, or the key's): adb's TCP mode on, until the phone restarts.
                    // It restarts adbd once; the helper then starts through the loopback.
                    manager = if (openLocalPort(wifi)) {
                        // Closing the dropped connection may hang as its stream did.
                        bounded(CLOSE_WAIT_MS) { runCatching { wifi.close() } }
                        Thread.sleep(LOCAL_PORT_SETTLE_MS)
                        local(app)?.also { via = "the phone's own adb port" } ?: connected(app)
                            ?: throw StartError(R.string.setup_helper_error_adb_not_back, "adb did not come back after its TCP mode")
                    } else {
                        wifi
                    }
                }
                manager.use { m ->
                    val apk = app.packageCodePath
                    m.openStream("shell:" + helperShellCommand(apk)).use { s ->
                        // The command returns at once; wait for the stream to close.
                        val buf = ByteArray(256)
                        val input = s.openInputStream()
                        runCatching { while (input.read(buf) >= 0) Unit }
                    }
                }
                // Started is only what answers: wait for the helper to hand its interface over.
                val deadline = android.os.SystemClock.elapsedRealtime() + ANSWER_TIMEOUT_MS
                while (Helper.service == null && android.os.SystemClock.elapsedRealtime() < deadline) {
                    Helper.request()
                    Thread.sleep(250)
                }
                if (Helper.service != null) {
                    AppLog.i(TAG) { "helper started through $via" }
                } else {
                    startFailure = app.getString(R.string.setup_helper_start_no_answer)
                    AppLog.w(TAG, "helper start: the command ran, but no helper answered")
                }
            } catch (e: Exception) {
                // The user reads the reason in their language; the log keeps it in English.
                val reason = if (e is StartError) app.getString(e.text) else e.message
                startFailure = app.getString(R.string.setup_helper_start_failed, reason)
                AppLog.w(TAG, "helper start failed: ${e.message}")
            } finally {
                synchronized(this) { if (startedAt == attempt) startedAt = null }
            }
        }, "cardroid-helper-start").apply {
            isDaemon = true
            start()
        }
    }

    /** A start that failed for a reason of its own: [text] for the user, the message for the log. */
    private class StartError(@StringRes val text: Int, message: String) : IllegalStateException(message)

    /** A manager connected to the phone's own wireless debugging, or null when nothing answers. */
    private fun connected(app: Context): Manager? {
        val m = Manager(app)
        val ok = runCatching { m.connectTls(app, CONNECT_TIMEOUT_MS) }
            .onFailure { AppLog.i(TAG) { "wireless debugging did not answer: ${it.message}" } }
            .getOrDefault(false)
        if (ok) return m
        runCatching { m.close() }
        return null
    }

    /**
     * adb on this phone's loopback, in adb's TCP mode ([LOCAL_PORT]): null when it is not on (it
     * is off after the phone restarts until Car Droid turns it on over Wi-Fi) or refuses the key.
     */
    private fun local(app: Context): Manager? {
        val m = Manager(app)
        val ok = runCatching {
            m.setThrowOnUnauthorised(true)
            m.connect(LOOPBACK, LOCAL_PORT)
        }.onFailure { AppLog.i(TAG) { "the phone's own adb port did not answer: ${it.message}" } }.getOrDefault(false)
        if (ok) return m
        runCatching { m.close() }
        return null
    }

    /**
     * Asks adb to listen on [LOCAL_PORT] as well (adb's TCP mode), so the next start needs no
     * network. adb restarts for it, which ends this connection. Only apps with a key adb accepts
     * get in; any other device asks the phone's owner first, as with adb over Wi-Fi.
     */
    private fun openLocalPort(m: Manager): Boolean {
        var failure: Throwable? = null
        // adb restarts for its TCP mode and drops this connection; the library does not always end
        // the stream then (after a phone restart a start could wait for good). The wait is
        // bounded, and the next step (adb on the loopback) tells whether the TCP mode is on.
        val done = bounded(TCPIP_WAIT_MS) {
            runCatching {
                m.openStream("tcpip:$LOCAL_PORT").use { s ->
                    val buf = ByteArray(256)
                    val input = s.openInputStream()
                    runCatching { while (input.read(buf) >= 0) Unit }
                }
            }.onFailure { failure = it }
        }
        failure?.let {
            AppLog.i(TAG) { "adb's TCP mode could not be turned on: ${it.message}" }
            return false
        }
        AppLog.i(TAG) { if (done) "adb's TCP mode on (port $LOCAL_PORT)" else "adb's TCP mode asked for (port $LOCAL_PORT)" }
        return true
    }

    /** Runs [block] on a thread of its own and waits at most [ms] for it; true when it ended. */
    private fun bounded(ms: Long, block: () -> Unit): Boolean {
        val ended = java.util.concurrent.CountDownLatch(1)
        Thread({
            try {
                block()
            } finally {
                ended.countDown()
            }
        }, "cardroid-adb-bounded").apply {
            isDaemon = true
            start()
        }
        return ended.await(ms, java.util.concurrent.TimeUnit.MILLISECONDS)
    }

    /** Wireless debugging off and on again: adbd opens a new port and announces it. */
    private fun restartWirelessDebugging(app: Context) {
        AppLog.i(TAG) { "switching wireless debugging off and on again" }
        runCatching {
            Settings.Global.putInt(app.contentResolver, "adb_wifi_enabled", 0)
            Thread.sleep(1_500)
            Settings.Global.putInt(app.contentResolver, "adb_wifi_enabled", 1)
            Thread.sleep(2_500)
        }.onFailure { AppLog.i(TAG) { "cannot switch wireless debugging: ${it.message}" } }
    }

    private fun notifyAskCode(context: Context, retry: Boolean = false) {
        notify(
            context,
            if (retry) R.string.setup_pairing_code_retry_title else R.string.setup_pairing_code_title,
            R.string.setup_pairing_code_text,
            ask = true,
        )
    }

    private fun notify(context: Context, @StringRes title: Int, @StringRes text: Int, ask: Boolean) {
        val nm = context.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, context.getString(R.string.setup_pairing_channel), NotificationManager.IMPORTANCE_HIGH))
        val builder = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(context.getString(title))
            .setContentText(context.getString(text))
            .setOnlyAlertOnce(true)
        if (ask) {
            val reply = PendingIntent.getBroadcast(
                context, 0, Intent(context, PairingCodeReceiver::class.java),
                PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            val input = RemoteInput.Builder(KEY_CODE).setLabel(context.getString(R.string.setup_pairing_code_label)).build()
            builder.addAction(
                Notification.Action.Builder(null, context.getString(R.string.setup_pairing_code_action), reply).addRemoteInput(input).build(),
            )
        }
        nm.notify(NOTIFICATION, builder.build())
    }

    private fun prefs(context: Context) = context.getSharedPreferences("wireless-helper", Context.MODE_PRIVATE)

    private const val CONNECT_TIMEOUT_MS = 15_000L
    private const val LOOPBACK = "127.0.0.1"
    private const val LOCAL_PORT = 5555
    private const val LOCAL_PORT_SETTLE_MS = 3_000L

    /** The longest wait for adb to take the TCP mode request before it restarts. */
    private const val TCPIP_WAIT_MS = 3_000L

    /** The longest wait to close a connection adb dropped. */
    private const val CLOSE_WAIT_MS = 2_000L
}

/** The pairing code typed into the notification. */
class PairingCodeReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val code = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(WirelessHelper.KEY_CODE)?.toString() ?: return
        WirelessHelper.pairWith(context, code)
    }
}
