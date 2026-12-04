// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.update

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long

/** The project whose GitHub releases the app updates itself from. */
const val RELEASES_REPO = "Emulator000/car-droid"

/** At most this often the app asks GitHub for its latest release. */
const val CHECK_EVERY_MS = 12 * 60 * 60_000L

/** The phone app in a release, as the release's release.json lists it. */
data class AppRelease(val version: String, val apk: String, val size: Long, val sha256: String)

/** A release on GitHub: its tag and its files by name (their download addresses). */
data class GitHubRelease(val tag: String, val assets: Map<String, String>)

private val json = Json { ignoreUnknownKeys = true }

/** GitHub's answer for the latest release (`/repos/<repo>/releases/latest`), or null. */
fun gitHubReleaseOf(body: String): GitHubRelease? = runCatching {
    val root = json.parseToJsonElement(body).jsonObject
    val assets = root["assets"]!!.jsonArray.map { it.jsonObject }.associate {
        it["name"]!!.jsonPrimitive.content to it["browser_download_url"]!!.jsonPrimitive.content
    }
    GitHubRelease(root["tag_name"]!!.jsonPrimitive.content, assets)
}.getOrNull()

/** The app's APK in a release's release.json (the list the website reads), or null. */
fun appReleaseOf(releaseJson: String): AppRelease? = runCatching {
    val root = json.parseToJsonElement(releaseJson).jsonObject
    val file = root["files"]!!.jsonArray.map { it.jsonObject }.first(::isApk)
    AppRelease(
        version = root["version"]!!.jsonPrimitive.content,
        apk = file["name"]!!.jsonPrimitive.content,
        size = file["size"]!!.jsonPrimitive.long,
        sha256 = file["sha256"]!!.jsonPrimitive.content.lowercase(),
    )
}.getOrNull()

private fun isApk(f: JsonObject) =
    f["kind"]?.jsonPrimitive?.content == "app" && f["name"]?.jsonPrimitive?.content?.endsWith(".apk") == true

/**
 * A version's numbers for ordering: "v0.1.3" and "0.1.3" are 0.1.3.0; a build after a release,
 * "0.1.2-2-g7490f1d-dirty" (git describe), is 0.1.2.2, newer than 0.1.2 and older than 0.1.3.
 */
fun versionOrder(version: String): List<Int> {
    val v = version.trim().removePrefix("v")
    val main = v.substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
    val after = v.substringAfter('-', "").substringBefore('-').toIntOrNull() ?: 0
    return (main + List(maxOf(0, 3 - main.size)) { 0 }).take(3) + after
}

/** Whether the release [release] is newer than the installed [installed]. */
fun isNewer(release: String, installed: String): Boolean {
    val a = versionOrder(release)
    val b = versionOrder(installed)
    for (i in a.indices) if (a[i] != b[i]) return a[i] > b[i]
    return false
}

/** Whether it is time to ask GitHub again (a clock set back counts as time). */
fun checkDue(lastCheckMs: Long, nowMs: Long): Boolean = nowMs < lastCheckMs || nowMs - lastCheckMs >= CHECK_EVERY_MS
