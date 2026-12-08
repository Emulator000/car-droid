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
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.cardroid.accounts.AccountsCard
import app.cardroid.adb.WirelessHelper
import app.cardroid.core.ui.Action
import app.cardroid.ui.label
import app.cardroid.ui.text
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
                        app.cardroid.update.ChangelogDialog(stringResource(R.string.phone_whats_new_title, news.version), listOf(news)) { whatsNew = null }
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
            Text(home.title.text(), style = MaterialTheme.typography.headlineMedium, color = onContainer)
            Text(home.subtitle.text(), style = MaterialTheme.typography.bodyLarge, color = onContainer)
            home.detail?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = brand.onFieldVariant) }
            home.problem?.let {
                Surface(color = colors.errorContainer, contentColor = colors.onErrorContainer, shape = RoundedCornerShape(12.dp)) {
                    Text(it.text(), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(12.dp))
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
@Composable
private fun phaseLabel(phase: Phase): String = stringResource(
    when (phase) {
        Phase.Setup -> R.string.phone_phase_setup
        Phase.Off -> R.string.phone_phase_off
        Phase.Looking -> R.string.phone_phase_looking
        Phase.Ready -> R.string.phone_phase_ready
        Phase.OnCar -> R.string.phone_phase_on_car
        Phase.Paused -> R.string.phone_phase_paused
        Phase.Problem -> R.string.phone_phase_problem
    },
)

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
            Text(stringResource(R.string.phone_details_title), style = MaterialTheme.typography.titleMedium)
            Detail(
                stringResource(R.string.phone_details_helper),
                stringResource(if (s.helper) R.string.phone_details_helper_running else R.string.phone_details_helper_not_running),
                s.helper,
            )
            HorizontalDivider()
            Detail(
                stringResource(R.string.phone_details_key),
                s.where?.let { if (s.link.name == "Connected") stringResource(R.string.phone_details_key_connected, it) else it }
                    ?: stringResource(R.string.phone_details_key_not_looked_for),
                s.link.name == "Connected",
            )
            HorizontalDivider()
            Detail(stringResource(R.string.phone_details_car_display), s.display ?: stringResource(R.string.phone_details_car_display_none), s.display != null)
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
            Text(
                stringResource(if (allowed) R.string.phone_passenger_allowed else R.string.phone_passenger_not_allowed),
                style = MaterialTheme.typography.bodyLarge,
            )
            Text(
                stringResource(if (allowed) R.string.phone_passenger_allowed_summary else R.string.phone_passenger_not_allowed_summary),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        TextButton(onClick = { asking = true }) { Text(stringResource(R.string.phone_passenger_change)) }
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
    // The answer to Set up, a string resource.
    var note by remember { mutableStateOf<Int?>(null) }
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
            Text(stringResource(R.string.phone_aa_listing_title), style = MaterialTheme.typography.bodyLarge)
            Text(
                stringResource(note ?: if (listed) R.string.phone_aa_listing_listed else R.string.phone_aa_listing_not_listed),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (!listed) {
            TextButton(onClick = {
                note = when (listing.start(context)) {
                    app.cardroid.setup.AndroidAutoListing.Start.Started -> R.string.phone_aa_listing_started
                    app.cardroid.setup.AndroidAutoListing.Start.NeedsPermission -> R.string.phone_aa_listing_needs_permission
                    app.cardroid.setup.AndroidAutoListing.Start.Unavailable -> R.string.phone_aa_listing_unavailable.also { listing.reset(context) }
                    app.cardroid.setup.AndroidAutoListing.Start.Failed -> R.string.phone_aa_listing_failed
                }
            }) { Text(stringResource(R.string.phone_aa_listing_set_up)) }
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
            Text(stringResource(R.string.phone_inside_aa_title), style = MaterialTheme.typography.bodyLarge)
            Text(
                stringResource(if (on) R.string.phone_inside_aa_on else R.string.phone_inside_aa_off),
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

/** How the car launcher lays out Continue and the apps: automatic, side by side or one column. */
@Composable
private fun LauncherLayoutRow() {
    val context = LocalContext.current
    val layout by remember { app.cardroid.shell.LauncherLayoutSetting.state(context) }.collectAsState()
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.phone_launcher_layout_title), style = MaterialTheme.typography.bodyLarge)
        Text(
            stringResource(R.string.car_settings_home_summary),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        val choices = app.cardroid.core.shell.LauncherLayout.entries
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
            choices.forEachIndexed { i, choice ->
                SegmentedButton(
                    selected = layout == choice,
                    onClick = { app.cardroid.shell.LauncherLayoutSetting.set(context, choice) },
                    shape = SegmentedButtonDefaults.itemShape(i, choices.size),
                    label = { Text(stringResource(app.cardroid.shell.layoutLabel(choice)), maxLines = 1) },
                )
            }
        }
    }
}

/**
 * What Car Droid shows when it starts on the car: the launcher, or a saved layout (a split screen
 * saved from the car's launcher), one per line. Removing a layout is done on the car.
 */
@Composable
private fun StartLayoutRow() {
    val context = LocalContext.current
    val layouts by remember { app.cardroid.shell.LayoutsSetting.layouts(context) }.collectAsState()
    val start by remember { app.cardroid.shell.LayoutsSetting.start(context) }.collectAsState()
    val chosen = app.cardroid.core.shell.startLayout(layouts, start)
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.car_settings_start_title), style = MaterialTheme.typography.bodyLarge)
        Text(
            stringResource(if (layouts.isEmpty()) R.string.car_settings_start_none else R.string.car_settings_start_summary),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (layouts.isEmpty()) return@Column
        val options = listOf<Pair<String?, String>>(null to stringResource(R.string.car_settings_start_launcher)) +
            layouts.map { it.id to app.cardroid.shell.LayoutsSetting.label(context, it) }
        for ((id, label) in options) {
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable { app.cardroid.shell.LayoutsSetting.setStart(context, id) },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                androidx.compose.material3.RadioButton(selected = chosen?.id == id, onClick = { app.cardroid.shell.LayoutsSetting.setStart(context, id) })
                Text(label, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
            }
        }
    }
}

/** Performance mode, opt-in: the car's full frame rate and bitrate, battery no object. */
@Composable
private fun PerformanceRow() {
    val context = LocalContext.current
    var on by remember { mutableStateOf(app.cardroid.stream.PerformanceSetting.on(context)) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f).padding(end = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(stringResource(R.string.phone_performance_title), style = MaterialTheme.typography.bodyLarge)
            Text(
                stringResource(R.string.phone_performance_summary),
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
        Text(stringResource(R.string.phone_sound_delay_title), style = MaterialTheme.typography.bodyLarge)
        Text(
            stringResource(R.string.phone_sound_delay_summary, ms),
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
                    Text(stringResource(R.string.phone_update_available_title, s.release.version.removePrefix("v")), style = MaterialTheme.typography.titleMedium)
                    Text(
                        stringResource(R.string.phone_update_available_summary),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Button(onClick = { app.cardroid.update.SelfUpdate.install(context) }) { Text(stringResource(R.string.phone_update_button)) }
                }
                app.cardroid.update.SelfUpdate.State.Downloading -> {
                    Text(stringResource(R.string.phone_update_downloading), style = MaterialTheme.typography.titleMedium)
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                }
                is app.cardroid.update.SelfUpdate.State.Failed -> {
                    Text(stringResource(R.string.phone_update_failed_title), style = MaterialTheme.typography.titleMedium)
                    Text(s.arg?.let { stringResource(s.why, it) } ?: stringResource(s.why), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    OutlinedButton(onClick = { app.cardroid.update.SelfUpdate.checkIfDue(context, force = true) }) { Text(stringResource(R.string.phone_update_try_again)) }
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
                Text(stringResource(R.string.phone_updates_title), style = MaterialTheme.typography.bodyLarge)
                Text(
                    stringResource(R.string.phone_updates_summary),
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
            ) { Text(stringResource(R.string.phone_updates_check_now)) }
            val answer = when (val a = asked) {
                null -> null
                app.cardroid.update.SelfUpdate.Asked.Asking -> stringResource(R.string.phone_updates_asking)
                is app.cardroid.update.SelfUpdate.Asked.Latest -> stringResource(R.string.phone_updates_latest, a.installed)
                is app.cardroid.update.SelfUpdate.Asked.Newer -> stringResource(R.string.phone_updates_newer, a.version)
                app.cardroid.update.SelfUpdate.Asked.Failed -> stringResource(R.string.phone_updates_failed)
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
            Text(stringResource(R.string.phone_aa_map_title), style = MaterialTheme.typography.bodyLarge)
            Text(
                stringResource(R.string.phone_aa_map_summary),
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
            Text(stringResource(R.string.phone_wireless_helper_title), style = MaterialTheme.typography.bodyLarge)
            Text(
                stringResource(if (paired) R.string.phone_wireless_helper_paired else R.string.phone_wireless_helper_unpaired),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        TextButton(onClick = {
            WirelessHelper.beginPairing(context)
            runCatching {
                context.startActivity(Intent(android.provider.Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
        }) { Text(stringResource(if (paired) R.string.phone_wireless_helper_pair_again else R.string.phone_wireless_helper_pair)) }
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
    val resources = androidx.compose.ui.platform.LocalResources.current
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
                    resources.getString(R.string.phone_debug_page_on)
                } else {
                    app.cardroid.debug.DebugSettings.lock(context)
                    app.cardroid.debug.AppLog.set(context, false)
                    app.cardroid.debug.KeyLogBus.want(false)
                    resources.getString(R.string.phone_debug_page_off)
                }
                android.widget.Toast.makeText(context, text, android.widget.Toast.LENGTH_SHORT).show()
                onSwitched(taps.on)
            } else if (taps.left <= 5) {
                val toGo = if (taps.on) R.plurals.phone_debug_taps_to_turn_off else R.plurals.phone_debug_taps_to_turn_on
                val text = resources.getQuantityString(toGo, taps.left, taps.left)
                android.widget.Toast.makeText(context, text, android.widget.Toast.LENGTH_SHORT).show()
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
                Text(stringResource(R.string.phone_settings_title), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                // Its label lines up with the card's content edge rather than its own padding.
                TextButton(onClick = { open = !open }, modifier = Modifier.offset(x = 12.dp)) { Text(stringResource(if (open) R.string.phone_card_hide else R.string.phone_card_show)) }
            }
            AnimatedVisibility(open) {
                Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
                    LauncherLayoutRow()
                    StartLayoutRow()
                    HorizontalDivider()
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
