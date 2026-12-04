// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import app.cardroid.accounts.AccountsCard
import app.cardroid.adb.WirelessHelper
import app.cardroid.core.ui.Action
import app.cardroid.core.ui.Home
import app.cardroid.core.ui.Pending
import app.cardroid.core.ui.Phase
import app.cardroid.core.ui.Status
import app.cardroid.core.ui.homeOf
import app.cardroid.helper.Helper
import app.cardroid.pairing.PairingCard
import app.cardroid.pairing.TokenStore
import app.cardroid.stream.CarDisplayService
import app.cardroid.stream.CarStatusBoard
import app.cardroid.ui.CarDroidTheme
import kotlinx.coroutines.delay
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val LOCAL_NETWORK = "android.permission.ACCESS_LOCAL_NETWORK"

/** The phone's own screen of the companion: one clear state at a time, and its one main action. */
class MainActivity : ComponentActivity() {
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setUpAndroidAutoIfAsked(intent)
    }

    /** From the notification after an update that dropped Car Droid from Android Auto's apps. */
    private fun setUpAndroidAutoIfAsked(intent: Intent?) {
        if (intent?.action != app.cardroid.setup.AndroidAutoListing.ACTION_SET_UP) return
        app.cardroid.setup.AndroidAutoListing.clearNotice(this)
        app.cardroid.setup.AndroidAutoListing.start(this)
    }

    override fun onStart() {
        super.onStart()
        // Opened while Car Droid is on the car: this screen's task leaves the recent apps too.
        PhoneRecents.applyNow(this)
        app.cardroid.update.SelfUpdate.checkIfDue(this)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        app.cardroid.setup.AndroidAutoListing.checkOnce(this)
        setUpAndroidAutoIfAsked(intent)
        // Notifications (the service's status) and, on Android 17, the local network (the key).
        val wanted = buildList {
            if (Build.VERSION.SDK_INT >= 33) add(Manifest.permission.POST_NOTIFICATIONS)
            if (Build.VERSION.SDK_INT >= 37) add(LOCAL_NETWORK)
        }.filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        if (wanted.isNotEmpty()) requestPermissions(wanted.toTypedArray(), 1)
        val store = TokenStore(this)
        setContent {
            CarDroidTheme {
                Surface(Modifier.fillMaxSize()) {
                    DisposableEffect(Unit) {
                        val l: (ICarDisplay?) -> Unit = { h -> CarStatusBoard.update { it.copy(helper = h != null) } }
                        Helper.listen(l)
                        Helper.request()
                        onDispose { Helper.unlisten(l) }
                    }
                    var now by remember { mutableLongStateOf(SystemClock.elapsedRealtime()) }
                    LaunchedEffect(Unit) {
                        while (true) {
                            delay(500)
                            now = SystemClock.elapsedRealtime()
                        }
                    }
                    val status by CarStatusBoard.state.collectAsState()
                    val home = homeOf(status, now)
                    val context = LocalContext.current
                    var terms by remember { mutableStateOf(!app.cardroid.safety.Safety.accepted(context)) }
                    var accounts by remember { mutableStateOf(false) }
                    var refresh by remember { mutableIntStateOf(0) }
                    // Every step of the setup asks the phone itself, again every second and a half.
                    val facts by produceState(app.cardroid.core.setup.SetupFacts(), status.helper, refresh) {
                        while (true) {
                            value = withContext(Dispatchers.IO) { app.cardroid.setup.readFacts(context, status.helper) }
                            delay(1_500)
                        }
                    }
                    val guide = app.cardroid.core.setup.guideOf(facts)
                    val guideView = remember { BringIntoViewRequester() }
                    val scope = rememberCoroutineScope()
                    var passengerQuestion by remember {
                        mutableStateOf(app.cardroid.safety.Safety.accepted(context) && !app.cardroid.stream.PassengerSetting.asked(context))
                    }
                    app.cardroid.safety.SafetyGate(terms) {
                        terms = false
                        passengerQuestion = !app.cardroid.stream.PassengerSetting.asked(context)
                        refresh++
                    }
                    app.cardroid.safety.PassengerQuestion(!terms && passengerQuestion) { yes ->
                        app.cardroid.stream.PassengerSetting.answer(context, yes)
                        passengerQuestion = false
                    }
                    var debugUnlocked by remember { mutableStateOf(app.cardroid.debug.DebugSettings.unlocked(context)) }
                    // This version's news, once after an update, once the terms are out of the way.
                    var whatsNew by remember { mutableStateOf(app.cardroid.update.WhatsNew.takeNew(context)) }
                    whatsNew?.takeIf { !terms }?.let { news ->
                        app.cardroid.update.ChangelogDialog("What's new in Car Droid ${news.version}", listOf(news)) { whatsNew = null }
                    }
                    Column(
                        Modifier.safeDrawingPadding().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(16.dp),
                    ) {
                        if (debugUnlocked) DebugMenu()
                        HeroCard(home) { scope.launch { guideView.bringIntoView() } }
                        UpdateCard()
                        val optionalLeft = guide.steps.any { it.state == app.cardroid.core.setup.StepState.Optional }
                        if (!guide.complete || optionalLeft) {
                            Box(Modifier.bringIntoViewRequester(guideView)) {
                                app.cardroid.setup.SetupGuideCard(
                                    guide,
                                    carDisplayOn = status.running,
                                    showTerms = { terms = true },
                                    showAccounts = { accounts = true },
                                    onChange = { refresh++ },
                                )
                            }
                        }
                        DetailsCard(status)
                        AccountsCard(accounts) { accounts = it }
                        AdvancedCard(store)
                        SafetyCard()
                        VersionRow(debugUnlocked) { debugUnlocked = it }
                    }
                }
            }
        }
    }
}

