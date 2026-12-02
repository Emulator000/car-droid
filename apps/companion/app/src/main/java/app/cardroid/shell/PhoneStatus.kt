// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.BatteryManager
import android.telephony.TelephonyCallback
import android.telephony.TelephonyDisplayInfo
import android.telephony.TelephonyManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.delay

/** The phone's battery and mobile network, for the car shell's status. */
data class PhoneState(val batteryPct: Int? = null, val charging: Boolean = false, val bars: Int? = null, val network: String = "")

/** The phone's status, kept current while the shell shows. */
@Composable
fun rememberPhoneState(): PhoneState {
    val context = LocalContext.current
    var state by remember { mutableStateOf(PhoneState()) }
    var display by remember { mutableStateOf<TelephonyDisplayInfo?>(null) }
    // The 5G mark follows the network's display information, as the phone's status bar does.
    DisposableEffect(Unit) {
        val tm = context.getSystemService(TelephonyManager::class.java)
        val callback = object : TelephonyCallback(), TelephonyCallback.DisplayInfoListener {
            override fun onDisplayInfoChanged(info: TelephonyDisplayInfo) {
                display = info
            }
        }
        val registered = runCatching { tm.registerTelephonyCallback(context.mainExecutor, callback) }.isSuccess
        onDispose { if (registered) runCatching { tm.unregisterTelephonyCallback(callback) } }
    }
    LaunchedEffect(display) {
        while (true) {
            state = read(context, display)
            delay(10_000)
        }
    }
    return state
}

private fun read(context: Context, info: TelephonyDisplayInfo?): PhoneState {
    val battery = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
    val level = battery?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
    val scale = battery?.getIntExtra(BatteryManager.EXTRA_SCALE, 100) ?: 100
    val tm = context.getSystemService(TelephonyManager::class.java)
    val bars = runCatching { tm.signalStrength?.level }.getOrNull()
    val type = runCatching { tm.dataNetworkType }.getOrDefault(TelephonyManager.NETWORK_TYPE_UNKNOWN)
    return PhoneState(
        batteryPct = if (level >= 0 && scale > 0) level * 100 / scale else null,
        charging = (battery?.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) ?: 0) != 0,
        bars = bars,
        network = networkLabel(info?.overrideNetworkType ?: TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_NONE, info?.networkType ?: type),
    )
}

/** The label a phone's status bar shows for the mobile network (European style: 4G for LTE). */
private fun networkLabel(override: Int, type: Int): String = when (override) {
    TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_NR_ADVANCED -> "5G+"
    TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_NR_NSA -> "5G"
    TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_LTE_ADVANCED_PRO, TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_LTE_CA -> "4G+"
    else -> when (type) {
        TelephonyManager.NETWORK_TYPE_NR -> "5G"
        TelephonyManager.NETWORK_TYPE_LTE -> "4G"
        TelephonyManager.NETWORK_TYPE_HSPAP, TelephonyManager.NETWORK_TYPE_HSPA, TelephonyManager.NETWORK_TYPE_HSDPA,
        TelephonyManager.NETWORK_TYPE_HSUPA, TelephonyManager.NETWORK_TYPE_UMTS -> "3G"
        TelephonyManager.NETWORK_TYPE_EDGE -> "E"
        TelephonyManager.NETWORK_TYPE_GPRS -> "G"
        else -> ""
    }
}
