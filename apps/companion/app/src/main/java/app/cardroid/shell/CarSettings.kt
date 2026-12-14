// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.cardroid.BuildConfig
import app.cardroid.R
import app.cardroid.core.display.SOUND_DELAY_MAX_MS
import app.cardroid.core.display.SOUND_DELAY_STEP_MS
import app.cardroid.core.display.soundDelayMs
import app.cardroid.core.shell.LauncherLayout
import app.cardroid.stream.CarDisplayService
import app.cardroid.stream.InsideAndroidAutoSetting
import app.cardroid.stream.PassengerSetting
import app.cardroid.stream.PerformanceSetting
import app.cardroid.stream.SoundDelaySetting
import app.cardroid.update.SelfUpdate
import app.cardroid.ui.LocalBrand

/**
 * Car Droid's settings on the car, in the launcher's place (the rail's gear): what makes sense to
 * change from the car's seat, at a car's touch sizes, and the way to the phone's own settings.
 * The launcher's layout, whether apps fill their place, and updates always; inside Android Auto
 * passenger use, which turns off here but turns on only on the phone, behind its own question (this
 * is the driver's screen). With a key (full screen) also the picture's wait for the sound,
 * performance mode, Android Auto's map in the launcher and the way into Android Auto instead, which
 * inside it have nothing to act on.
 */
@Composable
internal fun CarSettings(insideAndroidAuto: Boolean) {
    val context = LocalContext.current
    val brand = LocalBrand.current
    val colors = MaterialTheme.colorScheme
    Box(Modifier.fillMaxSize().clip(RoundedCornerShape(28.dp)).background(colors.background)) {
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(start = 20.dp, end = 20.dp, top = 20.dp, bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            // On the brand's field, as the launcher's header: the title, and the phone's settings.
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(brand.field).padding(start = 24.dp, end = 14.dp, top = 14.dp, bottom = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Icon(painterResource(R.drawable.ic_rail_settings), contentDescription = null, tint = brand.shape2, modifier = Modifier.size(30.dp))
                Text(
                    stringResource(R.string.car_settings_title),
                    style = MaterialTheme.typography.headlineSmall,
                    color = brand.onField,
                    modifier = Modifier.weight(1f),
                )
                // The phone's own settings, in a window on the car (what the gear opened before).
                Row(
                    Modifier.height(56.dp).clip(RoundedCornerShape(28.dp)).background(brand.shape2)
                        .clickable { openPhoneSettings(context) }.padding(horizontal = 20.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(painterResource(R.drawable.ic_phone), contentDescription = null, tint = brand.ink, modifier = Modifier.size(22.dp))
                    Text(stringResource(R.string.car_rail_phone_settings), style = MaterialTheme.typography.titleMedium, color = brand.ink, maxLines = 1)
                }
            }
            LayoutCard()
            StartCard()
            // Android before 14 has no way to make a portrait-only app fill a wide display.
            if (android.os.Build.VERSION.SDK_INT >= 34) {
                var fill by remember { mutableStateOf(FillSetting.on(context)) }
                SwitchCard(stringResource(R.string.car_settings_fill_title), stringResource(R.string.car_settings_fill_summary), fill) {
                    fill = it
                    FillSetting.set(context, it)
                }
            }
            if (insideAndroidAuto) PassengerCard()
            UpdatesCard()
            if (!insideAndroidAuto) {
                Text(
                    stringResource(R.string.car_settings_key_section),
                    style = MaterialTheme.typography.titleMedium,
                    color = colors.onSurfaceVariant,
                    modifier = Modifier.padding(start = 8.dp, top = 6.dp),
                )
                SoundDelayCard()
                var performance by remember { mutableStateOf(PerformanceSetting.on(context)) }
                SwitchCard(stringResource(R.string.phone_performance_title), stringResource(R.string.phone_performance_summary), performance) {
                    performance = it
                    PerformanceSetting.set(context, it)
                    CarDisplayService.start(context, CarDisplayService.ACTION_PERFORMANCE)
                }
                var map by remember { mutableStateOf(CarScreenSetting.inLauncher(context)) }
                SwitchCard(stringResource(R.string.phone_aa_map_title), stringResource(R.string.phone_aa_map_summary), map) {
                    map = it
                    CarScreenSetting.set(context, it)
                    CarDisplayService.start(context, CarDisplayService.ACTION_ANDROID_AUTO_MAP)
                }
                // On: the car goes to Android Auto at once, with Car Droid among its apps.
                if (app.cardroid.setup.AndroidAutoListing.hasCarApp(context)) {
                    var inside by remember { mutableStateOf(InsideAndroidAutoSetting.on(context)) }
                    SwitchCard(
                        stringResource(R.string.phone_inside_aa_title),
                        stringResource(if (inside) R.string.phone_inside_aa_on else R.string.phone_inside_aa_off),
                        inside,
                    ) {
                        inside = it
                        InsideAndroidAutoSetting.set(context, it)
                        CarDisplayService.start(context, CarDisplayService.ACTION_INSIDE_ANDROID_AUTO)
                    }
                }
            }
            Text(
                "Car Droid ${BuildConfig.VERSION_NAME}",
                style = MaterialTheme.typography.bodyMedium,
                color = colors.onSurfaceVariant,
                textAlign = TextAlign.Center,
                modifier = Modifier.fillMaxWidth().padding(top = 6.dp),
            )
        }
    }
}

/** A setting on a panel: its title and what it does, then [content]. */
@Composable
private fun SettingCard(title: String, summary: String, onClick: (() -> Unit)? = null, end: (@Composable () -> Unit)? = null, content: (@Composable () -> Unit)? = null) {
    val colors = MaterialTheme.colorScheme
    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(colors.surfaceContainer)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = 22.dp, vertical = 18.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(title, style = MaterialTheme.typography.titleLarge, color = colors.onSurface)
                Text(summary, style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant)
            }
            end?.invoke()
        }
        content?.invoke()
    }
}

