// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.pairing

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import app.cardroid.core.Pairing
import app.cardroid.core.parsePairing

/**
 * Pairing with a key: scan the QR code `cardroid-key pairing-qr` shows on the PC. Shows which key
 * is paired, and lets the user scan again or forget it.
 */
@Composable
fun PairingCard(store: TokenStore, modifier: Modifier = Modifier, onChanged: (Pairing?) -> Unit = {}) {
    var paired by remember { mutableStateOf(store.load()) }
    var problem by remember { mutableStateOf<String?>(null) }
    val scan = rememberLauncherForActivityResult(ScanContract()) { result ->
        val text = result.contents ?: return@rememberLauncherForActivityResult
        runCatching { parsePairing(text) }
            .onSuccess {
                store.save(it)
                paired = it
                problem = null
                onChanged(it)
            }
            .onFailure { problem = it.message }
    }
    val options = ScanOptions()
        .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
        .setPrompt("Point the camera at the code cardroid-key pairing-qr shows")
        .setBeepEnabled(false)
        .setOrientationLocked(false)

    // A section of the settings card, not a card of its own.
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Pair with a desk agent", style = MaterialTheme.typography.bodyLarge)
            val p = paired
            Text(
                if (p == null) {
                    "A key pairs by itself. For an agent on a PC, scan the code cardroid-key pairing-qr shows."
                } else {
                    "Paired with ${p.host?.let { "the agent at $it" } ?: "the key on this Wi-Fi"}, port ${p.port}."
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            problem?.let {
                Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 4.dp)) {
                OutlinedButton(onClick = { scan.launch(options) }) { Text(if (p == null) "Scan a code" else "Scan again") }
                if (p != null) {
                    OutlinedButton(onClick = {
                        store.clear()
                        paired = null
                        onChanged(null)
                    }) { Text("Forget the key") }
                }
            }
    }
}
