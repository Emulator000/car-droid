// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import app.cardroid.debug.AppLog
import app.cardroid.core.shell.COMPACT_RAIL_DP
import app.cardroid.core.shell.RAIL_DP
import app.cardroid.core.shell.RailDrag
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.input.pointer.PointerEventPass
import android.content.Context
import android.content.Intent
import android.telecom.TelecomManager
import android.os.Bundle
import android.telephony.TelephonyManager
import android.text.format.DateFormat
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.draw.rotate
import kotlinx.coroutines.launch
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.offset
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.ui.composed
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import app.cardroid.core.shell.SavedLayout
import app.cardroid.core.shell.isSaved
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import androidx.core.graphics.drawable.toBitmap
import app.cardroid.R
import app.cardroid.core.shell.CALL_HISTORY_TYPE
import app.cardroid.core.shell.CallsTarget
import app.cardroid.core.shell.callsTarget
import app.cardroid.core.sites.Seen
import app.cardroid.core.sites.StreamingSite
import app.cardroid.core.sites.rankSites
import app.cardroid.core.sites.shippedSites
import app.cardroid.ui.CarDroidTheme
import app.cardroid.ui.CornerShapes
import app.cardroid.ui.LocalBrand
import app.cardroid.ui.Overline
import app.cardroid.ui.Pill
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import java.util.Date
import java.util.Locale

/** One app the launcher can start. */
class CarApp(val label: String, val pkg: String, val activity: String, val icon: ImageBitmap)

/**
 * A recent app or service in the launcher's Continue row. A service says it is the website, as in
 * the Watch panel: its app of the same name (YouTube's, for one) can be there too.
 */
class RecentItem(val key: String, val label: String, val icon: ImageBitmap?, @androidx.annotation.StringRes val note: Int = R.string.car_continue_card, val open: () -> Unit)

/** A streaming service as the launcher shows it. */
class CarSite(val site: StreamingSite, val icon: ImageBitmap?, val installed: Boolean)

/**
 * The car shell's own screen, on the full-size car display under the apps: the sidebar on the
 * driver's side and, when no app is in the app area, the launcher there. The apps themselves
 * run on displays of their own, drawn over the app area.
 */
class CarShellActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The launcher is the car's home: Back never closes it.
        onBackPressedDispatcher.addCallback(this, object : androidx.activity.OnBackPressedCallback(true) {
            override fun handleOnBackPressed() = Unit
        })
        setContent {
            CarDroidTheme(dark = true) {
                val ui by ShellBus.ui.collectAsState()
                // Null while loading: the launcher shows skeletons of its sections meanwhile.
                val loadedApps by produceState<List<CarApp>?>(null) { value = withContext(Dispatchers.IO) { loadApps(this@CarShellActivity) } }
                val loadedSites by produceState<List<CarSite>?>(null) { value = withContext(Dispatchers.IO) { loadSites(this@CarShellActivity) } }
                val apps = loadedApps.orEmpty()
                val sites = loadedSites.orEmpty()
                val loading = loadedApps == null || loadedSites == null
                val icons = remember(apps, sites) {
                    apps.associate { it.pkg to it.icon } + sites.mapNotNull { s -> s.icon?.let { CarShell.sitePkg(s.site.name) to it } }
                }
                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                    if (ui.chooser && !ui.paused) {
                        Chooser(
                            onAndroidAuto = { ShellBus.actions?.androidAuto() },
                            onCarDroid = { ShellBus.actions?.chooseCarDroid() },
                        )
                    } else if (ui.paused) {
                        PausedCard()
                    } else if (ui.railBottomPx > 0) {
                        // Where Android Auto keeps its rail on this screen: at the bottom, as high.
                        Column(Modifier.fillMaxSize()) {
                            Box(Modifier.weight(1f).fillMaxWidth().padding(8.dp)) {
                                if (ui.launcher) {
                                    if (ui.settings) CarSettings(ui.insideAndroidAuto) else Launcher(apps, sites, ui.carScreens, loading, ui.layoutOffer, ui.driverLeft)
                                }
                            }
                            BottomRail(ui, icons, with(LocalDensity.current) { ui.railBottomPx.toDp() })
                        }
                    } else {
                        // The rail on the driver's side in the car's own pixels, where the shell puts
                        // the apps beside it: never mirrored, a right-to-left language included. The
                        // launcher inside reads in the language's direction.
                        val direction = LocalLayoutDirection.current
                        CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
                            Row(Modifier.fillMaxSize()) {
                                if (ui.driverLeft) Sidebar(ui, icons)
                                Box(Modifier.weight(1f).fillMaxHeight().padding(8.dp)) {
                                    CompositionLocalProvider(LocalLayoutDirection provides direction) {
                                        if (ui.launcher) {
                                            if (ui.settings) CarSettings(ui.insideAndroidAuto) else Launcher(apps, sites, ui.carScreens, loading, ui.layoutOffer, ui.driverLeft)
                                        }
                                    }
                                }
                                if (!ui.driverLeft) Sidebar(ui, icons)
                            }
                        }
                    }
                }
            }
        }
    }
}

/**
 * The Car Droid mark behind the launcher, barely there: the icon's canvas, of which the mark is
 * about half the width (so about 490 dp wide), centred and cut by the launcher's edges.
 */
private val MARK_SIZE = 1000.dp

/** How much of its visible length a tap on a rail arrow scrolls. */
private const val RAIL_SCROLL_SHARE = 0.7f
private const val MARK_ALPHA = 0.05f

private fun iconPx(context: Context) = (64 * context.resources.displayMetrics.density).toInt().coerceAtLeast(48)

private fun loadApps(context: Context): List<CarApp> {
    val pm = context.packageManager
    val px = iconPx(context)
    return pm.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)
        .filter { it.activityInfo.packageName != context.packageName }
        .distinctBy { it.activityInfo.packageName }
        .map { CarApp(it.loadLabel(pm).toString(), it.activityInfo.packageName, it.activityInfo.name, it.loadIcon(pm).toBitmap(px, px).asImageBitmap()) }
        .sortedBy { it.label.lowercase() }
}

private fun loadSites(context: Context): List<CarSite> {
    val pm = context.packageManager
    val all = shippedSites()
    val installed = all.flatMap { it.packages }.filter { runCatching { pm.getPackageInfo(it, 0) }.isSuccess }.toSet()
    val country = runCatching { context.getSystemService(TelephonyManager::class.java).simCountryIso }.getOrNull()
        ?.takeIf { it.isNotEmpty() } ?: Locale.getDefault().country
    val px = iconPx(context)
    return rankSites(all, installed, country).map { site ->
        CarSite(site, SiteIcons.load(context, site, px), site.packages.any { it in installed })
    }
}

private fun hasDesktop(context: Context) =
    context.packageManager.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_SECONDARY_HOME), 0).isNotEmpty()

// The sidebar.