/** A setting that is on or off: a tap anywhere on its panel switches it. */
@Composable
private fun SwitchCard(title: String, summary: String, on: Boolean, onChange: (Boolean) -> Unit) {
    SettingCard(title, summary, onClick = { onChange(!on) }, end = { Switch(checked = on, onCheckedChange = onChange) })
}

/**
 * Passenger use inside Android Auto: off with a tap; on only through its own question in Car
 * Droid on the phone, never from the driver's screen. (While the car moves without it the whole
 * car screen is paused, so this page shows then only with it on.)
 */
@Composable
private fun PassengerCard() {
    val context = LocalContext.current
    var allowed by remember { mutableStateOf(PassengerSetting.on(context)) }
    SettingCard(
        stringResource(if (allowed) R.string.phone_passenger_allowed else R.string.phone_passenger_not_allowed),
        stringResource(if (allowed) R.string.phone_passenger_allowed_summary else R.string.phone_passenger_not_allowed_summary),
        end = if (allowed) {
            {
                Pill(stringResource(R.string.car_settings_passenger_turn_off)) {
                    PassengerSetting.answer(context, false)
                    allowed = false
                }
            }
        } else {
            null
        },
    ) {
        if (!allowed) {
            Text(stringResource(R.string.car_settings_passenger_on_phone), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** Whether Car Droid looks for its newer releases, a check at once and its answer; updating is the phone's. */
@Composable
private fun UpdatesCard() {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    var on by remember { mutableStateOf(SelfUpdate.enabled(context)) }
    val asked by SelfUpdate.asked.collectAsState()
    SettingCard(
        stringResource(R.string.phone_updates_title),
        stringResource(R.string.car_settings_updates_summary),
        onClick = {
            on = !on
            SelfUpdate.setEnabled(context, on)
        },
        end = {
            Switch(checked = on, onCheckedChange = {
                on = it
                SelfUpdate.setEnabled(context, it)
            })
        },
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Pill(stringResource(R.string.phone_updates_check_now), enabled = asked != SelfUpdate.Asked.Asking) { SelfUpdate.checkNow(context) }
            val answer = when (val a = asked) {
                null -> null
                SelfUpdate.Asked.Asking -> stringResource(R.string.phone_updates_asking)
                is SelfUpdate.Asked.Latest -> stringResource(R.string.phone_updates_latest, a.installed)
                is SelfUpdate.Asked.Newer -> stringResource(R.string.car_settings_updates_newer, a.version)
                SelfUpdate.Asked.Failed -> stringResource(R.string.phone_updates_failed)
            }
            if (answer != null) Text(answer, style = MaterialTheme.typography.bodyLarge, color = colors.onSurface, modifier = Modifier.weight(1f))
        }
    }
}

/** A button as a pill, at a car's touch size. */
@Composable
private fun Pill(label: String, enabled: Boolean = true, onClick: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Box(
        Modifier.height(56.dp).clip(RoundedCornerShape(28.dp)).background(colors.surfaceContainerHighest)
            .clickable(enabled = enabled, onClick = onClick).padding(horizontal = 22.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, style = MaterialTheme.typography.titleMedium, color = if (enabled) colors.onSurface else colors.onSurfaceVariant, maxLines = 1)
    }
}

/** The launcher's layout: automatic, side by side or one column, as three large choices. */
@Composable
private fun LayoutCard() {
    val context = LocalContext.current
    val layout by remember { LauncherLayoutSetting.state(context) }.collectAsState()
    SettingCard(stringResource(R.string.car_settings_home_title), stringResource(R.string.car_settings_home_summary)) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            for (choice in LauncherLayout.entries) {
                Choice(stringResource(layoutLabel(choice)), selected = layout == choice) { LauncherLayoutSetting.set(context, choice) }
            }
        }
    }
}

/** What Car Droid shows when it starts on the car: the launcher, or one of the saved layouts. */
@Composable
private fun StartCard() {
    val context = LocalContext.current
    val layouts by remember { LayoutsSetting.layouts(context) }.collectAsState()
    val start by remember { LayoutsSetting.start(context) }.collectAsState()
    val chosen = app.cardroid.core.shell.startLayout(layouts, start)
    SettingCard(
        stringResource(R.string.car_settings_start_title),
        stringResource(if (layouts.isEmpty()) R.string.car_settings_start_none else R.string.car_settings_start_summary),
        content = if (layouts.isEmpty()) null else {
            {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Choice(stringResource(R.string.car_settings_start_launcher), selected = chosen == null) { LayoutsSetting.setStart(context, null) }
                    for (l in layouts) {
                        val label = remember(l) { LayoutsSetting.label(context, l) }
                        Choice(label, selected = chosen?.id == l.id) { LayoutsSetting.setStart(context, l.id) }
                    }
                }
            }
        },
    )
}

