// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.update

import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import app.cardroid.R
import app.cardroid.core.update.ChangelogSection
import app.cardroid.core.update.changelogSections
import app.cardroid.core.update.sectionFor
import app.cardroid.core.update.showWhatsNew

/** What is new in this version (CHANGELOG.md, in the APK's assets), shown once after an update. */
object WhatsNew {
    private const val PREFS = "whats-new"
    private const val SEEN = "seen"

    fun sections(context: Context): List<ChangelogSection> = runCatching {
        context.assets.open("CHANGELOG.md").bufferedReader().use { changelogSections(it.readText()) }
    }.getOrDefault(emptyList())

    /**
     * This version's section the first time it opens after an update, and never again; null on a
     * fresh install. Versions before this one kept no record: an app updated since it was first
     * installed counts as coming from an older version.
     */
    fun takeNew(context: Context): ChangelogSection? {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        val installed = info.versionName ?: return null
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val seen = prefs.getString(SEEN, null) ?: "0".takeIf { info.lastUpdateTime > info.firstInstallTime }
        prefs.edit { putString(SEEN, installed) }
        return if (showWhatsNew(seen, installed)) sectionFor(sections(context), installed) else null
    }
}

/** A changelog's sections in a dialog: each version, its items with their bold lead-ins. */
@Composable
fun ChangelogDialog(title: String, sections: List<ChangelogSection>, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.phone_changelog_ok)) } },
        title = { Text(title) },
        text = {
            Column(Modifier.heightIn(max = 480.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                for (s in sections) {
                    if (sections.size > 1) Text(s.version, style = MaterialTheme.typography.titleSmall)
                    for (item in s.items) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text("•", style = MaterialTheme.typography.bodyMedium)
                            Text(bold(item), style = MaterialTheme.typography.bodyMedium)
                        }
                    }
                }
            }
        },
    )
}

/** `**bold**` drawn bold, `*italic*` marks dropped. */
private fun bold(item: String) = buildAnnotatedString {
    val parts = item.split("**")
    parts.forEachIndexed { i, part ->
        val text = part.replace("*", "")
        if (i % 2 == 1) withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { append(text) } else append(text)
    }
}