@Composable
private fun Sidebar(ui: ShellUi, icons: Map<String, ImageBitmap>) {
    val a = ShellBus.actions
    // Inside Android Auto its bar shows the clock and the phone's status: the rail keeps only its
    // buttons, at their full touch size, and is narrower (the same width as the layout's Geometry).
    val compact = ui.insideAndroidAuto
    Column(
        Modifier.width((if (compact) COMPACT_RAIL_DP else RAIL_DP).dp).fillMaxHeight().background(LocalBrand.current.field)
            // Clear of Android Auto's rounded corners at the top and bottom.
            .padding(vertical = if (compact) 10.dp else 14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (!compact) {
            Clock()
            Spacer(Modifier.height(6.dp))
        }
        RailButton(R.drawable.ic_rail_home, stringResource(R.string.car_rail_home), selected = ui.launcher && !ui.settings) { a?.home() }
        RailButton(R.drawable.ic_rail_back, stringResource(R.string.car_rail_back)) { a?.back() }
        ScrollingRail(
            Modifier.weight(1f).fillMaxWidth(),
            vertical = true,
            start = {
                if (ui.apps.isNotEmpty()) {
                    Box(Modifier.padding(vertical = 4.dp).width(36.dp).height(1.dp).background(LocalBrand.current.onFieldVariant.copy(alpha = 0.3f)))
                    for (app in ui.apps) {
                        val glyph = if (app.pkg == CarShell.DESKTOP) R.drawable.ic_rail_desktop else null
                        RailApp(icons[app.pkg.removePrefix(CarShell.CAR_SCREEN)], glyph, selected = app.visible) { a?.bringBack(app.slot) }
                    }
                }
            },
            end = {
                if (ui.canSplit) RailButton(R.drawable.ic_rail_split, stringResource(R.string.car_rail_split), selected = ui.split) { a?.toggleSplit() }
                if (ui.canFloat) RailButton(R.drawable.ic_rail_float, stringResource(R.string.car_rail_float), selected = ui.floating) { a?.toggleFloat() }
                if (ui.canFullscreen) RailButton(R.drawable.ic_rail_fullscreen, stringResource(R.string.car_rail_fullscreen)) { a?.fullscreenFromSidebar() }
                // Inside Android Auto its own rail is right there: no button back to it.
                if (!ui.insideAndroidAuto) AndroidAutoButton { a?.androidAuto() }
                if (compact) {
                    Spacer(Modifier.height(6.dp))
                    PhoneButtons(stacked = true, settings = ui.settings)
                }
            },
        )
        if (!compact) StatusCluster(rememberPhoneState(), ui.settings)
    }
}

/**
 * The rail's part that scrolls where the car screen is too short (or narrow) for all of it:
 * Android Auto gives Car Droid 400 dp of height, and every app opened adds a button. [start] sits
 * at the start (the top, or the left), [end] at the end, the free space between them. An arrow at
 * either end, there only while there is more that way, scrolls it by a tap. Where the car's
 * touches come whole a drag scrolls it too. Inside Android Auto a drag comes without the place it
 * started from and starts at the last tap: after a tap on an arrow it scrolls this part
 * ([ShellBus.railDrag]), until the next tap anywhere else on it.
 */
@Composable
private fun ScrollingRail(modifier: Modifier, vertical: Boolean, start: @Composable () -> Unit, end: @Composable () -> Unit) {
    val state = rememberScrollState()
    val scope = rememberCoroutineScope()
    // A horizontal rail scrolls toward its start and end: left and right, mirrored right to left.
    val turn = if (LocalLayoutDirection.current == LayoutDirection.Rtl) 90f else -90f
    // In the window's pixels, which are the car screen's: this part, and its two arrows.
    var part by remember { mutableStateOf(Rect.Zero) }
    val back = remember { mutableStateOf(Rect.Zero) }
    val forward = remember { mutableStateOf(Rect.Zero) }
    DisposableEffect(Unit) { onDispose { ShellBus.railDrag = null } }
    fun arm(arrow: Rect) {
        val p = part.center
        ShellBus.railDrag = RailDrag(
            app.cardroid.core.shell.Box(arrow.left.toInt(), arrow.top.toInt(), arrow.right.toInt(), arrow.bottom.toInt()),
            p.x.toInt() to p.y.toInt(),
        )
    }
    BoxWithConstraints(
        modifier
            .onGloballyPositioned { part = it.boundsInWindow() }
            // A tap here that is not on an arrow on show ends the arrow's hold on the drags; a
            // drag (the rail scrolled after an arrow) keeps it.
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                    var moved = false
                    while (true) {
                        val change = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == down.id } ?: break
                        if ((change.position - down.position).getDistance() > viewConfiguration.touchSlop) moved = true
                        if (!change.pressed) break
                    }
                    if (moved || ShellBus.railDrag == null) return@awaitEachGesture
                    val at = part.topLeft + down.position
                    val onArrow = (state.canScrollBackward && back.value.contains(at)) || (state.canScrollForward && forward.value.contains(at))
                    if (!onArrow) ShellBus.railDrag = null
                }
            },
    ) {
        val step = (if (vertical) constraints.maxHeight else constraints.maxWidth) * RAIL_SCROLL_SHARE
        if (vertical) {
            Column(
                Modifier.fillMaxWidth().verticalScroll(state).heightIn(min = maxHeight),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.SpaceBetween,
            ) {
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) { start() }
                Column(Modifier.padding(top = 6.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) { end() }
            }
        } else {
            Row(
                Modifier.fillMaxHeight().horizontalScroll(state).widthIn(min = maxWidth),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) { start() }
                Row(Modifier.padding(start = 6.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) { end() }
            }
        }
        if (state.canScrollBackward) {
            RailArrow(R.drawable.ic_rail_up, if (vertical) 0f else turn, vertical, Modifier.align(if (vertical) Alignment.TopCenter else Alignment.CenterStart).onGloballyPositioned { back.value = it.boundsInWindow() }) {
                arm(back.value)
                scope.launch { state.animateScrollBy(-step) }
            }
        }
        if (state.canScrollForward) {
            RailArrow(R.drawable.ic_rail_down, if (vertical) 0f else turn, vertical, Modifier.align(if (vertical) Alignment.BottomCenter else Alignment.CenterEnd).onGloballyPositioned { forward.value = it.boundsInWindow() }) {
                arm(forward.value)
                scope.launch { state.animateScrollBy(step) }
            }
        }
    }
}

/** An arrow over the end of the rail's scrolling part, on the rail's own colour: more is that way. */
@Composable
private fun RailArrow(icon: Int, rotation: Float, vertical: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val brand = LocalBrand.current
    Box(
        modifier.then(if (vertical) Modifier.fillMaxWidth().height(36.dp) else Modifier.fillMaxHeight().width(36.dp))
            .background(brand.field)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(painterResource(icon), contentDescription = stringResource(R.string.car_rail_more), tint = brand.onField, modifier = Modifier.size(28.dp).rotate(rotation))
    }
}

/**
 * The rail lying at the bottom, where Android Auto keeps its own on screens like 800x480, as high
 * as Android Auto's: the sidebar's buttons in a row, and at the end the phone's calls and
 * settings, then its signal and battery over the clock (where Android Auto has them).
 */
@Composable
private fun BottomRail(ui: ShellUi, icons: Map<String, ImageBitmap>, height: androidx.compose.ui.unit.Dp) {
    val a = ShellBus.actions
    val brand = LocalBrand.current
    Row(
        Modifier.fillMaxWidth().height(height).background(brand.field).padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        RailButton(R.drawable.ic_rail_home, stringResource(R.string.car_rail_home), selected = ui.launcher && !ui.settings) { a?.home() }
        RailButton(R.drawable.ic_rail_back, stringResource(R.string.car_rail_back)) { a?.back() }
        ScrollingRail(
            Modifier.weight(1f).fillMaxHeight(),
            vertical = false,
            start = {
                if (ui.apps.isNotEmpty()) {
                    Box(Modifier.padding(horizontal = 4.dp).width(1.dp).height(36.dp).background(brand.onFieldVariant.copy(alpha = 0.3f)))
                    for (app in ui.apps) {
                        val glyph = if (app.pkg == CarShell.DESKTOP) R.drawable.ic_rail_desktop else null
                        RailApp(icons[app.pkg.removePrefix(CarShell.CAR_SCREEN)], glyph, selected = app.visible) { a?.bringBack(app.slot) }
                    }
                }
            },
            end = {
                if (ui.canSplit) RailButton(R.drawable.ic_rail_split, stringResource(R.string.car_rail_split), selected = ui.split) { a?.toggleSplit() }
                if (ui.canFloat) RailButton(R.drawable.ic_rail_float, stringResource(R.string.car_rail_float), selected = ui.floating) { a?.toggleFloat() }
                if (ui.canFullscreen) RailButton(R.drawable.ic_rail_fullscreen, stringResource(R.string.car_rail_fullscreen)) { a?.fullscreenFromSidebar() }
                if (!ui.insideAndroidAuto) AndroidAutoButton { a?.androidAuto() }
            },
        )
        Spacer(Modifier.width(6.dp))
        PhoneButtons(stacked = false, settings = ui.settings)
        Spacer(Modifier.width(6.dp))
        StatusAndClock(rememberPhoneState())
    }
}

/** The phone's signal and battery in a line, over the clock: the end of the bottom rail. */
@Composable
private fun StatusAndClock(s: PhoneState) {
    val colors = MaterialTheme.colorScheme
    val brand = LocalBrand.current
    Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            if (s.bars != null) {
                if (s.network.isNotEmpty()) {
                    Text(s.network, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold, color = brand.onField)
                }
                SignalBars(s.bars, brand.onField, brand.onFieldVariant.copy(alpha = 0.35f))
            }
            s.batteryPct?.let { pct ->
                BatteryGlyph(pct, s.charging, if (s.charging) brand.shape2 else if (pct <= 15) colors.error else brand.onField, brand.onFieldVariant)
            }
        }
        Clock()
    }
}

@Composable
private fun Clock() {
    val context = LocalContext.current
    var now by remember { mutableStateOf(Date()) }
    LaunchedEffect(Unit) {
        while (true) {
            now = Date()
            delay(5_000)
        }
    }
    Text(
        DateFormat.getTimeFormat(context).format(now),
        style = MaterialTheme.typography.titleLarge,
        color = LocalBrand.current.onField,
    )
}

@Composable
private fun RailButton(icon: Int, label: String, selected: Boolean = false, onClick: () -> Unit) {
    val brand = LocalBrand.current
    Box(
        Modifier.size(56.dp).clip(CircleShape)
            .background(if (selected) brand.shape2 else Color.Transparent)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(painterResource(icon), contentDescription = label, tint = if (selected) brand.ink else brand.onFieldVariant, modifier = Modifier.size(28.dp))
    }
}

@Composable
private fun RailApp(icon: ImageBitmap?, glyph: Int?, selected: Boolean, onClick: () -> Unit) {
    val brand = LocalBrand.current
    Box(
        Modifier.size(56.dp).clip(CircleShape)
            .background(if (selected) brand.shape2 else Color.Transparent)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        when {
            glyph != null -> Icon(painterResource(glyph), contentDescription = null, tint = if (selected) brand.ink else brand.onFieldVariant, modifier = Modifier.size(28.dp))
            icon != null -> Image(icon, contentDescription = null, modifier = Modifier.size(36.dp))
        }
    }
}

/**
 * Over the whole car shell while the car moves and the user has not accepted passenger use (Car
 * Droid inside Android Auto; on a key the key shows its own paused screen): the apps keep running
 * and their sound plays.
 */
/**
 * The choice when the key welcomed the app, as the key's own home screen drew it
 * (crates/cardroid-screens, home_image): the brand's field with its corner shapes, the mark and
 * name, "Choose what the car shows", Android Auto on an ink panel with a navigation arrow, Car
 * Droid on a paper panel with the brand's shapes, at the key's tile places
 * (crates/cardroid-keyagent/src/home.rs); Android Auto by itself when the time runs out (the
 * shell's timer, counted down here).
 */
