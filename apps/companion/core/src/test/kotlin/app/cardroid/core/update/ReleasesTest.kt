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
    fun the_latest_release_is_read_from_github() {
        val body = """{"tag_name":"v0.1.3","name":"Car Droid 0.1.3","assets":[
            {"name":"release.json","browser_download_url":"https://github.com/x/releases/download/v0.1.3/release.json"},
            {"name":"cardroid-v0.1.3.apk","browser_download_url":"https://github.com/x/releases/download/v0.1.3/cardroid-v0.1.3.apk"}]}"""
        val r = gitHubReleaseOf(body)!!
        assertEquals("v0.1.3", r.tag)
        assertEquals("https://github.com/x/releases/download/v0.1.3/release.json", r.assets["release.json"])
        assertNull(gitHubReleaseOf("""{"message":"Not Found"}"""))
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
    fun github_is_asked_twice_a_day_at_most() {
        val now = 100 * CHECK_EVERY_MS
        assertEquals(true, checkDue(0, now))
        assertEquals(false, checkDue(now - CHECK_EVERY_MS / 2, now))
        assertEquals(true, checkDue(now - CHECK_EVERY_MS, now))
        // A clock set back.
        assertEquals(true, checkDue(now + 1_000, now))
    }
}