/** Runs [action] and marks it pending, so its button shows progress until the key answers. */
private fun perform(context: Context, action: Action) {
    CarStatusBoard.update { it.copy(pending = Pending(action, SystemClock.elapsedRealtime()), problem = null) }
    when (action) {
        Action.TurnOn -> CarDisplayService.start(context)
        Action.TryAgain -> {
            CarDisplayService.start(context, CarDisplayService.ACTION_STOP)
            CarDisplayService.start(context)
        }
        Action.TurnOff -> CarDisplayService.start(context, CarDisplayService.ACTION_STOP)
        Action.ShowOnCar -> CarDisplayService.start(context, CarDisplayService.ACTION_MIRROR)
        Action.BackToAndroidAuto -> CarDisplayService.start(context, CarDisplayService.ACTION_BACK_TO_ANDROID_AUTO)
        Action.SetUp -> {
            Helper.request()
            if (WirelessHelper.isPaired(context)) {
                WirelessHelper.start(context)
            } else {
                // One-time pairing with the phone's wireless debugging: the code goes in our notification.
                WirelessHelper.beginPairing(context)
                runCatching {
                    context.startActivity(Intent(android.provider.Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                }
            }
        }
    }
}

private fun Action.label(): String = when (this) {
    Action.SetUp -> "Continue setup"
    Action.TurnOn -> "Turn on"
    Action.TurnOff -> "Turn off"
    Action.ShowOnCar -> "Show on the car"
    Action.BackToAndroidAuto -> "Back to Android Auto"
    Action.TryAgain -> "Try again"
}

@Composable
private fun HeroCard(home: Home, showSetup: () -> Unit) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    val brand = app.cardroid.ui.LocalBrand.current
    val onContainer = brand.onField
    // The brand's field with its corner shapes: the mark, the state in Unbounded, the one action.
    app.cardroid.ui.BrandField(Modifier.fillMaxWidth().clip(RoundedCornerShape(28.dp)), shapeScale = 1.6f) {
        Column(Modifier.padding(horizontal = 24.dp, vertical = 22.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            app.cardroid.ui.Wordmark(Modifier.padding(bottom = 18.dp), markSize = 34.dp)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                val (pillBg, pillFg) = phasePill(home.phase)
                app.cardroid.ui.Pill(phaseLabel(home.phase), background = pillBg, color = pillFg)
                if (home.busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.5.dp, color = onContainer)
            }
            Text(home.title, style = MaterialTheme.typography.headlineMedium, color = onContainer)
            Text(home.subtitle, style = MaterialTheme.typography.bodyLarge, color = onContainer)
            home.detail?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = brand.onFieldVariant) }
            home.problem?.let {
                Surface(color = colors.errorContainer, contentColor = colors.onErrorContainer, shape = RoundedCornerShape(12.dp)) {
                    Text(it, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(12.dp))
                }
            }
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.padding(top = 4.dp),
            ) {
                val pendingPrimary = home.busy && home.primary != Action.TurnOff
                Button(
                    enabled = !pendingPrimary,
                    colors = androidx.compose.material3.ButtonDefaults.buttonColors(containerColor = brand.shape2, contentColor = brand.ink),
                    onClick = { if (home.primary == Action.SetUp) showSetup() else perform(context, home.primary) },
                ) {
                    if (pendingPrimary) {
                        CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                        Box(Modifier.size(8.dp))
                    }
                    Text(home.primary.label())
                }
                home.secondary?.let { a ->
                    TextButton(onClick = { perform(context, a) }, colors = androidx.compose.material3.ButtonDefaults.textButtonColors(contentColor = onContainer)) { Text(a.label()) }
                }
            }
        }
    }
}