@Composable
private fun Chooser(onAndroidAuto: () -> Unit, onCarDroid: () -> Unit) {
    val brand = LocalBrand.current
    val density = androidx.compose.ui.platform.LocalDensity.current
    var left by remember { mutableStateOf((app.cardroid.core.stream.CHOOSER_TIMEOUT_MS / 1000).toInt()) }
    LaunchedEffect(Unit) {
        while (left > 0) {
            kotlinx.coroutines.delay(1000)
            left--
        }
    }
    androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxSize().background(brand.field)) {
        val w = maxWidth
        val h = maxHeight
        fun sp(fraction: Float) = with(density) { (h * fraction).toSp() }
        // The corner shapes, as on the key's screens.
        androidx.compose.foundation.Canvas(Modifier.fillMaxSize()) {
            val wp = size.width
            drawCircle(brand.shape2, radius = wp * 0.15f, center = androidx.compose.ui.geometry.Offset(wp * 0.92f, wp * 0.08f))
            drawCircle(brand.shape1, radius = wp * 0.13f, center = androidx.compose.ui.geometry.Offset(wp * 0.72f, -wp * 0.04f))
        }
        val margin = w * 0.08f
        Row(Modifier.padding(start = margin, top = h * 0.11f - h * 0.0425f), verticalAlignment = Alignment.CenterVertically) {
            Image(painterResource(R.drawable.ic_launcher_foreground), contentDescription = null, modifier = Modifier.size(h * 0.085f * 1.5f))
            Text("Car Droid", fontSize = sp(0.034f), fontWeight = FontWeight.ExtraBold, color = brand.onField)
        }
        Text(
            stringResource(R.string.car_chooser_title),
            modifier = Modifier.padding(start = margin, top = h * 0.29f - h * 0.062f),
            style = MaterialTheme.typography.headlineMedium,
            fontSize = sp(0.062f),
            fontWeight = FontWeight.ExtraBold,
            color = brand.onField,
        )
        HomeTile(
            name = "Android Auto",
            line = stringResource(R.string.car_chooser_android_auto_line),
            panel = brand.ink,
            ink = brand.paper,
            quiet = androidx.compose.ui.graphics.lerp(brand.paper, brand.ink, 0.7f),
            left = 0.08f, top = 0.36f, right = 0.48f, bottom = 0.84f,
            onClick = onAndroidAuto,
        ) { th, pad ->
            // A navigation arrow and a quiet ring, as the key drew them.
            val r = th * 0.1f
            drawCircle(brand.onFieldVariant.copy(alpha = 0.45f), radius = r, center = androidx.compose.ui.geometry.Offset(size.width - pad - r, pad + r), style = androidx.compose.ui.graphics.drawscope.Stroke(width = r * 0.32f))
            val s = th * 0.2f
            val cx = pad + th * 0.09f
            val cy = pad + th * 0.1f
            val arrow = androidx.compose.ui.graphics.Path().apply {
                moveTo(cx, cy - s * 0.5f)
                lineTo(cx + s * 0.38f, cy + s * 0.45f)
                lineTo(cx, cy + s * 0.25f)
                lineTo(cx - s * 0.38f, cy + s * 0.45f)
                close()
            }
            drawPath(arrow, brand.paper)
        }
        HomeTile(
            name = "Car Droid",
            line = stringResource(R.string.car_chooser_car_droid_line),
            panel = brand.paper,
            ink = brand.ink,
            quiet = androidx.compose.ui.graphics.lerp(brand.ink, brand.paper, 0.7f),
            left = 0.52f, top = 0.36f, right = 0.92f, bottom = 0.84f,
            onClick = onCarDroid,
        ) { th, _ ->
            // The brand's shapes in the panel's top right corner.
            val r = th * 0.3f
            drawCircle(brand.shape1, radius = r, center = androidx.compose.ui.geometry.Offset(size.width, 0f))
            val q = th * 0.13f
            drawArc(brand.shape2, startAngle = 90f, sweepAngle = 90f, useCenter = true,
                topLeft = androidx.compose.ui.geometry.Offset(size.width - r - q * 0.4f - q, q * 1.6f - q),
                size = androidx.compose.ui.geometry.Size(q * 2f, q * 2f))
        }
        Text(
            pluralStringResource(R.plurals.car_chooser_countdown, left, left),
            modifier = Modifier.padding(start = margin, top = h * 0.93f - h * 0.026f),
            fontSize = sp(0.026f),
            color = brand.onFieldVariant,
        )
    }
}

/**
 * One of the choice's tiles at the key's place for it (fractions of the screen), its [name] and
 * [line] at the bottom left, [art] drawn in its corner (the tile's height and padding given).
 */
@Composable
private fun androidx.compose.foundation.layout.BoxWithConstraintsScope.HomeTile(
    name: String,
    line: String,
    panel: androidx.compose.ui.graphics.Color,
    ink: androidx.compose.ui.graphics.Color,
    quiet: androidx.compose.ui.graphics.Color,
    left: Float,
    top: Float,
    right: Float,
    bottom: Float,
    onClick: () -> Unit,
    art: androidx.compose.ui.graphics.drawscope.DrawScope.(th: Float, pad: Float) -> Unit,
) {
    val density = androidx.compose.ui.platform.LocalDensity.current
    val (w, h) = maxWidth to maxHeight
    val shape = androidx.compose.foundation.shape.RoundedCornerShape(h * 0.021f)
    Box(
        Modifier
            .padding(start = w * left, top = h * top)
            .size(w * (right - left), h * (bottom - top))
            .clip(shape)
            .background(panel)
            .clickable(onClick = onClick),
    ) {
        val pad = h * 0.042f
        androidx.compose.foundation.Canvas(Modifier.fillMaxSize()) {
            art(size.height, with(density) { pad.toPx() })
        }
        Column(Modifier.align(Alignment.BottomStart).padding(pad)) {
            Text(name, fontSize = with(density) { (h * 0.058f).toSp() }, fontWeight = FontWeight.ExtraBold, color = ink)
            Text(line, fontSize = with(density) { (h * 0.028f).toSp() }, color = quiet)
        }
    }
}

@Composable
private fun PausedCard() {
    val brand = LocalBrand.current
    Column(
        Modifier.fillMaxSize().background(brand.field).padding(32.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Image(painterResource(R.drawable.ic_launcher_foreground), contentDescription = null, modifier = Modifier.size(120.dp))
        Text(
            stringResource(R.string.car_paused_title),
            style = MaterialTheme.typography.headlineMedium,
            fontWeight = FontWeight.ExtraBold,
            color = brand.onField,
        )
        Spacer(Modifier.height(8.dp))
        Text(
            stringResource(R.string.car_paused_text),
            style = MaterialTheme.typography.bodyLarge,
            color = brand.onFieldVariant,
        )
    }
}

@Composable
private fun AndroidAutoButton(onClick: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Box(
        Modifier.size(56.dp).clip(CircleShape).background(colors.primaryContainer).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(painterResource(R.drawable.ic_rail_android_auto), contentDescription = "Android Auto", tint = colors.onPrimaryContainer, modifier = Modifier.size(28.dp))
    }
}

/** The phone's network and battery, as a phone's status bar shows them. */
@Composable
private fun StatusCluster(s: PhoneState, settings: Boolean) {
    val colors = MaterialTheme.colorScheme
    val brand = LocalBrand.current
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        PhoneButtons(stacked = false, settings = settings)
        if (s.bars != null) {
            Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                if (s.network.isNotEmpty()) {
                    Text(s.network, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold, color = brand.onField)
                }
                SignalBars(s.bars, brand.onField, brand.onFieldVariant.copy(alpha = 0.35f))
            }
        }
        s.batteryPct?.let { pct ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                BatteryGlyph(pct, s.charging, if (s.charging) brand.shape2 else if (pct <= 15) colors.error else brand.onField, brand.onFieldVariant)
                Text(stringResource(R.string.car_battery_percent, pct), style = MaterialTheme.typography.labelMedium, color = brand.onFieldVariant)
            }
        }
    }
}

/**
 * The phone's recent calls and Car Droid's settings ([settings]: on show); [stacked] in the narrow
 * rail inside Android Auto. The phone's own settings open from Car Droid's.
 */
@Composable
private fun PhoneButtons(stacked: Boolean, settings: Boolean) {
    val brand = LocalBrand.current
    val context = LocalContext.current
    val hasCalls = remember { callsTargetOf(context) != null }
    val buttons: @Composable () -> Unit = {
        // The phone's recent calls, a size smaller than the gear (a phone without a dialer has none).
        if (hasCalls) {
            Box(
                Modifier.size(if (stacked) 44.dp else 34.dp).clip(CircleShape).clickable { openRecentCalls(context) },
                contentAlignment = Alignment.Center,
            ) {
                Icon(painterResource(R.drawable.ic_rail_call), contentDescription = stringResource(R.string.car_rail_recent_calls), tint = brand.onField, modifier = Modifier.size(18.dp))
            }
        }
        // Car Droid's settings, in the launcher's place.
        Box(
            Modifier.size(if (stacked) 44.dp else 40.dp).clip(CircleShape)
                .background(if (settings) brand.shape2 else Color.Transparent)
                .clickable { ShellBus.actions?.settings() },
            contentAlignment = Alignment.Center,
        ) {
            Icon(painterResource(R.drawable.ic_rail_settings), contentDescription = stringResource(R.string.car_settings_title), tint = if (settings) brand.ink else brand.onField, modifier = Modifier.size(22.dp))
        }
    }
    if (stacked) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(2.dp)) { buttons() }
    } else {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp)) { buttons() }
    }
}

@Composable
private fun SignalBars(level: Int, on: Color, off: Color) {
    Canvas(Modifier.size(width = 20.dp, height = 14.dp)) {
        val bar = size.width / 4
        for (i in 0 until 4) {
            val h = size.height * (i + 1) / 4
            drawRoundRect(
                if (i < level) on else off,
                topLeft = Offset(i * bar + bar * 0.12f, size.height - h),
                size = Size(bar * 0.76f, h),
                cornerRadius = CornerRadius(1.5f, 1.5f),
            )
        }
    }
}

