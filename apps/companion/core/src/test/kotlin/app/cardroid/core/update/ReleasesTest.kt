// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.update

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

class ReleasesTest {
    @Test
    fun the_app_is_read_from_a_release_json() {
        val body = """{"version":"v0.1.3","date":"2026-12-04","repo":"Emulator000/car-droid","apkCertSha256":"48d9",
            "files":[
              {"name":"cardroid-flasher-v0.1.3-linux-x86_64.tar.gz","kind":"flasher","os":"linux","arch":"x86_64","size":1,"sha256":"aa"},
              {"name":"cardroid-v0.1.3.apk","kind":"app","os":"android","arch":"universal","size":14418312,"sha256":"ABCDEF"}]}"""
        assertEquals(AppRelease("v0.1.3", "cardroid-v0.1.3.apk", 14418312, "abcdef"), appReleaseOf(body))
        // No APK, or not JSON: nothing.
        assertNull(appReleaseOf("""{"version":"v0.1.3","files":[]}"""))
        assertNull(appReleaseOf("<html>"))
    }

    @Test
    fun releases_are_plain_downloads_not_api_answers() {
        assertEquals("https://github.com/Emulator000/car-droid/releases/latest/download/release.json", latestReleaseJsonUrl())
        val apk = "https://github.com/Emulator000/car-droid/releases/download/v0.1.4/cardroid-v0.1.4.apk"
        assertEquals(apk, releaseFileUrl("v0.1.4", "cardroid-v0.1.4.apk"))
        assertEquals(apk, releaseFileUrl("0.1.4", "cardroid-v0.1.4.apk"))
    }

    @Test
    fun versions_order_as_releases_and_the_builds_between_them() {
        assertEquals(true, isNewer("v0.1.3", "0.1.2"))
        assertEquals(false, isNewer("v0.1.2", "0.1.2"))
        assertEquals(false, isNewer("v0.1.2", "0.1.3"))
        // A build after 0.1.2 (git describe) is newer than 0.1.2, older than 0.1.3.
        assertEquals(false, isNewer("v0.1.2", "0.1.2-2-g7490f1d-dirty"))
        assertEquals(true, isNewer("v0.1.3", "0.1.2-2-g7490f1d-dirty"))
        assertEquals(true, isNewer("v0.2.0", "0.1.9"))
        assertEquals(true, isNewer("v1.0", "0.9.9"))
        assertEquals(listOf(0, 1, 2, 2), versionOrder("0.1.2-2-g7490f1d-dirty"))
    }

    @Test
    fun github_is_asked_when_the_app_opens_every_quarter_of_an_hour_at_most() {
        assertEquals(15 * 60_000L, CHECK_EVERY_MS)
        val now = 100 * CHECK_EVERY_MS
        assertEquals(true, checkDue(0, now))
        assertEquals(false, checkDue(now - CHECK_EVERY_MS / 2, now))
        assertEquals(true, checkDue(now - CHECK_EVERY_MS, now))
        // A clock set back.
        assertEquals(true, checkDue(now + 1_000, now))
    }
}
