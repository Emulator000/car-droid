// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.debug

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.cardroid.BuildConfig
import app.cardroid.adb.WirelessHelper
import app.cardroid.core.debug.LogRing
import app.cardroid.core.ui.Status
import app.cardroid.pairing.TokenStore
import app.cardroid.setup.AndroidAutoListing
import app.cardroid.shell.CarScreenSetting
import app.cardroid.stream.CarDisplayService
import app.cardroid.stream.CarStatusBoard
import app.cardroid.stream.InsideAndroidAutoSetting
import app.cardroid.stream.PassengerSetting
import app.cardroid.stream.PerformanceSetting
import app.cardroid.ui.CarDroidTheme

/**
 * The hidden debug page (ten taps on the version row, then ⋮): the app's state, ways to force
 * or restore things, and two live logs, the app's own (with debug logging on) and the key's
 * (its black box first, then its lines as they come).
 */
class DebugActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            CarDroidTheme {
                Surface(Modifier.fillMaxSize()) { DebugPage(onBack = ::finish) }
            }
        }
    }
}

/** Opens the debug page. */
fun openDebugPage(context: Context) {
    context.startActivity(Intent(context, DebugActivity::class.java))
}

@Composable
private fun DebugPage(onBack: () -> Unit) {
    val status by CarStatusBoard.state.collectAsState()
    Column(
        Modifier.safeDrawingPadding().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = onBack) { Text("Back") }
            Text("Debug", style = MaterialTheme.typography.headlineSmall)
        }
        LoggingCard()
        StateCard(status)
        ActionsCard()
        AppLogCard()
        KeyLogCard(status)
    }
}

@Composable
private fun Section(title: String, content: @Composable () -> Unit) {
    ElevatedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(horizontal = 20.dp, vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(title, style = MaterialTheme.typography.titleMedium)
            content()
        }
    }
}

@Composable
private fun LoggingCard() {
    val context = LocalContext.current
    var on by remember { mutableStateOf(AppLog.on) }
    Section("Debug logging") {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).padding(end = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text("Keep the app's log", style = MaterialTheme.typography.bodyLarge)
                Text(
                    if (BuildConfig.DEBUG) {
                        "Always on in debug builds."
                    } else {
                        "Off, the app gathers nothing and Car Droid runs at full speed. On, its lines go below and to the phone's log."
                    },
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            Switch(
                checked = on,
                enabled = !BuildConfig.DEBUG,
                onCheckedChange = {
                    AppLog.set(context, it)
                    on = AppLog.on
                },
            )
        }
    }
}