@Composable
private fun BatteryGlyph(pct: Int, charging: Boolean, fill: Color, outline: Color) {
    Canvas(Modifier.size(width = 22.dp, height = 12.dp)) {
        val tip = size.width * 0.09f
        val body = Size(size.width - tip, size.height)
        drawRoundRect(outline, size = body, cornerRadius = CornerRadius(3f, 3f), style = Stroke(width = 1.5f))
        drawRoundRect(outline, topLeft = Offset(body.width, size.height * 0.32f), size = Size(tip, size.height * 0.36f), cornerRadius = CornerRadius(1f, 1f))
        val inset = 2.5f
        drawRoundRect(
            fill,
            topLeft = Offset(inset, inset),
            size = Size((body.width - 2 * inset) * pct / 100f, body.height - 2 * inset),
            cornerRadius = CornerRadius(1.5f, 1.5f),
        )
        if (charging) {
            // A small bolt over the fill.
            val p = androidx.compose.ui.graphics.Path().apply {
                moveTo(body.width * 0.55f, size.height * 0.1f)
                lineTo(body.width * 0.35f, size.height * 0.55f)
                lineTo(body.width * 0.5f, size.height * 0.55f)
                lineTo(body.width * 0.42f, size.height * 0.92f)
                lineTo(body.width * 0.66f, size.height * 0.42f)
                lineTo(body.width * 0.5f, size.height * 0.42f)
                close()
            }
            drawPath(p, Color(app.cardroid.core.brand.BrandTokens.Palette.ink))
        }
    }
}

// The launcher: Car Droid's own home on the car, direction "Pop Geometry": a header on the
// brand's field with its corner shapes, the greeting and search; Continue as paper cards and
// Android Auto's map as a cobalt one; the services in the Watch panel; the apps as tiles under a
// title of their own.

