// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.sites

/**
 * What plays a service: the car browser (Android's WebView), or Chrome's engine in a tab inside
 * the shell, for players that need protected video decoding (WebView offers only Widevine's
 * basic level, SW_SECURE_CRYPTO).
 */
enum class Engine { WEBVIEW, CHROME_TAB }

/**
 * What a real phone showed for the site: it plays; it points to its app; untested; or its
 * licence server refuses a phone's Widevine behind a browser (not offered: it cannot play).
 */
enum class Seen { PLAYS, APP_ONLY, UNTESTED, REFUSED }

/**
 * A streaming service: its site (opened in the app's own car browser), what a real phone showed, its Android app's
 * [packages] (an installed one makes an account likely) and the countries it serves
 * ([regions], ISO codes; empty for everywhere).
 */
data class StreamingSite(
    val name: String,
    val url: String,
    val seen: Seen,
    val packages: List<String> = emptyList(),
    val regions: List<String> = emptyList(),
    val engine: Engine = Engine.WEBVIEW,
)

/**
 * Reads the tab-separated list (name, https address, seen, packages, countries, engine); `#`
 * starts a comment, `-` is no package and `*` every country.
 */
fun loadSites(text: String): List<StreamingSite> = text.lineSequence()
    .map { it.trim() }
    .filter { it.isNotEmpty() && !it.startsWith("#") }
    .map { line ->
        val f = line.split('\t')
        require(f.size == 6) { "a site needs six fields: $line" }
        require(f[1].startsWith("https://")) { "sites must be https: ${f[1]}" }
        fun list(field: String, none: String) = if (field == none) emptyList() else field.split(',').map { it.trim() }
        StreamingSite(f[0], f[1], Seen.valueOf(f[2]), list(f[3], "-"), list(f[4], "*"), Engine.valueOf(f[5]))
    }
    .toList()

/** The list shipped with the app. */
fun shippedSites(): List<StreamingSite> {
    val text = StreamingSite::class.java.getResourceAsStream("/streaming-sites.tsv")?.bufferedReader()?.use { it.readText() }
        ?: error("streaming-sites.tsv is missing")
    return loadSites(text)
}

/**
 * The services for this phone: those whose app is [installed] first (an account is likely,
 * whatever its country), then those of [country], then the worldwide ones, each group in the
 * list's order. Services of other countries are left out: their sites refuse foreign users.
 */
fun rankSites(sites: List<StreamingSite>, installed: Set<String>, country: String): List<StreamingSite> {
    val c = country.uppercase()
    val (mine, rest) = sites.filter { it.seen != Seen.REFUSED }.partition { site -> site.packages.any { it in installed } }
    val local = rest.filter { c in it.regions }
    val world = rest.filter { it.regions.isEmpty() }
    return mine + local + world
}

/**
 * The user agent Chrome's own "Desktop site" sends, with the WebView's Chrome version: what
 * any browser offers, nothing beyond it.
 */
fun desktopUserAgent(webViewUa: String): String {
    val version = Regex("Chrome/([0-9.]+)").find(webViewUa)?.groupValues?.get(1) ?: "131.0.0.0"
    return "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/$version Safari/537.36"
}

/** Web pages stay in the car browser; links that would hand the page to an app are dropped. */
fun keepsInside(url: String): Boolean {
    val scheme = url.substringBefore(':', "").lowercase()
    return scheme == "https" || scheme == "http"
}

/**
 * The phone user agent Chrome sends, from the WebView's: without WebView's "wv" mark and its
 * "Version/4.0" token, so sites that serve only browsers they know work in the car browser.
 */
fun chromeUserAgent(webViewUa: String): String =
    webViewUa.replace("; wv)", ")").replace(Regex("Version/[0-9.]+ "), "")
