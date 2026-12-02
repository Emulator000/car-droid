// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.setup

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.edit
import app.cardroid.adb.WirelessHelper
import app.cardroid.core.setup.Guide
import app.cardroid.core.setup.SetupFacts
import app.cardroid.core.setup.Step
import app.cardroid.core.setup.StepState
import app.cardroid.helper.Helper
import app.cardroid.pairing.TokenStore
import app.cardroid.safety.Safety
import app.cardroid.stream.CarDisplayService
import app.cardroid.ui.LocalBrand

/** Android 17's local-network permission (the app reaches the key over its Wi-Fi). */
const val LOCAL_NETWORK = "android.permission.ACCESS_LOCAL_NETWORK"

private const val ANDROID_AUTO = "com.google.android.projection.gearhead"

/** What the setup guide remembers itself: things the phone cannot be asked afterwards. */
object SetupPrefs {
    private fun prefs(context: Context) = context.getSharedPreferences("setup", Context.MODE_PRIVATE)

    /** Android Auto opened Car Droid's tile, so its "Unknown sources" is on. */
    fun markAndroidAutoTile(context: Context) = prefs(context).edit { putBoolean("aa-tile", true) }
    fun androidAutoTile(context: Context) = prefs(context).getBoolean("aa-tile", false)

    /** When the user last started the wireless-debugging pairing (0: never). */
    fun markPairingStarted(context: Context) = prefs(context).edit { putLong("pairing-started", System.currentTimeMillis()) }
    fun pairingStartedAt(context: Context) = prefs(context).getLong("pairing-started", 0L)

    /** The user opened a service's sign-in once. */
    fun markAccounts(context: Context) = prefs(context).edit { putBoolean("accounts", true) }
    fun accounts(context: Context) = prefs(context).getBoolean("accounts", false)
}

/** Asks the phone about every step; [helper] is whether the helper answers right now. */
fun readFacts(context: Context, helper: Boolean): SetupFacts {
    fun granted(p: String) = context.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED
    return SetupFacts(
        termsAccepted = Safety.accepted(context),
        notifications = NotificationManagerCompat.from(context).areNotificationsEnabled(),
        localNetwork = if (Build.VERSION.SDK_INT >= 37) granted(LOCAL_NETWORK) else null,
        developerOptions = Settings.Global.getInt(context.contentResolver, Settings.Global.DEVELOPMENT_SETTINGS_ENABLED, 0) == 1,
        wirelessPaired = WirelessHelper.isPaired(context),
        helper = helper,
        keyPaired = runCatching { TokenStore(context).load() != null }.getOrDefault(false),
        // Done once Android Auto lists Car Droid (installed by Google Play, or named so by the step).
        androidAutoTile = AndroidAutoListing.listed(context) || SetupPrefs.androidAutoTile(context),
        accountsVisited = SetupPrefs.accounts(context),
        ordinaryWifi = onOrdinaryWifi(context),
    )
}

/**
 * Whether the phone is on a Wi-Fi with internet (Android checked it): where Android offers
 * wireless debugging. The key's Wi-Fi has no internet, so it never counts.
 */
private fun onOrdinaryWifi(context: Context): Boolean = runCatching {
    val cm = context.getSystemService(android.net.ConnectivityManager::class.java)
    @Suppress("DEPRECATION")
    cm.allNetworks.any { n ->
        val caps = cm.getNetworkCapabilities(n) ?: return@any false
        caps.hasTransport(android.net.NetworkCapabilities.TRANSPORT_WIFI) &&
            caps.hasCapability(android.net.NetworkCapabilities.NET_CAPABILITY_VALIDATED)
    }
}.getOrDefault(false)

/** The step that waits for an ordinary Wi-Fi: what to do first. */
private val WIFI_FIRST = Copy(
    "Do this step at home, on your Wi-Fi",
    "Car Droid pairs with Android's wireless debugging once, on an ordinary Wi-Fi with internet. Connect the phone to your home Wi-Fi (with a Car Droid key: unplug it first, or the phone joins the key's Wi-Fi), then come back here. Afterwards Car Droid starts its helper by itself, in the car too, without Wi-Fi.",
    "Open Wi-Fi settings",
)

