// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.sites

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.assertThrows

class StreamingSitesTest {
    @Test
    fun shipped_list_loads_and_is_https_only() {
        val sites = shippedSites()
        assertTrue(sites.size >= 7, "the shipped services")
        assertTrue(sites.all { it.url.startsWith("https://") })
        val now = sites.single { it.name == "NOW" }
        assertEquals(StreamingSite("NOW", "https://www.nowtv.it/", Seen.PLAYS, listOf("com.nowtv.it"), listOf("IT"), Engine.CHROME_TAB), now)
        // Netflix's licence server refuses a phone's Widevine behind a browser (500.-117 on the car).
        assertEquals(Seen.REFUSED, sites.single { it.name == "Netflix" }.seen)
        assertEquals(listOf("com.netflix.mediaclient"), sites.single { it.name == "Netflix" }.packages)
        assertTrue(sites.size >= 30, "services from many countries")
        assertEquals(sites.size, sites.map { it.name }.toSet().size, "each service once")
        assertThrows<IllegalArgumentException> { loadSites("Bad\thttp://example.org/\tUNTESTED\t-\t*\tWEBVIEW") }
        // Comments and blank lines are skipped; "-" means no app, "*" every country.
        val one = loadSites("# a comment\n\nX\thttps://x.example/\tUNTESTED\t-\t*\tWEBVIEW\n").single()
        assertEquals(emptyList<String>(), one.packages)
        assertEquals(emptyList<String>(), one.regions)
        assertEquals(Engine.WEBVIEW, one.engine)
    }

    @Test
    fun services_with_their_app_installed_come_first_then_the_country_then_the_world() {
        fun site(name: String, pkg: String?, vararg regions: String) =
            StreamingSite(name, "https://$name.example/", Seen.UNTESTED, listOfNotNull(pkg), regions.toList())
        val list = listOf(
            site("world", null),
            site("us-only", null, "US"),
            site("italy", null, "IT"),
            site("installed-world", "a.b"),
            site("installed-us", "c.d", "US"),
        )
        val refused = StreamingSite("refused", "https://refused.example/", Seen.REFUSED, listOf("a.b"))
        val ranked = rankSites(list + refused, installed = setOf("a.b", "c.d"), country = "it")
        // An installed app means an account is likely, wherever the service is from; services that
        // refuse playback on the car are not offered.
        assertEquals(listOf("installed-world", "installed-us", "italy", "world"), ranked.map { it.name })
    }

    @Test
    fun desktop_agent_matches_chromes_desktop_site() {
        val webView = "Mozilla/5.0 (Linux; Android 15; Pixel 9 Build/AP4A; wv) AppleWebKit/537.36 (KHTML, like Gecko) " +
            "Version/4.0 Chrome/131.0.6778.39 Mobile Safari/537.36"
        assertEquals(
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.6778.39 Safari/537.36",
            desktopUserAgent(webView),
        )
    }

    @Test
    fun the_phone_agent_is_chromes_for_compatibility() {
        val webView = "Mozilla/5.0 (Linux; Android 15; Pixel 9 Build/AP4A; wv) AppleWebKit/537.36 (KHTML, like Gecko) " +
            "Version/4.0 Chrome/131.0.6778.39 Mobile Safari/537.36"
        assertEquals(
            "Mozilla/5.0 (Linux; Android 15; Pixel 9 Build/AP4A) AppleWebKit/537.36 (KHTML, like Gecko) " +
                "Chrome/131.0.6778.39 Mobile Safari/537.36",
            chromeUserAgent(webView),
        )
        // Already Chrome's: unchanged.
        assertEquals(chromeUserAgent(webView), chromeUserAgent(chromeUserAgent(webView)))
    }

    @Test
    fun app_links_stay_inside_the_browser() {
        assertTrue(keepsInside("https://www.netflix.com/browse"))
        assertTrue(keepsInside("http://example.org/"))
        assertFalse(keepsInside("intent://www.netflix.com/#Intent;scheme=https;package=com.netflix.mediaclient;end"))
        assertFalse(keepsInside("market://details?id=com.netflix.mediaclient"))
        assertFalse(keepsInside("nflx://www.netflix.com/browse"))
    }
}