@Composable
private fun Launcher(
    apps: List<CarApp>,
    sites: List<CarSite>,
    carScreens: List<String>,
    loading: Boolean,
    layoutOffer: SavedLayout?,
    driverLeft: Boolean,
) {
    val context = LocalContext.current
    // The real sections fade in over their skeletons' places once the apps are read.
    val appear by animateFloatAsState(if (loading) 0f else 1f, tween(durationMillis = 320), label = "appear")
    val a = ShellBus.actions
    var query by remember { mutableStateOf("") }
    // Recent apps and services alike, as label, icon and what opens them.
    // Read again after an X or Close all.
    var recentVersion by remember { mutableStateOf(0) }
    val recent = remember(apps, sites, recentVersion) {
        Recent.get(context).mapNotNull { pkg ->
            apps.firstOrNull { it.pkg == pkg }?.let { app -> RecentItem(pkg, app.label, app.icon) { a?.open(app.pkg, app.activity) } }
                ?: sites.firstOrNull { CarShell.sitePkg(it.site.name) == pkg }?.let { s -> RecentItem(pkg, s.site.name, s.icon, R.string.car_continue_card_website) { a?.openSite(s.site) } }
        }.take(8)
    }
    val desktop = remember { hasDesktop(context) }
    val q = query.trim().lowercase()
    val shownSites = if (q.isEmpty()) sites else sites.filter { q in it.site.name.lowercase() }
    val shownApps = if (q.isEmpty()) apps else apps.filter { q in it.label.lowercase() }
    // Navigation as Android Auto draws it for the car, in a window of the shell.
    val navs = carScreens.mapNotNull { pkg -> apps.firstOrNull { it.pkg == pkg } }
    // The Watch panel: the user's order of services and apps, arranged by dragging.
    val store = remember { WatchStore(context) }
    var saved by remember { mutableStateOf(store.load()) }
    val watchKeys = remember(saved, sites, apps) {
        app.cardroid.core.shell.watchOrder(saved, sites.map { "site:${it.site.name}" }, apps.map { it.pkg }.toSet())
    }
    val entries = remember(watchKeys, sites, apps) {
        watchKeys.mapNotNull { key -> watchEntry(key, sites, apps, a) }
    }
    val shownEntries = if (q.isEmpty()) entries else entries.filter { q in it.label.lowercase() }
    val drag = remember { DragState() }
    var root by remember { mutableStateOf<LayoutCoordinates?>(null) }
    var panel by remember { mutableStateOf<Rect?>(null) }
    // Side by side, the half with Continue and Watch, in the window (the left one, or the right
    // one in a right-to-left language); null in one column.
    var watchHalf by remember { mutableStateOf<Rect?>(null) }
    // The whole panel is on screen (not cut by the launcher's top or bottom).
    var panelWhole by remember { mutableStateOf(true) }
    var removeZone by remember { mutableStateOf<Rect?>(null) }
    val cards = remember { mutableStateMapOf<String, Rect>() }
    val grid = androidx.compose.foundation.lazy.grid.rememberLazyGridState()
    val row = rememberScrollState()
    fun keep(next: app.cardroid.core.shell.WatchSaved) {
        saved = next
        store.save(next)
    }
    // Dropped on the panel: it lands between the cards where it was let go. Dropped on the
    // remove zone (shown while a Watch card is dragged): it leaves the panel. Anywhere else:
    // nothing changes.
    // Over the panel: anywhere across its height, past its sides too, so a finger held at the
    // screen's edge to scroll the row is still over it (and a drop there lands at that end).
    // Side by side, only over the panel's own half: the apps' half beside it is not the panel.
    fun overPanel(p: Offset): Boolean = panel?.let { p.y >= it.top && p.y <= it.bottom } == true &&
        watchHalf?.let { p.x >= it.left && p.x <= it.right } != false
    fun landing(key: String, at: Offset): Int =
        watchKeys.filter { it != key }.count { other -> (cards[other]?.center?.x ?: Float.MAX_VALUE) < at.x }
    fun drop(at: Offset) {
        val key = drag.key ?: return
        when {
            drag.fromWatch && removeZone?.contains(at) == true -> keep(app.cardroid.core.shell.takeOut(saved, watchKeys, key))
            overPanel(at) -> {
                val index = landing(key, at)
                AppLog.i("cardroid-car-shell") { "watch: $key dropped at x=${at.x.toInt()}, position $index of ${watchKeys.size}" }
                keep(app.cardroid.core.shell.dropInto(saved, watchKeys, key, index))
            }
        }
    }
    // How the sections lie: side by side where the launcher is wide enough, or as chosen.
    val layout by remember { LauncherLayoutSetting.state(context) }.collectAsState()
    // The saved split screens, and the one on show before Home while it is not among them.
    val layouts by remember { LayoutsSetting.layouts(context) }.collectAsState()
    val offer = layoutOffer?.takeIf { !isSaved(layouts, it) }
    val layoutIcon: (String) -> ImageBitmap? = { name ->
        val key = name.removePrefix(CarShell.CAR_SCREEN)
        apps.firstOrNull { it.pkg == key }?.icon ?: sites.firstOrNull { CarShell.sitePkg(it.site.name) == key }?.icon
    }
    val showLayouts = !loading && q.isEmpty() && (offer != null || layouts.isNotEmpty())
    // Each layout as a row: the offer first (with Save), then the saved ones (with their X).
    @Composable
    fun layoutRows(modifier: Modifier) {
        if (offer != null) {
            LayoutRow(offer, saved = false, driverLeft, layoutIcon, modifier, onOpen = { a?.openLayout(offer) }) {
                LayoutsSetting.save(context, offer)
            }
        }
        for (l in layouts) {
            LayoutRow(l, saved = true, driverLeft, layoutIcon, modifier, onOpen = { a?.openLayout(l) }) {
                LayoutsSetting.remove(context, l.id)
            }
        }
    }
    val left = rememberScrollState()
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val wide = app.cardroid.core.shell.sideBySide(layout, maxWidth.value.toInt())
        val wideNow by androidx.compose.runtime.rememberUpdatedState(wide)
        androidx.compose.runtime.SideEffect { if (!wide) watchHalf = null }
        // Held near an edge, the drag scrolls: the launcher up or down, the Watch row sideways, faster
        // the deeper the finger is in the edge. Over the panel the launcher scrolls only to bring the
        // panel whole into view: scrolling it further would carry the panel away from the finger.
        val density = androidx.compose.ui.platform.LocalDensity.current
        LaunchedEffect(drag.key) {
            if (drag.key == null) return@LaunchedEffect
            val edge = with(density) { 100.dp.toPx() }
            val fastest = with(density) { 22.dp.toPx() }
            fun speed(depth: Float) = fastest * (0.3f + 0.7f * depth.coerceIn(0f, 1f))
            // A scroll refused because another one holds the list (a fling, the user's own scroll)
            // skips this frame; it must not end the loop for the rest of the drag.
            suspend fun nudge(scroll: suspend () -> Unit) {
                try {
                    scroll()
                } catch (e: kotlinx.coroutines.CancellationException) {
                    currentCoroutineContext().ensureActive()
                }
            }
            while (drag.key != null) {
                val p = drag.pos
                val area = root?.boundsInWindow()
                val pb = panel
                val over = overPanel(p)
                if (area != null && removeZone?.contains(p) != true && !(over && panelWhole)) {
                    val dy = when {
                        p.y < area.top + edge -> -speed((area.top + edge - p.y) / edge)
                        p.y > area.bottom - edge -> speed((p.y - area.bottom + edge) / edge)
                        else -> 0f
                    }
                    if (dy != 0f) nudge {
                        // Side by side, the half under the finger scrolls.
                        if (wideNow && watchHalf?.let { p.x >= it.left && p.x < it.right } == true) left.scrollBy(dy) else grid.scrollBy(dy)
                    }
                }
                if (pb != null && over) {
                    val dx = when {
                        p.x < pb.left + edge -> -speed((pb.left + edge - p.x) / edge)
                        p.x > pb.right - edge -> speed((p.x - pb.right + edge) / edge)
                        else -> 0f
                    }
                    if (dx != 0f) nudge { row.scrollBy(dx) }
                }
                delay(16)
            }
        }
        // Arranging works on the whole panel: not while a search narrows it.
        val arrange = if (q.isEmpty()) drag else null
        val continueTitle: @Composable () -> Unit = {
            SectionTitle(
                stringResource(R.string.car_section_continue),
                action = (stringResource(R.string.car_close_all) to {
                    a?.closeAll()
                    recentVersion += 1
                }).takeIf { recent.isNotEmpty() },
            )
        }
        val watch: @Composable () -> Unit = {
            WatchPanel(
                shownEntries,
                arrange,
                loading = loading,
                appear = appear,
                row = row,
                hidden = if (q.isEmpty()) saved.hidden.size else 0,
                onShowHidden = { keep(saved.copy(hidden = emptySet())) },
                target = drag.key != null && overPanel(drag.pos),
                insertAt = drag.key?.takeIf { overPanel(drag.pos) }?.let { landing(it, drag.pos) },
                onPanel = { visible, whole ->
                    panel = visible
                    panelWhole = whole
                },
                onCard = { key, r -> cards[key] = r },
                onDrop = ::drop,
            )
        }

        // The apps' section, the whole launcher's end or the right half; [compact] tiles there.
        fun androidx.compose.foundation.lazy.grid.LazyGridScope.appsSection(compact: Boolean) {
            if (loading && q.isEmpty()) {
                item(span = { GridItemSpan(maxLineSpan) }) { SectionTitle(stringResource(R.string.car_section_your_apps)) }
                items(SKELETON_TILES) { Skeleton(Modifier.fillMaxWidth().height(if (compact) 112.dp else 134.dp), RoundedCornerShape(24.dp)) }
            }
            if (!loading && shownApps.isNotEmpty()) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    SectionTitle(if (q.isEmpty()) stringResource(R.string.car_section_your_apps) else stringResource(R.string.car_apps_matching, query.trim()), shownApps.size)
                }
                items(shownApps, key = { it.pkg }) { app ->
                    AppTile(app, Modifier.graphicsLayer { alpha = appear }.dragToArrange(arrange, "app:${app.pkg}", app.label, app.icon, fromWatch = false, onDrop = ::drop), compact) {
                        a?.open(app.pkg, app.activity)
                    }
                }
            }
            if (q.isNotEmpty() && shownApps.isEmpty() && shownEntries.isEmpty()) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Text(
                        stringResource(R.string.car_nothing_called, query.trim()),
                        style = MaterialTheme.typography.titleMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 24.dp, start = 8.dp),
                    )
                }
            }
        }

        Box(Modifier.fillMaxSize().clip(RoundedCornerShape(28.dp)).background(MaterialTheme.colorScheme.background).onGloballyPositioned { root = it }) {
            // The mark the car showed while Car Droid started, now the launcher's background: it shows
            // between the sections and the apps.
            Image(
                painterResource(R.drawable.ic_launcher_foreground),
                contentDescription = null,
                alpha = MARK_ALPHA,
                modifier = Modifier.align(Alignment.Center).requiredSize(MARK_SIZE),
            )
            if (!wide) {
                LazyVerticalGrid(
                    columns = GridCells.Adaptive(168.dp),
                    state = grid,
                    modifier = Modifier.fillMaxSize().reportDragSpot(),
                    contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 20.dp, bottom = 28.dp),
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                    verticalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    item(span = { GridItemSpan(maxLineSpan) }) { Header(query, { query = it }, desktop, compact = false) { a?.desktop() } }
                    if (loading && q.isEmpty()) {
                        item(span = { GridItemSpan(maxLineSpan) }) { SectionTitle(stringResource(R.string.car_section_continue)) }
                        item(span = { GridItemSpan(maxLineSpan) }) {
                            Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                                repeat(3) { Skeleton(Modifier.size(width = 300.dp, height = 124.dp), RoundedCornerShape(24.dp)) }
                            }
                        }
                    }
                    if (showLayouts) {
                        item(span = { GridItemSpan(maxLineSpan) }) { SectionTitle(stringResource(R.string.car_section_layouts)) }
                        item(span = { GridItemSpan(maxLineSpan) }) {
                            Row(Modifier.graphicsLayer { alpha = appear }.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                                layoutRows(Modifier.width(LAYOUT_CARD_WIDTH))
                            }
                        }
                    }
                    // Real sections only once everything is read: one list arriving before the other showed
                    // a section twice (its skeleton and itself).
                    if (!loading && q.isEmpty() && (recent.isNotEmpty() || navs.isNotEmpty())) {
                        item(span = { GridItemSpan(maxLineSpan) }) { continueTitle() }
                        item(span = { GridItemSpan(maxLineSpan) }) {
                            // Plain scrolling rows: lazy rows inside the lazy grid lost their taps on the car.
                            Row(Modifier.graphicsLayer { alpha = appear }.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                                for (app in navs) NavigationCard(app) { a?.openCarScreen(app.pkg) }
                                for (r in recent) {
                                    ContinueCard(r.label, r.note, r.icon, r.open) {
                                        a?.close(r.key)
                                        recentVersion++
                                    }
                                }
                            }
                        }
                    }
                    if (shownEntries.isNotEmpty() || q.isEmpty()) {
                        item(span = { GridItemSpan(maxLineSpan) }) { watch() }
                    }
                    appsSection(compact = false)
                }
            } else {
                // Side by side: the header, Continue as rows and Watch on the left, the apps on the
                // right, each half scrolling on its own.
                Row(Modifier.fillMaxSize()) {
                    Column(
                        Modifier.weight(1f).fillMaxHeight().onGloballyPositioned { watchHalf = it.boundsInWindow() }
                            .verticalScroll(left).padding(start = 20.dp, end = 7.dp, top = 20.dp, bottom = 28.dp),
                        verticalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        Header(query, { query = it }, desktop, compact = true) { a?.desktop() }
                        if (loading && q.isEmpty()) {
                            SectionTitle(stringResource(R.string.car_section_continue))
                            repeat(3) { Skeleton(Modifier.fillMaxWidth().height(CONTINUE_ROW_HEIGHT), RoundedCornerShape(20.dp)) }
                        }
                        if (showLayouts) {
                            SectionTitle(stringResource(R.string.car_section_layouts))
                            Column(Modifier.graphicsLayer { alpha = appear }, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                layoutRows(Modifier.fillMaxWidth())
                            }
                        }
                        if (!loading && q.isEmpty() && (recent.isNotEmpty() || navs.isNotEmpty())) {
                            continueTitle()
                            Column(Modifier.graphicsLayer { alpha = appear }, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                for (app in navs) NavigationRow(app) { a?.openCarScreen(app.pkg) }
                                for (r in recent) {
                                    ContinueRow(r.label, r.note, r.icon, r.open) {
                                        a?.close(r.key)
                                        recentVersion++
                                    }
                                }
                            }
                        }
                        if (shownEntries.isNotEmpty() || q.isEmpty()) watch()
                    }
                    LazyVerticalGrid(
                        columns = GridCells.Adaptive(128.dp),
                        state = grid,
                        modifier = Modifier.weight(1f).fillMaxHeight().reportDragSpot(),
                        contentPadding = PaddingValues(start = 7.dp, end = 20.dp, top = 20.dp, bottom = 28.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        appsSection(compact = true)
                    }
                }
            }
            val key = drag.key
            if (key != null && drag.fromWatch) {
                // Taking a card out of Watch is a place of its own, never a drop that missed.
                val over = removeZone?.contains(drag.pos) == true
                val colors = MaterialTheme.colorScheme
                Box(
                    Modifier.align(Alignment.BottomCenter).padding(bottom = 28.dp).fillMaxWidth(0.5f).height(88.dp)
                        .clip(RoundedCornerShape(44.dp))
                        .background(if (over) colors.errorContainer else colors.surfaceContainerHighest)
                        .onGloballyPositioned { removeZone = it.boundsInWindow() },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        stringResource(R.string.car_watch_remove_zone),
                        style = MaterialTheme.typography.titleMedium,
                        color = if (over) colors.onErrorContainer else colors.onSurface,
                    )
                }
            }
            val at = root?.let { r -> drag.pos - r.positionInWindow() }
            if (key != null && at != null) DragGhost(drag, at)
        }
    }
}

/**
 * The middle of the launcher's apps, for a drag inside Android Auto with no place of its own
 * ([ShellBus.launcherDragSpot]): the shell's window is the car screen, pixel for pixel.
 */
private fun Modifier.reportDragSpot(): Modifier = onGloballyPositioned {
    val b = it.boundsInWindow()
    if (!b.isEmpty) ShellBus.launcherDragSpot = b.center.x.toInt() to b.center.y.toInt()
}

/** The Watch panel's entries: a service, or an app the user dropped in. */
private class WatchEntry(val key: String, val label: String, val icon: ImageBitmap?, @StringRes val note: Int, val open: () -> Unit)