/** The wireless-debugging pairing, as Android shows it, one move at a time. */
private val PAIRING_MOVES = listOf(
    "Tap Start pairing: Developer options open.",
    "Open Wireless debugging, turn it on and allow it on this network.",
    "Tap “Pair device with pairing code”: Android shows a six-digit code.",
    "Pull down the notifications: Car Droid's asks for that code. Type it there.",
)

/** A step's words: its title, what it is for and what to do, and its button. */
private class Copy(val title: String, val text: String, val button: String?)

private fun copyOf(step: Step): Copy = when (step) {
    Step.Terms -> Copy("Accept the safety terms", "Car Droid is for passengers and for use while parked.", "Read the terms")
    Step.Notifications -> Copy(
        "Allow notifications",
        "The app shows its status there, and asks there for the wireless-debugging pairing code.",
        "Allow",
    )
    Step.LocalNetwork -> Copy("Allow the local network", "Car Droid reaches a Car Droid key over the key's Wi-Fi.", "Allow")
    Step.DeveloperOptions -> Copy(
        "Turn on developer options",
        "In About phone (Software information on Samsung), tap Build number seven times, then come back here.",
        "Open About phone",
    )
    Step.WirelessDebugging -> Copy(
        "Pair wireless debugging",
        "Once only, on your home Wi-Fi. Car Droid starts its helper through Android's wireless debugging, and Android asks to pair it first:",
        "Start pairing",
    )
    Step.Helper -> Copy(
        "Start the helper",
        "It lets the car show your apps and take the car's touches. If it stops (the phone plugged into the car, an update), Car Droid starts it again by itself, without Wi-Fi. After a phone restart, the first start needs your home Wi-Fi.",
        "Start",
    )
    Step.Key -> Copy(
        "A Car Droid key (optional)",
        "A flashed Car Droid key gives Car Droid the car's whole screen. Plug it into the car and connect the phone with wireless Android Auto: Car Droid pairs with it by itself.",
        "Look for a key",
    )
    Step.AndroidAutoTile -> Copy(
        "Car Droid among Android Auto's apps",
        "Android Auto lists only apps installed from Google Play (its \"Unknown sources\" does not cover Car Droid). Car Droid installs itself again once, named so: tap Update when Android asks.",
        "Set up",
    )
    Step.Accounts -> Copy(
        "Sign in to your services (optional)",
        "Signed in to Chrome on this phone means signed in on the car. Open Streaming accounts below and sign in once.",
        "Show services",
    )
}

/**
 * Does [step]'s one action. [askPermissions] asks for runtime permissions; [showTerms] reopens
 * the safety terms; [showAccounts] opens the streaming accounts.
 */
private fun run(
    context: Context,
    step: Step,
    wifiFirst: Boolean,
    askPermissions: (Array<String>) -> Unit,
    showTerms: () -> Unit,
    showAccounts: () -> Unit,
) {
    fun open(intent: Intent) = runCatching { context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.isSuccess
    if (wifiFirst) {
        open(Intent(Settings.Panel.ACTION_WIFI)) || open(Intent(Settings.ACTION_WIFI_SETTINGS))
        return
    }
    val appDetails = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
    when (step) {
        Step.Terms -> showTerms()
        Step.Notifications -> if (Build.VERSION.SDK_INT >= 33) {
            askPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS))
        } else {
            open(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName))
        }
        Step.LocalNetwork -> askPermissions(arrayOf(LOCAL_NETWORK))
        Step.DeveloperOptions -> open(Intent(Settings.ACTION_DEVICE_INFO_SETTINGS)) || open(Intent(Settings.ACTION_SETTINGS))
        Step.WirelessDebugging -> {
            SetupPrefs.markPairingStarted(context)
            WirelessHelper.beginPairing(context)
            open(Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS))
        }
        Step.Helper -> {
            Helper.request()
            WirelessHelper.start(context)
        }
        Step.Key -> CarDisplayService.start(context)
        Step.AndroidAutoTile -> AndroidAutoListing.start(context)
            ?: open(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", ANDROID_AUTO, null)))
        Step.Accounts -> {
            SetupPrefs.markAccounts(context)
            showAccounts()
        }
    }
    // A denied permission cannot be asked again: the app's settings page is where it is granted.
    if ((step == Step.LocalNetwork || step == Step.Notifications) && !canAsk(context, step)) open(appDetails)
}

