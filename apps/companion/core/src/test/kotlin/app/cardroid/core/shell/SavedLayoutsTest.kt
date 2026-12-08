// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

class SavedLayoutsTest {
    private val maps = SavedLayout("com.example.maps", "com.example.video", 0.4f)
    private val music = SavedLayout("com.example.maps", "com.example.music", 0.66f)

    @Test
    fun a_new_layout_goes_first_and_the_same_apps_saved_again_take_the_new_size() {
        val two = withLayout(listOf(maps), music)
        assertEquals(listOf(music, maps), two)
        val resized = withLayout(two, maps.copy(share = 0.5f))
        assertEquals(listOf(maps.copy(share = 0.5f), music), resized)
        // The same apps on the other sides are another layout.
        val swapped = SavedLayout(maps.other, maps.driver, 0.6f)
        assertEquals(3, withLayout(resized, swapped).size)
    }

    @Test
    fun beyond_the_most_kept_the_oldest_goes() {
        val many = (1..MAX_LAYOUTS).map { SavedLayout("a$it", "b$it", 0.5f) }.reversed()
        val more = withLayout(many, maps)
        assertEquals(MAX_LAYOUTS, more.size)
        assertEquals(maps, more.first())
        assertEquals(false, more.any { it.driver == "a1" })
    }

    @Test
    fun a_layout_on_screen_is_offered_only_when_not_saved_at_that_size() {
        assertEquals(true, isSaved(listOf(maps), maps.copy(share = 0.403f)))
        assertEquals(false, isSaved(listOf(maps), maps.copy(share = 0.5f)))
        assertEquals(false, isSaved(emptyList(), maps))
    }

    @Test
    fun removing_and_the_start_layout() {
        val both = listOf(maps, music)
        assertEquals(listOf(music), withoutLayout(both, maps.id))
        assertEquals(maps, startLayout(both, maps.id))
        // Removed, it no longer opens at start: the launcher does.
        assertNull(startLayout(withoutLayout(both, maps.id), maps.id))
        assertNull(startLayout(both, null))
    }

    @Test
    fun stored_and_read_back_skipping_what_cannot_be_read() {
        val both = listOf(maps, SavedLayout("carscreen:com.example.maps", "site:Example", 0.34f))
        assertEquals(both, decodeLayouts(encodeLayouts(both)))
        assertEquals(listOf(maps), decodeLayouts(encodeLayouts(listOf(maps)) + "\nbroken\nx\tx\t0.5\ny\tz\t7"))
        assertEquals(emptyList<SavedLayout>(), decodeLayouts(null))
        assertEquals(emptyList<SavedLayout>(), decodeLayouts(""))
    }

    @Test
    fun the_shares_read_left_to_right_as_the_car_shows_them() {
        assertEquals(40 to 60, maps.percents(driverLeft = true))
        assertEquals(60 to 40, maps.percents(driverLeft = false))
    }
}