private fun watchEntry(key: String, sites: List<CarSite>, apps: List<CarApp>, a: ShellActions?): WatchEntry? = when {
    key.startsWith("site:") -> sites.firstOrNull { "site:${it.site.name}" == key }?.let { s ->
        val note = when {
            s.site.seen == Seen.APP_ONLY -> R.string.car_watch_note_app_only
            s.installed -> R.string.car_watch_note_account
            else -> R.string.car_watch_note_website
        }
        WatchEntry(key, s.site.name, s.icon, note) { a?.openSite(s.site) }
    }
    else -> apps.firstOrNull { "app:${it.pkg}" == key }?.let { app ->
        WatchEntry(key, app.label, app.icon, R.string.car_watch_note_app) { a?.open(app.pkg, app.activity) }
    }
}

/** What is being dragged, and where the finger is (in window coordinates). */
private class DragState {
    var key by mutableStateOf<String?>(null)
    var label by mutableStateOf("")
    var icon by mutableStateOf<ImageBitmap?>(null)
    var fromWatch by mutableStateOf(false)
    var pos by mutableStateOf(Offset.Zero)
}

/**
 * Hold, then drag: the entry lifts into a floating copy that follows the finger and lands where
 * it is let go ([onDrop], in window coordinates). Taps and scrolling stay as they were; with no
 * [drag] state (a search narrows the launcher) nothing lifts.
 */
private fun Modifier.dragToArrange(
    drag: DragState?,
    key: String,
    label: String,
    icon: ImageBitmap?,
    fromWatch: Boolean,
    onDrop: (Offset) -> Unit,
): Modifier = if (drag == null) this else composed {
    var coords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    // The gesture outlives compositions (it restarts only with the key): it must call the latest
    // drop, which knows the panel's order as it is now, not as it was when the gesture began.
    val latestDrop by androidx.compose.runtime.rememberUpdatedState(onDrop)
    val latestLabel by androidx.compose.runtime.rememberUpdatedState(label)
    val latestIcon by androidx.compose.runtime.rememberUpdatedState(icon)
    // Pinned while dragged: a tile scrolled out of view stays alive and the drag goes on.
    val pinnable = androidx.compose.ui.layout.LocalPinnableContainer.current
    var pin by remember { mutableStateOf<androidx.compose.ui.layout.PinnableContainer.PinnedHandle?>(null) }
    onGloballyPositioned { coords = it }.pointerInput(key) {
        detectDragGesturesAfterLongPress(
            onDragStart = { p ->
                pin = pinnable?.pin()
                coords?.let { c ->
                    drag.key = key
                    drag.label = latestLabel
                    drag.icon = latestIcon
                    drag.fromWatch = fromWatch
                    drag.pos = c.localToWindow(p)
                }
            },
            onDrag = { change, amount ->
                change.consume()
                drag.pos += amount
            },
            onDragEnd = {
                latestDrop(drag.pos)
                drag.key = null
                pin?.release()
                pin = null
            },
            onDragCancel = {
                drag.key = null
                pin?.release()
                pin = null
            },
        )
    }
}