private fun canAsk(context: Context, step: Step): Boolean {
    val prefs = context.getSharedPreferences("setup", Context.MODE_PRIVATE)
    val key = "asked-${step.name}"
    val asked = prefs.getInt(key, 0)
    prefs.edit { putInt(key, asked + 1) }
    // Android shows a permission's prompt twice at most; after that, its settings page.
    return asked < 2
}

/**
 * The setup guide: every step with its state, one button on the next one. Optional steps keep
 * their buttons; finished ones show a tick. Shown while anything is left.
 */
@Composable
fun SetupGuideCard(
    guide: Guide,
    carDisplayOn: Boolean,
    showTerms: () -> Unit,
    showAccounts: () -> Unit,
    onChange: () -> Unit,
) {
    val context = LocalContext.current
    val brand = LocalBrand.current
    val colors = MaterialTheme.colorScheme
    val permissions = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { onChange() }
    var showDone by remember { mutableStateOf(false) }
    // When each step's button was last tapped, to keep a second tap from starting it twice.
    val tapped = remember { androidx.compose.runtime.mutableStateMapOf<Step, Long>() }
    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(colors.surfaceContainer).padding(horizontal = 20.dp, vertical = 20.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(if (guide.complete) "All set" else "Set up Car Droid", style = MaterialTheme.typography.titleLarge)
                val done = guide.requiredTotal - guide.requiredLeft
                Text(
                    if (guide.complete) "Every required step is done." else "$done of ${guide.requiredTotal} steps done",
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.onSurfaceVariant,
                )
            }
            Progress(guide.requiredTotal - guide.requiredLeft, guide.requiredTotal)
        }
        for (view in guide.steps) {
            if (view.state == StepState.NotNeeded) continue
            if (view.state == StepState.Done && !showDone) continue
            val wifiFirst = view.step == guide.next && guide.needsOrdinaryWifi
            val copy = if (wifiFirst) WIFI_FIRST else copyOf(view.step)
            Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Marker(view.state)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        copy.title,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = if (view.state == StepState.Next) FontWeight.SemiBold else FontWeight.Medium,
                        color = if (view.state == StepState.Later) colors.onSurfaceVariant else colors.onSurface,
                    )
                    if (view.state == StepState.Next || view.state == StepState.Optional) {
                        Text(copy.text, style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant)
                        if (view.step == Step.WirelessDebugging && !wifiFirst) {
                            PairingMoves()
                        }
                        // The car display already looks for the key: say so instead of a second Turn on.
                        val waiting = view.step == Step.Key && carDisplayOn
                        if (waiting) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                androidx.compose.material3.CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = brand.shape1)
                                Text("Looking for the key…", style = MaterialTheme.typography.bodyMedium, color = colors.onSurface)
                            }
                        }
                        // A step at work locks its button: the helper while it starts, the pairing for
                        // half a minute after it was started, any other step for two seconds.
                        val helperStarting = view.step == Step.Helper && WirelessHelper.isStarting
                        val sincePairing = System.currentTimeMillis() - SetupPrefs.pairingStartedAt(context)
                        val pairingFresh = view.step == Step.WirelessDebugging && !wifiFirst && sincePairing < 30_000
                        val recentlyTapped = (tapped[view.step] ?: 0L) > System.currentTimeMillis() - 2_000
                        if (helperStarting) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                androidx.compose.material3.CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = brand.shape1)
                                Text("Starting the helper…", style = MaterialTheme.typography.bodyMedium, color = colors.onSurface)
                            }
                        }
                        if (view.step == Step.Helper && !helperStarting) {
                            WirelessHelper.startFailure?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = colors.error) }
                        }
                        copy.button?.takeIf { !waiting && !helperStarting }?.let { label ->
                            val enabled = !pairingFresh && !recentlyTapped
                            val act = {
                                tapped[view.step] = System.currentTimeMillis()
                                run(context, view.step, wifiFirst, { permissions.launch(it) }, showTerms, showAccounts)
                                onChange()
                            }
                            if (view.state == StepState.Next) {
                                Button(onClick = act, enabled = enabled, colors = ButtonDefaults.buttonColors(containerColor = brand.shape1, contentColor = colors.onPrimary)) { Text(label) }
                            } else {
                                TextButton(onClick = act, enabled = enabled) { Text(label) }
                            }
                        }
                    }
                }
            }
        }
        val doneCount = guide.steps.count { it.state == StepState.Done }
        if (doneCount > 0) {
            TextButton(onClick = { showDone = !showDone }) { Text(if (showDone) "Hide finished steps" else "Show finished steps ($doneCount)") }
        }
    }
}