/** A choice among a few, as a large pill: the chosen one in the brand's ice. */
@Composable
private fun Choice(label: String, selected: Boolean, onClick: () -> Unit) {
    val brand = LocalBrand.current
    val colors = MaterialTheme.colorScheme
    Box(
        Modifier.height(56.dp).widthIn(min = 120.dp).clip(RoundedCornerShape(28.dp))
            .background(if (selected) brand.shape2 else colors.surfaceContainerHighest)
            .clickable(onClick = onClick).padding(horizontal = 22.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, style = MaterialTheme.typography.titleMedium, color = if (selected) brand.ink else colors.onSurface, maxLines = 1)
    }
}

/** The name of a launcher layout, as the settings on the phone and on the car show it. */
internal fun layoutLabel(layout: LauncherLayout): Int = when (layout) {
    LauncherLayout.AUTO -> R.string.car_settings_layout_auto
    LauncherLayout.SIDE_BY_SIDE -> R.string.car_settings_layout_side_by_side
    LauncherLayout.ONE_COLUMN -> R.string.car_settings_layout_one_column
}

/**
 * How long the picture waits for its sound: the slider, and a step shorter or longer by a tap
 * on either side (a car's screen is no place for fine dragging). Takes effect at once.
 */
@Composable
private fun SoundDelayCard() {
    val context = LocalContext.current
    val brand = LocalBrand.current
    var ms by remember { mutableIntStateOf(SoundDelaySetting.load(context)) }
    fun set(value: Int) {
        ms = soundDelayMs(value)
        SoundDelaySetting.set(context, ms)
    }
    SettingCard(stringResource(R.string.phone_sound_delay_title), stringResource(R.string.phone_sound_delay_summary, ms)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            StepButton("−", stringResource(R.string.car_settings_sound_shorter)) { set(ms - SOUND_DELAY_STEP_MS) }
            Slider(
                value = ms.toFloat(),
                onValueChange = { ms = soundDelayMs(it.toInt()) },
                onValueChangeFinished = { SoundDelaySetting.set(context, ms) },
                valueRange = 0f..SOUND_DELAY_MAX_MS.toFloat(),
                steps = SOUND_DELAY_MAX_MS / SOUND_DELAY_STEP_MS - 1,
                modifier = Modifier.weight(1f),
            )
            StepButton("+", stringResource(R.string.car_settings_sound_longer)) { set(ms + SOUND_DELAY_STEP_MS) }
        }
        Text("$ms ms", style = MaterialTheme.typography.titleMedium, color = brand.shape2, modifier = Modifier.padding(start = 4.dp))
    }
}

@Composable
private fun StepButton(sign: String, label: String, onClick: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Box(
        Modifier.size(56.dp).clip(CircleShape).background(colors.surfaceContainerHighest).clickable(onClickLabel = label, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(sign, style = MaterialTheme.typography.headlineSmall, color = colors.onSurface)
    }
}
