// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.accounts

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.telephony.TelephonyManager
import androidx.browser.customtabs.CustomTabsClient
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.cardroid.R
import app.cardroid.browser.PhoneSignInActivity
import app.cardroid.core.sites.rankSites
import app.cardroid.core.sites.shippedSites
import app.cardroid.shell.CarSite
import app.cardroid.shell.SiteIcons
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.Locale

/**
 * Streaming accounts, signed in on the phone: the services play in Chrome tabs on the car, which
 * share Chrome's logins, so each site opens in Chrome here (the phone's keyboard and Chrome's
 * password manager); without Chrome, in the car browser's own storage. The app keeps no passwords.
 */
@Composable
fun AccountsCard(open: Boolean, onOpen: (Boolean) -> Unit) {
    val context = LocalContext.current
    val sites by produceState(emptyList<CarSite>()) { value = withContext(Dispatchers.IO) { services(context) } }
    ElevatedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(horizontal = 24.dp, vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(stringResource(R.string.phone_accounts_title), style = MaterialTheme.typography.titleMedium)
                    Text(
                        stringResource(R.string.phone_accounts_summary),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                TextButton(onClick = { onOpen(!open) }, modifier = Modifier.offset(x = 12.dp)) { Text(stringResource(if (open) R.string.phone_card_hide else R.string.phone_card_show)) }
            }
            AnimatedVisibility(open) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (s in sites) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                            if (s.icon != null) Image(s.icon, contentDescription = null, modifier = Modifier.size(40.dp).clip(RoundedCornerShape(10.dp)))
                            Column(Modifier.weight(1f)) {
                                Text(s.site.name, style = MaterialTheme.typography.bodyLarge)
                                if (s.installed) {
                                    Text(stringResource(R.string.phone_accounts_app_installed), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                            }
                            FilledTonalButton(onClick = { signIn(context, s.site.url) }) { Text(stringResource(R.string.phone_accounts_sign_in)) }
                        }
                    }
                }
            }
        }
    }
}

/** The site in Chrome on the phone (the logins the car's Chrome tabs use), else in the car browser's storage. */
private fun signIn(context: Context, url: String) {
    app.cardroid.setup.SetupPrefs.markAccounts(context)
    val uri = Uri.parse(url)
    if (CustomTabsClient.getPackageName(context, null) != null) {
        CustomTabsIntent.Builder().setShowTitle(true).build().launchUrl(context, uri)
    } else {
        context.startActivity(Intent(context, PhoneSignInActivity::class.java).setAction(Intent.ACTION_VIEW).setData(uri))
    }
}

private fun services(context: Context): List<CarSite> {
    val pm = context.packageManager
    val all = shippedSites()
    val installed = all.flatMap { it.packages }.filter { runCatching { pm.getPackageInfo(it, 0) }.isSuccess }.toSet()
    val country = runCatching { context.getSystemService(TelephonyManager::class.java).simCountryIso }.getOrNull()
        ?.takeIf { it.isNotEmpty() } ?: Locale.getDefault().country
    val px = (40 * context.resources.displayMetrics.density).toInt()
    return rankSites(all, installed, country).map { CarSite(it, SiteIcons.load(context, it, px), it.packages.any { p -> p in installed }) }
}