/** The pairing's moves on Android's screens, numbered, and the wait for the code once started. */
@Composable
private fun PairingMoves() {
    val context = LocalContext.current
    val brand = LocalBrand.current
    val colors = MaterialTheme.colorScheme
    Column(verticalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(vertical = 4.dp)) {
        PAIRING_MOVES.forEachIndexed { i, move ->
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Box(Modifier.size(22.dp).background(brand.shape2, CircleShape), contentAlignment = Alignment.Center) {
                    Text("${i + 1}", style = MaterialTheme.typography.labelMedium, color = brand.ink)
                }
                Text(move, style = MaterialTheme.typography.bodyMedium, color = colors.onSurface, modifier = Modifier.weight(1f))
            }
        }
        // Started in the last ten minutes: the code is what is missing.
        val started = SetupPrefs.pairingStartedAt(context)
        if (started > 0 && System.currentTimeMillis() - started < 10 * 60_000) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                androidx.compose.material3.CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = brand.shape1)
                Text("Waiting for the code in Car Droid's notification…", style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant)
            }
        }
    }
}

/** A ring that fills as the required steps get done. */
@Composable
private fun Progress(done: Int, total: Int) {
    val brand = LocalBrand.current
    val track = MaterialTheme.colorScheme.outlineVariant
    Canvas(Modifier.size(44.dp)) {
        val stroke = 5.dp.toPx()
        val inset = stroke / 2
        val arcSize = androidx.compose.ui.geometry.Size(size.width - stroke, size.height - stroke)
        drawArc(track, 0f, 360f, false, Offset(inset, inset), arcSize, style = androidx.compose.ui.graphics.drawscope.Stroke(stroke))
        if (total > 0) {
            drawArc(brand.shape1, -90f, 360f * done / total, false, Offset(inset, inset), arcSize, style = androidx.compose.ui.graphics.drawscope.Stroke(stroke, cap = StrokeCap.Round))
        }
    }
}

/** A step's marker: a tick when done, a filled disc for the next one, a ring otherwise. */
@Composable
private fun Marker(state: StepState) {
    val brand = LocalBrand.current
    val colors = MaterialTheme.colorScheme
    Box(Modifier.padding(top = 2.dp).size(22.dp), contentAlignment = Alignment.Center) {
        when (state) {
            StepState.Done -> Box(Modifier.size(22.dp).background(brand.shape2, CircleShape), contentAlignment = Alignment.Center) {
                Canvas(Modifier.size(12.dp)) {
                    val w = 2.dp.toPx()
                    drawLine(brand.ink, Offset(size.width * 0.05f, size.height * 0.55f), Offset(size.width * 0.4f, size.height * 0.9f), w, StrokeCap.Round)
                    drawLine(brand.ink, Offset(size.width * 0.4f, size.height * 0.9f), Offset(size.width * 0.95f, size.height * 0.15f), w, StrokeCap.Round)
                }
            }
            StepState.Next -> Box(Modifier.size(22.dp).background(brand.shape1, CircleShape))
            else -> Canvas(Modifier.size(22.dp)) {
                drawCircle(colors.outline, radius = size.minDimension / 2 - 1.dp.toPx(), style = androidx.compose.ui.graphics.drawscope.Stroke(2.dp.toPx()))
            }
        }
    }
}