/** The state in a word or two, for the header's pill. */
private fun phaseLabel(phase: Phase): String = when (phase) {
    Phase.Setup -> "Setup needed"
    Phase.Off -> "Car display off"
    Phase.Looking -> "Car display on"
    Phase.Ready -> "Connected"
    Phase.OnCar -> "On the car"
    Phase.Paused -> "Paused"
    Phase.Problem -> "Problem"
}

/** The pill's colours: ice when ready, the error's container when something is wrong. */
@Composable
private fun phasePill(phase: Phase): Pair<Color, Color> {
    val brand = app.cardroid.ui.LocalBrand.current
    val colors = MaterialTheme.colorScheme
    return when (phase) {
        Phase.Ready, Phase.OnCar -> brand.shape2 to brand.ink
        Phase.Problem -> colors.errorContainer to colors.onErrorContainer
        Phase.Setup -> brand.shape1 to Color.White
        else -> brand.onField.copy(alpha = 0.14f) to brand.onField
    }
}

@Composable
private fun DetailsCard(s: Status) {
    ElevatedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(horizontal = 24.dp, vertical = 20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text("Details", style = MaterialTheme.typography.titleMedium)
            Detail("Helper", if (s.helper) "running" else "not running", s.helper)
            HorizontalDivider()
            Detail("Key", s.where?.let { if (s.link.name == "Connected") "connected: $it" else it } ?: "not looked for yet", s.link.name == "Connected")
            HorizontalDivider()
            Detail("Car display", s.display ?: "not created yet", s.display != null)
        }
    }
}

