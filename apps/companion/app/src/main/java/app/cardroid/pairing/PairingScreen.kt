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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import app.cardroid.R
import app.cardroid.core.Pairing
import app.cardroid.core.parsePairing
import app.cardroid.ui.text

/**
 * Pairing with a key: scan the QR code `cardroid-key pairing-qr` shows on the PC. Shows which key
 * is paired, and lets the user scan again or forget it.
 */
@Composable
fun PairingCard(store: TokenStore, modifier: Modifier = Modifier, onChanged: (Pairing?) -> Unit = {}) {
    var paired by remember { mutableStateOf(store.load()) }
    var problem by remember { mutableStateOf<app.cardroid.core.ui.Words?>(null) }
    val scan = rememberLauncherForActivityResult(ScanContract()) { result ->
        val text = result.contents ?: return@rememberLauncherForActivityResult
        runCatching { parsePairing(text) }
            .onSuccess {
                store.save(it)
                paired = it
                problem = null
                onChanged(it)
            }
            .onFailure { problem = (it as? app.cardroid.core.PairingCodeError)?.words ?: app.cardroid.core.ui.Words(app.cardroid.core.ui.Line.Said, it.message.orEmpty()) }
    }
    val options = ScanOptions()
        .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
        .setPrompt(stringResource(R.string.phone_pairing_scan_prompt))
        .setBeepEnabled(false)
        .setOrientationLocked(false)

    // A section of the settings card, not a card of its own.
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.phone_pairing_title), style = MaterialTheme.typography.bodyLarge)
            val p = paired
            Text(
                if (p == null) {
                    stringResource(R.string.phone_pairing_none)
                } else {
                    p.host?.let { stringResource(R.string.phone_pairing_agent, it, p.port.toString()) }
                        ?: stringResource(R.string.phone_pairing_key, p.port.toString())
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            problem?.let {
                Text(it.text(), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 4.dp)) {
                OutlinedButton(onClick = { scan.launch(options) }) { Text(stringResource(if (p == null) R.string.phone_pairing_scan else R.string.phone_pairing_scan_again)) }
                if (p != null) {
                    OutlinedButton(onClick = {
                        store.clear()
                        paired = null
                        onChanged(null)
                    }) { Text(stringResource(R.string.phone_pairing_forget)) }
                }
            }
    }
}