/** The floating copy of what is dragged, centred under the finger. */
@Composable
private fun DragGhost(drag: DragState, at: Offset) {
    val brand = LocalBrand.current
    val density = androidx.compose.ui.platform.LocalDensity.current
    val half = with(density) { 74.dp.toPx() }
    Column(
        Modifier.offset { androidx.compose.ui.unit.IntOffset((at.x - half).toInt(), (at.y - half).toInt()) }
            .size(148.dp).graphicsLayer { scaleX = 1.08f; scaleY = 1.08f; alpha = 0.95f }
            .shadow(16.dp, RoundedCornerShape(24.dp)).clip(RoundedCornerShape(24.dp)).background(brand.paper)
            .padding(12.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterVertically),
    ) {
        drag.icon?.let { Image(it, contentDescription = null, modifier = Modifier.size(64.dp).clip(RoundedCornerShape(16.dp))) }
        Text(drag.label, style = MaterialTheme.typography.titleSmall, color = brand.ink, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
    }
}

/** The time of day, for the header's greeting. */
@StringRes
private fun greeting(): Int = when (java.util.Calendar.getInstance().get(java.util.Calendar.HOUR_OF_DAY)) {
    in 5..11 -> R.string.car_greeting_morning
    in 12..17 -> R.string.car_greeting_afternoon
    else -> R.string.car_greeting_evening
}

/**
 * The launcher's header on the brand's field: the mark, the greeting in Unbounded and the date,
 * the corner shapes behind, then search as an ink pill and the phone's desktop as an ice one.
 */
/** The greeting, the search and Desktop; [compact] in the left half of a side-by-side launcher. */
@Composable
private fun Header(query: String, onQuery: (String) -> Unit, desktop: Boolean, compact: Boolean, onDesktop: () -> Unit) {
    val brand = LocalBrand.current
    val locale = androidx.compose.ui.platform.LocalConfiguration.current.locales[0]
    // English as it always read ("Thursday 4 December"); other languages in their own order.
    val today = remember(locale) {
        val pattern = if (locale.language == "en") "EEEE d MMMM" else android.text.format.DateFormat.getBestDateTimePattern(locale, "EEEEdMMMM")
        java.text.SimpleDateFormat(pattern, locale).format(Date())
    }
    Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(brand.field)) {
        CornerShapes(scale = 0.55f)
        val pad = if (compact) 18.dp else 28.dp
        val field = if (compact) 48.dp else 58.dp
        Column(Modifier.padding(start = pad, end = pad, top = if (compact) 14.dp else 26.dp, bottom = if (compact) 14.dp else 26.dp), verticalArrangement = Arrangement.spacedBy(if (compact) 12.dp else 22.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(if (compact) 10.dp else 16.dp)) {
                app.cardroid.ui.Monogram(if (compact) 32.dp else 48.dp)
                Column {
                    Text(
                        stringResource(greeting()),
                        style = if (compact) MaterialTheme.typography.titleLarge else MaterialTheme.typography.headlineLarge,
                        color = brand.onField,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        today.replaceFirstChar { it.titlecase(locale) },
                        style = if (compact) MaterialTheme.typography.bodyMedium else MaterialTheme.typography.bodyLarge,
                        color = brand.onFieldVariant,
                        maxLines = 1,
                    )
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(
                    Modifier.widthIn(max = 760.dp).weight(1f, fill = false).fillMaxWidth().height(field)
                        .clip(RoundedCornerShape(field / 2)).background(brand.ink).padding(horizontal = if (compact) 18.dp else 22.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Icon(painterResource(R.drawable.ic_search), contentDescription = null, tint = brand.onFieldVariant, modifier = Modifier.size(24.dp))
                    Box(Modifier.weight(1f)) {
                        if (query.isEmpty()) Text(stringResource(R.string.car_search_hint), style = MaterialTheme.typography.bodyLarge, color = brand.onFieldVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        BasicTextField(
                            query,
                            onQuery,
                            singleLine = true,
                            textStyle = MaterialTheme.typography.bodyLarge.copy(color = brand.paper),
                            cursorBrush = SolidColor(brand.shape2),
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                    if (query.isNotEmpty()) {
                        Text(stringResource(R.string.car_search_clear), style = MaterialTheme.typography.labelLarge, color = brand.shape2, modifier = Modifier.clip(RoundedCornerShape(12.dp)).clickable { onQuery("") }.padding(8.dp))
                    }
                }
                if (desktop && compact) {
                    // Its icon alone: the half has no room for the word.
                    Box(
                        Modifier.size(field).clip(CircleShape).background(brand.shape2).clickable(onClick = onDesktop),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(painterResource(R.drawable.ic_rail_desktop), contentDescription = stringResource(R.string.car_desktop), tint = brand.ink, modifier = Modifier.size(24.dp))
                    }
                } else if (desktop) {
                    Row(
                        Modifier.height(58.dp).clip(RoundedCornerShape(29.dp)).background(brand.shape2).clickable(onClick = onDesktop).padding(horizontal = 22.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Icon(painterResource(R.drawable.ic_rail_desktop), contentDescription = null, tint = brand.ink, modifier = Modifier.size(24.dp))
                        Text(stringResource(R.string.car_desktop), style = MaterialTheme.typography.titleMedium, color = brand.ink)
                    }
                }
            }
        }
    }
}

/** A section's title in Unbounded with the brand's half-disc before it, and a count when given. */
@Composable
private fun SectionTitle(title: String, count: Int? = null, action: Pair<String, () -> Unit>? = null) {
    val brand = LocalBrand.current
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().padding(start = 6.dp, top = 12.dp, bottom = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Canvas(Modifier.size(width = 11.dp, height = 22.dp)) {
            drawArc(brand.shape1, -90f, 180f, true, topLeft = Offset(-size.width, 0f), size = Size(size.width * 2, size.height))
        }
        Text(title, style = MaterialTheme.typography.titleLarge, color = colors.onSurface)
        if (count != null) Pill("$count", background = colors.surfaceContainerHigh, color = colors.onSurfaceVariant)
        if (action != null) {
            Spacer(Modifier.weight(1f))
            Text(
                action.first,
                style = MaterialTheme.typography.labelLarge,
                color = colors.onSurface,
                modifier = Modifier.clip(RoundedCornerShape(50)).background(colors.surfaceContainerHigh)
                    .clickable(onClick = action.second).padding(horizontal = 18.dp, vertical = 10.dp),
            )
        }
    }
}

/**
 * Video is for passengers: the services (and the apps the user dropped in) sit in a panel of their
 * own in accent 2, with a disc in accent 1 in its corner and the passengers-only badge beside its
 * title. Hold and drag arranges it: a card moves along the row, out of the panel to leave it, and
 * an app tile dropped in joins it. While something is dragged over it, it lights up.
 */
@Composable
private fun WatchPanel(
    entries: List<WatchEntry>,
    drag: DragState?,
    loading: Boolean,
    appear: Float,
    row: androidx.compose.foundation.ScrollState,
    hidden: Int,
    onShowHidden: () -> Unit,
    target: Boolean,
    insertAt: Int?,
    onPanel: (visible: Rect, whole: Boolean) -> Unit,
    onCard: (String, Rect) -> Unit,
    onDrop: (Offset) -> Unit,
) {
    val brand = LocalBrand.current
    Box(
        Modifier.padding(top = 8.dp).fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(brand.shape2)
            .then(if (target) Modifier.border(4.dp, brand.shape1, RoundedCornerShape(28.dp)) else Modifier)
            .onGloballyPositioned {
                val visible = it.boundsInWindow()
                onPanel(visible, visible.height >= it.size.height - 1f)
            },
    ) {
        Canvas(Modifier.matchParentSize()) {
            drawCircle(brand.shape1, radius = size.height * 0.55f, center = Offset(size.width - size.height * 0.18f, size.height * 1.05f))
        }
        Column(Modifier.padding(start = 24.dp, end = 24.dp, top = 20.dp, bottom = 22.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            // Wrapping where the panel is narrow (the left half of a side-by-side launcher).
            androidx.compose.foundation.layout.FlowRow(
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
                itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                Text(stringResource(R.string.car_watch_title), style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.ExtraBold, color = brand.ink)
                Pill(stringResource(R.string.car_watch_badge), background = brand.ink, color = brand.shape2)
                if (drag != null) {
                    Text(stringResource(R.string.car_watch_arrange_hint), style = MaterialTheme.typography.bodyMedium, color = brand.ink.copy(alpha = 0.6f))
                }
                if (hidden > 0) {
                    Text(
                        pluralStringResource(R.plurals.car_watch_show_hidden, hidden, hidden),
                        style = MaterialTheme.typography.labelLarge,
                        color = brand.ink,
                        modifier = Modifier.clip(RoundedCornerShape(50)).background(brand.paper.copy(alpha = 0.6f))
                            .clickable(onClick = onShowHidden).padding(horizontal = 12.dp, vertical = 6.dp),
                    )
                }
            }
            if (loading) {
                // The services' cards are being read: their places, shimmering.
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    repeat(6) { Skeleton(Modifier.size(width = 156.dp, height = 150.dp), RoundedCornerShape(20.dp)) }
                }
            } else if (entries.isEmpty()) {
                Text(
                    stringResource(R.string.car_watch_empty),
                    style = MaterialTheme.typography.bodyLarge,
                    color = brand.ink.copy(alpha = 0.7f),
                    modifier = Modifier.padding(vertical = 24.dp),
                )
            }
            if (!loading) Row(Modifier.graphicsLayer { alpha = appear }.horizontalScroll(row), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                // Where a drop lands, shown while dragging: a cobalt bar between the cards (the
                // dragged card itself does not count).
                val marker: @Composable () -> Unit = {
                    Box(Modifier.width(6.dp).height(150.dp).clip(RoundedCornerShape(3.dp)).background(brand.shape1))
                }
                var others = 0
                for (e in entries) {
                    val isDragged = drag?.key == e.key
                    if (!isDragged && insertAt == others) marker()
                    if (!isDragged) others++
                    WatchCard(
                        e,
                        // Unclipped: boundsInWindow() gives a card scrolled out of the row an empty rectangle at 0,
                        // which counted every hidden card as being on the left.
                        Modifier.onGloballyPositioned { onCard(e.key, Rect(it.positionInWindow(), it.size.toSize())) }
                            .dragToArrange(drag, e.key, e.label, e.icon, fromWatch = true, onDrop = onDrop)
                            .graphicsLayer { alpha = if (drag?.key == e.key) 0.35f else 1f },
                    )
                }
                if (insertAt != null && insertAt >= others) marker()
            }
        }
    }
}

/** A Watch entry: its icon, its name and a note (your account, website, app). */
@Composable
private fun WatchCard(e: WatchEntry, modifier: Modifier) {
    val colors = MaterialTheme.colorScheme
    val brand = LocalBrand.current
    Column(
        modifier.width(156.dp).clip(RoundedCornerShape(20.dp)).background(brand.ink).clickable(onClick = e.open)
            .padding(top = 18.dp, bottom = 14.dp, start = 10.dp, end = 10.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(Modifier.size(64.dp).clip(RoundedCornerShape(16.dp)).background(colors.surfaceContainerHighest), contentAlignment = Alignment.Center) {
            if (e.icon != null) {
                Image(e.icon, contentDescription = null, modifier = Modifier.size(64.dp).clip(RoundedCornerShape(16.dp)))
            } else {
                Text(e.label.take(1), style = MaterialTheme.typography.headlineMedium, color = colors.onSurface)
            }
        }
        Text(e.label, style = MaterialTheme.typography.titleSmall, color = brand.paper, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
        Text(stringResource(e.note), style = MaterialTheme.typography.labelSmall, color = brand.paper.copy(alpha = 0.7f), maxLines = 1, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
    }
}

/** A recent app or service as a paper card, a cobalt disc cropped in its corner. */
@Composable
private fun ContinueCard(label: String, @androidx.annotation.StringRes note: Int, icon: ImageBitmap?, onClick: () -> Unit, onClose: () -> Unit) {
    val brand = LocalBrand.current
    Box(Modifier.size(width = 300.dp, height = 124.dp).clip(RoundedCornerShape(24.dp)).background(brand.paper).clickable(onClick = onClick)) {
        Canvas(Modifier.matchParentSize()) {
            drawCircle(brand.shape1, radius = size.height * 0.46f, center = Offset(size.width, 0f))
            drawCircle(brand.shape2, radius = size.height * 0.16f, center = Offset(size.width - size.height * 0.62f, size.height * 0.2f))
        }
        Row(Modifier.fillMaxSize().padding(horizontal = 18.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            if (icon != null) Image(icon, contentDescription = null, modifier = Modifier.size(56.dp).clip(RoundedCornerShape(16.dp)))
            Column(Modifier.weight(1f).padding(end = 36.dp)) {
                Text(label, style = MaterialTheme.typography.titleLarge, color = brand.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(stringResource(note), style = MaterialTheme.typography.bodyMedium, color = brand.ink.copy(alpha = 0.6f))
            }
        }
        // Out of Continue (and closed on the car if it runs there).
        Box(
            Modifier.align(Alignment.TopEnd).padding(10.dp).size(34.dp).clip(RoundedCornerShape(50))
                .background(brand.ink.copy(alpha = 0.78f)).clickable(onClick = onClose),
            contentAlignment = Alignment.Center,
        ) {
            Canvas(Modifier.size(12.dp)) {
                val w = 2.dp.toPx()
                drawLine(brand.paper, Offset(0f, 0f), Offset(size.width, size.height), w, cap = androidx.compose.ui.graphics.StrokeCap.Round)
                drawLine(brand.paper, Offset(size.width, 0f), Offset(0f, size.height), w, cap = androidx.compose.ui.graphics.StrokeCap.Round)
            }
        }
    }
}

/** Android Auto's map of a navigation app, as a cobalt card. */
@Composable
private fun NavigationCard(app: CarApp, onClick: () -> Unit) {
    val brand = LocalBrand.current
    Box(Modifier.size(width = 300.dp, height = 124.dp).clip(RoundedCornerShape(24.dp)).background(brand.shape1).clickable(onClick = onClick)) {
        Canvas(Modifier.matchParentSize()) {
            drawCircle(brand.shape2, radius = size.height * 0.4f, center = Offset(size.width, size.height))
        }
        Row(Modifier.fillMaxSize().padding(horizontal = 18.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            Image(app.icon, contentDescription = null, modifier = Modifier.size(56.dp).clip(RoundedCornerShape(16.dp)))
            Column(Modifier.weight(1f)) {
                Text(app.label, style = MaterialTheme.typography.titleLarge, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(stringResource(R.string.car_navigation_card), style = MaterialTheme.typography.bodyMedium, color = Color.White.copy(alpha = 0.8f))
            }
        }
    }
}

/** A Continue row's height, side by side: half a card's, so the apps stay in view beside it. */
private val CONTINUE_ROW_HEIGHT = 64.dp

/** A recent app or service as a paper row, side by side: its icon, name and note, and its X. */
@Composable
private fun ContinueRow(label: String, @androidx.annotation.StringRes note: Int, icon: ImageBitmap?, onClick: () -> Unit, onClose: () -> Unit) {
    val brand = LocalBrand.current
    Row(
        Modifier.fillMaxWidth().height(CONTINUE_ROW_HEIGHT).clip(RoundedCornerShape(20.dp)).background(brand.paper).clickable(onClick = onClick)
            .padding(start = 12.dp, end = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (icon != null) Image(icon, contentDescription = null, modifier = Modifier.size(44.dp).clip(RoundedCornerShape(12.dp)))
        Column(Modifier.weight(1f)) {
            Text(label, style = MaterialTheme.typography.titleMedium, color = brand.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(stringResource(note), style = MaterialTheme.typography.bodySmall, color = brand.ink.copy(alpha = 0.6f), maxLines = 1)
        }
        // Out of Continue (and closed on the car if it runs there).
        Box(
            Modifier.size(44.dp).clip(CircleShape).clickable(onClick = onClose),
            contentAlignment = Alignment.Center,
        ) {
            Box(Modifier.size(32.dp).clip(CircleShape).background(brand.ink.copy(alpha = 0.78f)), contentAlignment = Alignment.Center) {
                Canvas(Modifier.size(11.dp)) {
                    val w = 2.dp.toPx()
                    drawLine(brand.paper, Offset(0f, 0f), Offset(size.width, size.height), w, cap = androidx.compose.ui.graphics.StrokeCap.Round)
                    drawLine(brand.paper, Offset(size.width, 0f), Offset(0f, size.height), w, cap = androidx.compose.ui.graphics.StrokeCap.Round)
                }
            }
        }
    }
}

/** A layout card's width in one column, where the cards lie in a row, and its height (two lines of names). */
private val LAYOUT_CARD_WIDTH = 340.dp
private val LAYOUT_ROW_HEIGHT = 76.dp

/**
 * A split screen as a row: a little picture of the car screen with its two apps at their sizes,
 * their names and sizes. Saved, on the brand's paper with an X that removes it; offered (the
 * split on show before Home), outlined with Save. A tap on it opens both apps as it shows them.
 */
@Composable
private fun LayoutRow(
    layout: SavedLayout,
    saved: Boolean,
    driverLeft: Boolean,
    icon: (String) -> ImageBitmap?,
    modifier: Modifier,
    onOpen: () -> Unit,
    onAction: () -> Unit,
) {
    val context = LocalContext.current
    val brand = LocalBrand.current
    val colors = MaterialTheme.colorScheme
    val label = remember(layout) { LayoutsSetting.label(context, layout) }
    val (left, right) = layout.percents(driverLeft)
    val ink = if (saved) brand.ink else colors.onSurface
    val outline = colors.outline
    Row(
        modifier.height(LAYOUT_ROW_HEIGHT).clip(RoundedCornerShape(20.dp))
            .then(
                if (saved) Modifier.background(brand.paper)
                else Modifier.drawBehind {
                    val w = 2.dp.toPx()
                    drawRoundRect(
                        outline,
                        topLeft = Offset(w / 2, w / 2),
                        size = Size(size.width - w, size.height - w),
                        cornerRadius = androidx.compose.ui.geometry.CornerRadius(20.dp.toPx() - w / 2),
                        style = Stroke(w, pathEffect = androidx.compose.ui.graphics.PathEffect.dashPathEffect(floatArrayOf(8.dp.toPx(), 6.dp.toPx()))),
                    )
                },
            )
            .clickable(onClick = onOpen).padding(start = 10.dp, end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        LayoutPreview(layout, driverLeft, icon, if (saved) brand.ink.copy(alpha = 0.12f) else colors.surfaceContainerHighest)
        // The names on up to two lines: a half of the launcher is narrow.
        Column(Modifier.weight(1f)) {
            Text(label, style = MaterialTheme.typography.titleSmall, color = ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
            // Left to right in every language, as the picture beside it shows the two apps.
            Text(
                "\u2066" + stringResource(R.string.car_layout_sizes, left, right) + "\u2069",
                style = MaterialTheme.typography.bodySmall,
                color = ink.copy(alpha = 0.65f),
                maxLines = 1,
            )
        }
        if (saved) {
            val remove = stringResource(R.string.car_layout_remove)
            Box(
                Modifier.size(44.dp).clip(CircleShape).clickable(onClick = onAction)
                    .semantics { contentDescription = remove },
                contentAlignment = Alignment.Center,
            ) {
                Box(Modifier.size(32.dp).clip(CircleShape).background(brand.ink.copy(alpha = 0.78f)), contentAlignment = Alignment.Center) {
                    Canvas(Modifier.size(11.dp)) {
                        val w = 2.dp.toPx()
                        drawLine(brand.paper, Offset(0f, 0f), Offset(size.width, size.height), w, cap = androidx.compose.ui.graphics.StrokeCap.Round)
                        drawLine(brand.paper, Offset(size.width, 0f), Offset(0f, size.height), w, cap = androidx.compose.ui.graphics.StrokeCap.Round)
                    }
                }
            }
        } else {
            Box(
                Modifier.height(44.dp).clip(RoundedCornerShape(22.dp)).background(brand.shape2).clickable(onClick = onAction).padding(horizontal = 14.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(stringResource(R.string.car_layout_save), style = MaterialTheme.typography.titleSmall, color = brand.ink, maxLines = 1)
            }
        }
    }
}

/** A little car screen: the layout's two apps side by side at its size, the driver's on their side whatever the language. */
@Composable
private fun LayoutPreview(layout: SavedLayout, driverLeft: Boolean, icon: (String) -> ImageBitmap?, panel: Color) {
    val (leftApp, rightApp) = if (driverLeft) layout.driver to layout.other else layout.other to layout.driver
    val (left, right) = layout.percents(driverLeft)
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        Row(Modifier.size(width = 68.dp, height = 44.dp), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
            for ((name, weight) in listOf(leftApp to left, rightApp to right)) {
                Box(
                    Modifier.weight(weight.coerceAtLeast(10).toFloat()).fillMaxHeight().clip(RoundedCornerShape(8.dp)).background(panel),
                    contentAlignment = Alignment.Center,
                ) {
                    val bitmap = icon(name)
                    if (bitmap != null) Image(bitmap, contentDescription = null, modifier = Modifier.size(22.dp))
                    else if (name == CarShell.DESKTOP) Icon(painterResource(R.drawable.ic_rail_desktop), contentDescription = null, modifier = Modifier.size(20.dp))
                }
            }
        }
    }
}

/** Android Auto's map of a navigation app as a cobalt row, side by side. */
@Composable
private fun NavigationRow(app: CarApp, onClick: () -> Unit) {
    val brand = LocalBrand.current
    Row(
        Modifier.fillMaxWidth().height(CONTINUE_ROW_HEIGHT).clip(RoundedCornerShape(20.dp)).background(brand.shape1).clickable(onClick = onClick)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Image(app.icon, contentDescription = null, modifier = Modifier.size(44.dp).clip(RoundedCornerShape(12.dp)))
        Column(Modifier.weight(1f)) {
            Text(app.label, style = MaterialTheme.typography.titleMedium, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(stringResource(R.string.car_navigation_card), style = MaterialTheme.typography.bodySmall, color = Color.White.copy(alpha = 0.8f), maxLines = 1)
        }
    }
}

/** An app as a tile: its icon and its name on a panel; [compact] in the right half, side by side. */
@Composable
private fun AppTile(app: CarApp, modifier: Modifier = Modifier, compact: Boolean = false, onClick: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Column(
        modifier.fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(colors.surfaceContainer).clickable(onClick = onClick)
            .padding(top = if (compact) 16.dp else 22.dp, bottom = if (compact) 12.dp else 16.dp, start = 10.dp, end = 10.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(if (compact) 8.dp else 12.dp),
    ) {
        Image(app.icon, contentDescription = null, modifier = Modifier.size(if (compact) 54.dp else 64.dp))
        Text(
            app.label,
            style = MaterialTheme.typography.titleSmall,
            color = colors.onSurface,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

/** How many app tiles the launcher shows as skeletons while it reads the apps. */
private const val SKELETON_TILES = 12

/**
 * A card's place while the launcher reads the apps: the theme's surface with a slow shimmer
 * across it, the size and shape of what comes.
 */
@Composable
private fun Skeleton(modifier: Modifier, shape: androidx.compose.ui.graphics.Shape) {
    val colors = MaterialTheme.colorScheme
    val shimmer = androidx.compose.animation.core.rememberInfiniteTransition(label = "skeleton")
    val at by shimmer.animateFloat(
        initialValue = -0.6f,
        targetValue = 1.6f,
        animationSpec = androidx.compose.animation.core.infiniteRepeatable(tween(durationMillis = 1400, easing = androidx.compose.animation.core.LinearEasing)),
        label = "shimmer",
    )
    Box(
        modifier.clip(shape).drawWithCache {
            val band = size.width * 0.6f
            val x = size.width * at
            val brush = androidx.compose.ui.graphics.Brush.linearGradient(
                listOf(colors.surfaceContainer, colors.surfaceContainerHighest, colors.surfaceContainer),
                start = Offset(x - band, 0f),
                end = Offset(x + band, size.height),
            )
            onDrawBehind { drawRect(brush) }
        },
    )
}

/** What the phone button opens on this phone: its dialer's recent calls (see [callsTarget]). */
private fun callsTargetOf(context: Context): CallsTarget? {
    val pm = context.packageManager
    val history = pm.queryIntentActivities(Intent(Intent.ACTION_VIEW).setType(CALL_HISTORY_TYPE), 0)
        .map { "${it.activityInfo.packageName}/${it.activityInfo.name}" }
    val dialer = context.getSystemService(TelecomManager::class.java)?.defaultDialerPackage
    val launcher = dialer?.let { pm.getLaunchIntentForPackage(it)?.component?.flattenToString() }
    return callsTarget(history, dialer, launcher)
}

/** Opens the phone's recent calls in a window on the car. */
private fun openRecentCalls(context: Context) {
    when (val target = callsTargetOf(context)) {
        is CallsTarget.History -> ShellBus.actions?.openTyped(target.component, Intent.ACTION_VIEW, CALL_HISTORY_TYPE)
        is CallsTarget.Dialer -> ShellBus.actions?.open(target.component.substringBefore('/'), target.component.substringAfter('/'))
        null -> Unit
    }
}

/**
 * Opens the phone's Settings (whichever app answers ACTION_SETTINGS) in a window on the car, by
 * its launcher entry as the launcher's own tile does: the activity ACTION_SETTINGS names can
 * refuse another display (Android 13's homepage did, leaving the window black).
 */
internal fun openPhoneSettings(context: Context) {
    val pm = context.packageManager
    val component = Intent(android.provider.Settings.ACTION_SETTINGS).resolveActivity(pm) ?: return
    val entry = pm.getLaunchIntentForPackage(component.packageName)?.component ?: component
    ShellBus.actions?.open(entry.packageName, entry.className)
}