@Composable
private fun Detail(label: String, value: String, good: Boolean) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(Modifier.size(10.dp).background(if (good) MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.outline, CircleShape))
        Text(label, style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f))
        Text(value, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Passenger use for Car Droid inside Android Auto: the answer given, changed by asking again. */
@Composable
private fun PassengerRow() {
    val context = LocalContext.current
    var allowed by remember { mutableStateOf(app.cardroid.stream.PassengerSetting.on(context)) }
    var asking by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f).padding(end = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text("Passenger use: " + if (allowed) "allowed" else "not allowed", style = MaterialTheme.typography.bodyLarge)
            Text(
                "Car Droid inside Android Auto: " + if (allowed) {
                    "the picture stays while the car moves, for passengers only."
                } else {
                    "the picture pauses while the car moves."
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        TextButton(onClick = { asking = true }) { Text("Change") }
    }
    app.cardroid.safety.PassengerQuestion(asking) { yes ->
        app.cardroid.stream.PassengerSetting.answer(context, yes)
        allowed = yes
        asking = false
    }
}

/**
 * Car Droid among Android Auto's apps (the mode inside Android Auto): Android Auto lists it only
 * as installed by Google Play, so Car Droid installs itself again once through Android's
 * installer, named so. Only in builds that have the car app (not the Play Store's).
 */
@Composable
private fun AndroidAutoAppRow() {
    val context = LocalContext.current
    val listing = app.cardroid.setup.AndroidAutoListing
    var listed by remember { mutableStateOf(listing.listed(context)) }
    var note by remember { mutableStateOf<String?>(null) }
    // Back from the installer or from the permission page: what Android now records.
    val owner = androidx.lifecycle.compose.LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val o = androidx.lifecycle.LifecycleEventObserver { _, e ->
            if (e == androidx.lifecycle.Lifecycle.Event.ON_RESUME) {
                listing.settle(context)
                listed = listing.listed(context)
            }
        }
        owner.lifecycle.addObserver(o)
        onDispose { owner.lifecycle.removeObserver(o) }
    }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f).padding(end = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text("Car Droid in Android Auto's apps", style = MaterialTheme.typography.bodyLarge)
            Text(
                note ?: if (listed) {
                    "Android Auto lists Car Droid. If it is missing there, restart the phone once."
                } else {
                    "Android Auto lists only apps installed from Google Play. Car Droid installs itself again once, named so: tap Update when Android asks."
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (!listed) {
            TextButton(onClick = {
                note = when (listing.start(context)) {
                    app.cardroid.setup.AndroidAutoListing.Start.Started -> "Tap Update. Car Droid restarts; open it again to see the result."
                    app.cardroid.setup.AndroidAutoListing.Start.NeedsPermission -> "Allow Car Droid to install apps, come back and tap Set up again."
                    app.cardroid.setup.AndroidAutoListing.Start.Unavailable -> "This phone dropped Google Play's name both ways. Tap Set up to try again from the start.".also { listing.reset(context) }
                    app.cardroid.setup.AndroidAutoListing.Start.Failed -> "Android's installer could not be started. Is the helper running?"
                }
            }) { Text("Set up") }
        }
    }
}

/**
 * With a Car Droid key, Car Droid shows full screen; the user may choose to see it inside
 * Android Auto instead (its map area, Android Auto's frame around it).
 */
@Composable
private fun InsideAndroidAutoRow() {
    val context = LocalContext.current
    var on by remember { mutableStateOf(app.cardroid.stream.InsideAndroidAutoSetting.on(context)) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f).padding(end = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text("Inside Android Auto, also with a Car Droid key", style = MaterialTheme.typography.bodyLarge)
            Text(
                if (on) {
                    "Car Droid opens inside Android Auto, among its apps, even with a Car Droid key in the car. No full screen."
                } else {
                    "With a Car Droid key in the car, Car Droid takes the whole screen. On: it opens inside Android Auto instead."
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(checked = on, onCheckedChange = {
            on = it
            app.cardroid.stream.InsideAndroidAutoSetting.set(context, it)
            CarDisplayService.start(context, CarDisplayService.ACTION_INSIDE_ANDROID_AUTO)
        })
    }
}

/** Performance mode, opt-in: the car's full frame rate and bitrate, battery no object. */
@Composable
private fun PerformanceRow() {
    val context = LocalContext.current
    var on by remember { mutableStateOf(app.cardroid.stream.PerformanceSetting.on(context)) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f).padding(end = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text("Performance mode", style = MaterialTheme.typography.bodyLarge)
            Text(
                "The car's full frame rate and picture quality (60 fps on most cars) and Android Auto's map as fast as the phone can capture it. Uses much more battery and warms the phone.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(checked = on, onCheckedChange = {
            on = it
            app.cardroid.stream.PerformanceSetting.set(context, it)
            CarDisplayService.start(context, CarDisplayService.ACTION_PERFORMANCE)
        })
    }
}

/**
 * How long the car's picture waits for its sound: for a car whose sound comes out later than its
 * picture (the key holds each picture back while sound plays). Takes effect at once.
 */
@Composable
private fun SoundDelayRow() {
    val context = LocalContext.current
    var ms by remember { mutableStateOf(app.cardroid.stream.SoundDelaySetting.load(context)) }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text("Sound and picture", style = MaterialTheme.typography.bodyLarge)
        Text(
            "The picture waits $ms ms for the sound while something plays. Raise it if the sound comes after the picture in your car, lower it if it comes before.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Slider(
            value = ms.toFloat(),
            onValueChange = { ms = app.cardroid.core.display.soundDelayMs(it.toInt()) },
            onValueChangeFinished = { app.cardroid.stream.SoundDelaySetting.set(context, ms) },
            valueRange = 0f..app.cardroid.core.display.SOUND_DELAY_MAX_MS.toFloat(),
            steps = app.cardroid.core.display.SOUND_DELAY_MAX_MS / app.cardroid.core.display.SOUND_DELAY_STEP_MS - 1,
        )
    }
}

/** A newer Car Droid on GitHub: its version and the button that updates (Android's installer asks once). */
@Composable
private fun UpdateCard() {
    val context = LocalContext.current
    val state by app.cardroid.update.SelfUpdate.state.collectAsState()
    val s = state
    if (s is app.cardroid.update.SelfUpdate.State.None) return
    ElevatedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            when (s) {
                is app.cardroid.update.SelfUpdate.State.Available -> {
                    Text("Car Droid ${s.release.version.removePrefix("v")} is out", style = MaterialTheme.typography.titleMedium)
                    Text(
                        "Downloaded from the project's GitHub releases and checked before Android installs it. Car Droid stays among Android Auto's apps.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Button(onClick = { app.cardroid.update.SelfUpdate.install(context) }) { Text("Update") }
                }
                app.cardroid.update.SelfUpdate.State.Downloading -> {
                    Text("Downloading the update…", style = MaterialTheme.typography.titleMedium)
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                }
                is app.cardroid.update.SelfUpdate.State.Failed -> {
                    Text("The update did not install", style = MaterialTheme.typography.titleMedium)
                    Text(s.why.replaceFirstChar { it.uppercase() } + ".", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    OutlinedButton(onClick = { app.cardroid.update.SelfUpdate.checkIfDue(context, force = true) }) { Text("Try again") }
                }
                app.cardroid.update.SelfUpdate.State.None -> Unit
            }
        }
    }
}

/** Whether Car Droid looks for its newer releases on GitHub, and a check at once. */
@Composable
private fun UpdatesRow() {
    val context = LocalContext.current
    var on by remember { mutableStateOf(app.cardroid.update.SelfUpdate.enabled(context)) }
    val asked by app.cardroid.update.SelfUpdate.asked.collectAsState()
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Column(Modifier.weight(1f).padding(end = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text("Check for updates", style = MaterialTheme.typography.bodyLarge)
                Text(
                    "Each time Car Droid starts, and every 15 minutes at most while it runs, it asks GitHub for its latest release; nothing about you is sent. A newer version is offered at the top of this screen, never installed without you.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Switch(checked = on, onCheckedChange = {
                on = it
                app.cardroid.update.SelfUpdate.setEnabled(context, it)
            })
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            // Its label lines up with the row's text rather than its own padding.
            TextButton(
                onClick = { app.cardroid.update.SelfUpdate.checkNow(context) },
                enabled = asked != app.cardroid.update.SelfUpdate.Asked.Asking,
                modifier = Modifier.offset(x = (-12).dp),
            ) { Text("Check now") }
            val answer = when (val a = asked) {
                null -> null
                app.cardroid.update.SelfUpdate.Asked.Asking -> "Asking GitHub…"
                is app.cardroid.update.SelfUpdate.Asked.Latest -> "Car Droid ${a.installed} is the latest."
                is app.cardroid.update.SelfUpdate.Asked.Newer -> "Car Droid ${a.version} is out: Update is at the top."
                app.cardroid.update.SelfUpdate.Asked.Failed -> "GitHub could not be reached. Try again later."
            }
            answer?.let {
                Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.offset(x = (-12).dp))
            }
        }
    }
}

