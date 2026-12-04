// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.update

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

class ChangelogTest {
    private val md = """
        # Changelog

        What changed in each version.

        ## 0.1.3

        - **Updates from GitHub.** Car Droid looks for its newer releases
          and offers them.
        - **Split sizes.** Tap the grip.

        ## 0.1.2

        - Android 17 too.
    """.trimIndent()

    @Test
    fun versions_and_their_items_are_read_with_wrapped_lines_joined() {
        val s = changelogSections(md)
        assertEquals(listOf("0.1.3", "0.1.2"), s.map { it.version })
        assertEquals(
            listOf("**Updates from GitHub.** Car Droid looks for its newer releases and offers them.", "**Split sizes.** Tap the grip."),
            s[0].items,
        )
        assertEquals(listOf("Android 17 too."), s[1].items)
    }

    @Test
    fun the_installed_version_finds_its_section() {
        val s = changelogSections(md)
        assertEquals("0.1.3", sectionFor(s, "0.1.3")?.version)
        // A build after 0.1.3 shows 0.1.3's notes (its own are written at release time).
        assertEquals("0.1.3", sectionFor(s, "0.1.3-4-gabc1234-dirty")?.version)
        assertNull(sectionFor(s, "0.1.4"))
    }

    @Test
    fun what_is_new_shows_once_after_an_update_never_on_a_fresh_install() {
        assertEquals(true, showWhatsNew("0.1.2", "0.1.3"))
        assertEquals(false, showWhatsNew("0.1.3", "0.1.3"))
        assertEquals(false, showWhatsNew(null, "0.1.3"))
        assertEquals(false, showWhatsNew("0.1.3", "0.1.2"))
        // Builds of the same version: nothing new to tell.
        assertEquals(false, showWhatsNew("0.1.3", "0.1.3-2-gabc1234"))
    }
}