@Composable
private fun StateCard(s: Status) {
    val context = LocalContext.current
    val listed = remember(s) { AndroidAutoListing.listed(context) }
    Section("State") {
        val rows = listOf(
            "Version" to "${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE}, ${BuildConfig.BUILD_TYPE})",
            "Car display service" to if (s.running) "running" else "stopped",
            "Helper" to if (s.helper) "running" else "not running",
            "Key" to "${s.link}" + (s.where?.let { " ($it)" } ?: ""),
            "Mode" to (s.mode?.toString() ?: "-"),
            "Car display" to (s.display ?: "-"),
            "Inside Android Auto now" to yes(s.insideAndroidAutoNow),
            "In Android Auto's apps" to yes(listed),
            "Inside Android Auto, also with a key" to yes(InsideAndroidAutoSetting.on(context)),
            "Performance mode" to yes(PerformanceSetting.on(context)),
            "Android Auto's map in the launcher" to yes(CarScreenSetting.inLauncher(context)),
            "Passenger use" to yes(PassengerSetting.on(context)),
            "Problem" to (s.problem ?: "-"),
        )
        for ((label, value) in rows) {
            Row {
                Text(label, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                Text(value, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
            }
        }
    }
}

private fun yes(on: Boolean) = if (on) "yes" else "no"

@Composable
private fun ActionsCard() {
    val context = LocalContext.current
    var forget by remember { mutableStateOf(false) }
    Section("Force or restore") {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Action("Start the helper") { WirelessHelper.start(context) }
            Action("Car Droid on the car") { CarDisplayService.start(context, CarDisplayService.ACTION_MIRROR) }
            Action("Back to Android Auto") { CarDisplayService.start(context, CarDisplayService.ACTION_BACK_TO_ANDROID_AUTO) }
            Action("Restart the car display") {
                CarDisplayService.start(context, CarDisplayService.ACTION_STOP)
                android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({ CarDisplayService.start(context) }, 1_500)
            }
            Action("Set up Android Auto's apps") {
                toast(context, "Android Auto's apps: ${AndroidAutoListing.start(context)}")
            }
            Action("Forget the listing attempts") {
                AndroidAutoListing.reset(context)
                toast(context, "Android Auto's apps: attempts forgotten")
            }
            Action("Forget the key's pairing") { forget = true }
        }
    }
    if (forget) {
        AlertDialog(
            onDismissRequest = { forget = false },
            title = { Text("Forget the key's pairing?") },
            text = { Text("Car Droid pairs again by itself on the key's Wi-Fi.") },
            confirmButton = {
                TextButton(onClick = {
                    TokenStore(context).clear()
                    forget = false
                    toast(context, "The key's pairing is forgotten")
                }) { Text("Forget") }
            },
            dismissButton = { TextButton(onClick = { forget = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun Action(label: String, onClick: () -> Unit) {
    OutlinedButton(onClick = onClick) { Text(label) }
}

@Composable
private fun AppLogCard() {
    val version = remember { mutableIntStateOf(0) }
    DisposableEffect(Unit) {
        val l: () -> Unit = { version.intValue++ }
        AppLog.listen(l)
        onDispose { AppLog.unlisten(l) }
    }
    Section("App log") {
        if (!AppLog.on) Text("Turn on debug logging above to gather the app's lines.", style = MaterialTheme.typography.bodySmall)
        LogView(AppLog.ring, version.intValue, "Car Droid app log")
    }
}

@Composable
private fun KeyLogCard(s: Status) {
    var following by remember { mutableStateOf(KeyLogBus.wanted) }
    val version = remember { mutableIntStateOf(0) }
    DisposableEffect(Unit) {
        val l: () -> Unit = { version.intValue++ }
        KeyLogBus.listenText(l)
        onDispose { KeyLogBus.unlistenText(l) }
    }
    Section("Key log") {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).padding(end = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text("Follow the key's log", style = MaterialTheme.typography.bodyLarge)
                Text(
                    "Its black box first (also from before a restart), then its lines as they come. Needs a Car Droid key with its latest software, connected now (${s.link}).",
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            Switch(checked = following, onCheckedChange = {
                KeyLogBus.want(it)
                following = it
            })
        }
        LogView(KeyLogBus.ring, version.intValue, "Car Droid key log")
    }
}

/** The last lines of [ring], following the end as lines come; copy, share and clear. */
@Composable
private fun LogView(ring: LogRing, version: Int, title: String) {
    val context = LocalContext.current
    var cleared by remember { mutableIntStateOf(0) }
    val lines = remember(version, cleared) { ring.lines() }
    val list = rememberLazyListState()
    LaunchedEffect(lines.size) { if (lines.isNotEmpty()) list.scrollToItem(lines.size - 1) }
    Box(
        Modifier.fillMaxWidth().height(360.dp)
            .background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(12.dp))
            .padding(8.dp),
    ) {
        if (lines.isEmpty()) {
            Text("Nothing yet.", style = MaterialTheme.typography.bodySmall)
        } else {
            LazyColumn(state = list) {
                items(lines) { line ->
                    Text(line, fontFamily = FontFamily.Monospace, fontSize = 10.sp, lineHeight = 12.sp)
                }
            }
        }
    }
    HorizontalDivider()
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(onClick = {
            val clip = context.getSystemService(ClipboardManager::class.java)
            clip.setPrimaryClip(ClipData.newPlainText(title, ring.text().takeLast(SHARE_CHARS)))
            toast(context, "Copied")
        }) { Text("Copy") }
        OutlinedButton(onClick = {
            val send = Intent(Intent.ACTION_SEND).setType("text/plain")
                .putExtra(Intent.EXTRA_SUBJECT, title)
                .putExtra(Intent.EXTRA_TEXT, ring.text().takeLast(SHARE_CHARS))
            context.startActivity(Intent.createChooser(send, title))
        }) { Text("Share") }
        OutlinedButton(onClick = {
            ring.clear()
            cleared++
        }) { Text("Clear") }
    }
}

/** What copy and share carry at most: an intent's extras must stay well under a megabyte. */
private const val SHARE_CHARS = 200_000

private fun toast(context: Context, text: String) = Toast.makeText(context, text, Toast.LENGTH_SHORT).show()