/** Android Auto's map inside the car launcher, opt-in (Android Auto keeps drawing in the background). */
@Composable
private fun AndroidAutoMapRow() {
    val context = LocalContext.current
    var on by remember { mutableStateOf(app.cardroid.shell.CarScreenSetting.inLauncher(context)) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f).padding(end = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text("Android Auto's map in the launcher", style = MaterialTheme.typography.bodyLarge)
            Text(
                "Keeps Android Auto drawing in the background so its map sits beside your apps; uses more battery. Off: the Maps tile opens Android Auto.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(checked = on, onCheckedChange = {
            on = it
            app.cardroid.shell.CarScreenSetting.set(context, it)
            CarDisplayService.start(context, CarDisplayService.ACTION_ANDROID_AUTO_MAP)
        })
    }
}

/**
 * The helper without a PC: paired once with the phone's wireless debugging, the app starts its
 * helper by itself after a reboot or when it stops.
 */
@Composable
private fun WirelessHelperRow() {
    val context = LocalContext.current
    val paired = remember { WirelessHelper.isPaired(context) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text("Start the helper without a PC", style = MaterialTheme.typography.bodyLarge)
            Text(
                if (paired) "Paired with wireless debugging." else "Pair once: in Wireless debugging, tap “Pair device with pairing code” and type the code in our notification.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        TextButton(onClick = {
            WirelessHelper.beginPairing(context)
            runCatching {
                context.startActivity(Intent(android.provider.Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
        }) { Text(if (paired) "Pair again" else "Pair") }
    }
}

/** The safety terms, always readable; first accepted in the gate at start. */
@Composable
private fun SafetyCard() {
    ElevatedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(horizontal = 24.dp, vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(app.cardroid.safety.Safety.TITLE, style = MaterialTheme.typography.titleMedium)
            app.cardroid.safety.SafetyText()
        }
    }
}

/** ⋮ at the top, once the debug page is unlocked: the way to it. */
@Composable
private fun DebugMenu() {
    val context = LocalContext.current
    var open by remember { mutableStateOf(false) }
    var changelog by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
        Box {
            TextButton(onClick = { open = true }) { Text("⋮", style = MaterialTheme.typography.titleLarge) }
            androidx.compose.material3.DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                androidx.compose.material3.DropdownMenuItem(
                    text = { Text("Debug") },
                    onClick = {
                        open = false
                        app.cardroid.debug.openDebugPage(context)
                    },
                )
                androidx.compose.material3.DropdownMenuItem(
                    text = { Text("Changelog") },
                    onClick = {
                        open = false
                        changelog = true
                    },
                )
            }
            if (changelog) {
                app.cardroid.update.ChangelogDialog("Changelog", app.cardroid.update.WhatsNew.sections(context)) { changelog = false }
            }
        }
    }
}

