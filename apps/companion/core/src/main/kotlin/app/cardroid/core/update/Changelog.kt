// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.update

/** A version's part of CHANGELOG.md: the version its heading names, and its items. */
data class ChangelogSection(val version: String, val items: List<String>)

/**
 * The versions of CHANGELOG.md, newest first as it lists them: a `## <version>` heading, then
 * items (`- ` lines, their wrapped lines joined), `**bold**` kept for the screen to draw.
 */
fun changelogSections(md: String): List<ChangelogSection> {
    val out = mutableListOf<ChangelogSection>()
    var version: String? = null
    val items = mutableListOf<String>()
    fun close() {
        version?.let { out += ChangelogSection(it, items.toList()) }
        items.clear()
    }
    for (raw in md.lines()) {
        val line = raw.trimEnd()
        when {
            line.startsWith("## ") -> {
                close()
                version = line.removePrefix("## ").trim().substringBefore(' ')
            }
            version == null -> Unit
            line.startsWith("- ") -> items += line.removePrefix("- ").trim()
            line.isNotBlank() && items.isNotEmpty() -> items[items.lastIndex] = items.last() + " " + line.trim()
        }
    }
    close()
    return out
}

/** The section for [installed] (a build after a release counts as that release's next one: its own section if listed). */
fun sectionFor(sections: List<ChangelogSection>, installed: String): ChangelogSection? {
    val base = versionOrder(installed).take(3)
    return sections.firstOrNull { versionOrder(it.version).take(3) == base }
}

/**
 * Whether to show what is new: the first time a newer version opens after an update. A fresh
 * install ([lastSeen] null) shows nothing (its setup guide welcomes), nor does an older one.
 */
fun showWhatsNew(lastSeen: String?, installed: String): Boolean {
    if (lastSeen == null) return false
    val now = versionOrder(installed).take(3)
    val before = versionOrder(lastSeen).take(3)
    for (i in now.indices) if (now[i] != before[i]) return now[i] > before[i]
    return false
}