/**
 * The app's version, at the bottom. Ten quick taps turn the debug page on (⋮ at the top), as
 * Android's own build number does for its developer options; ten more turn it off again, with its
 * debug logging and the key's log.
 */
@Composable
private fun VersionRow(unlocked: Boolean, onSwitched: (Boolean) -> Unit) {
    val context = LocalContext.current
    val taps = remember(unlocked) { app.cardroid.core.debug.TapSwitch(on = unlocked) }
    Text(
        "Car Droid ${app.cardroid.BuildConfig.VERSION_NAME}",
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        textAlign = androidx.compose.ui.text.style.TextAlign.Center,
        modifier = Modifier.fillMaxWidth().clickable {
            if (taps.tap(SystemClock.elapsedRealtime())) {
                val text = if (taps.on) {
                    app.cardroid.debug.DebugSettings.unlock(context)
                    "Debug page on: ⋮ at the top"
                } else {
                    app.cardroid.debug.DebugSettings.lock(context)
                    app.cardroid.debug.AppLog.set(context, false)
                    app.cardroid.debug.KeyLogBus.want(false)
                    "Debug page off"
                }
                android.widget.Toast.makeText(context, text, android.widget.Toast.LENGTH_SHORT).show()
                onSwitched(taps.on)
            } else if (taps.left <= 5) {
                val what = if (taps.on) "turn the debug page off" else "for the debug page"
                android.widget.Toast.makeText(context, "${taps.left} more taps to $what", android.widget.Toast.LENGTH_SHORT).show()
            }
        }.padding(vertical = 12.dp),
    )
}

/** Settings and the pairing with an agent on a PC, out of the way. */
@Composable
private fun AdvancedCard(store: TokenStore) {
    var open by remember { mutableStateOf(false) }
    ElevatedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(horizontal = 24.dp, vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Settings", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                // Its label lines up with the card's content edge rather than its own padding.
                TextButton(onClick = { open = !open }, modifier = Modifier.offset(x = 12.dp)) { Text(if (open) "Hide" else "Show") }
            }
            AnimatedVisibility(open) {
                Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
                    PerformanceRow()
                    SoundDelayRow()
                    HorizontalDivider()
                    PassengerRow()
                    HorizontalDivider()
                    if (app.cardroid.setup.AndroidAutoListing.hasCarApp(LocalContext.current)) {
                        AndroidAutoAppRow()
                        HorizontalDivider()
                        InsideAndroidAutoRow()
                        HorizontalDivider()
                    }
                    AndroidAutoMapRow()
                    HorizontalDivider()
                    UpdatesRow()
                    HorizontalDivider()
                    WirelessHelperRow()
                    HorizontalDivider()
                    PairingCard(store)
                }
            }
        }
    }
}
