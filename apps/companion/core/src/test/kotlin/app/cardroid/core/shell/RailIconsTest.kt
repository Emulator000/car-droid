// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

class RailIconsTest {
    private fun line(size: Int, vararg runs: IntRange) = BooleanArray(size) { i -> runs.any { i in it } }

    @Test
    fun every_icon_along_the_rail_is_a_long_bright_run() {
        // As on an 800x480 rail with Car Droid as Android Auto's navigation app: the layout
        // button and the microphone (short), then Spotify, the phone and Maps (icons of ~56).
        val bright = line(800, 30..60, 105..130, 336..392, 409..465, 2..2, 481..537)
        assertEquals(listOf(364, 437, 509), iconRuns(bright).map { (it.first + it.last) / 2 })
        // A dark gap of two pixels inside an icon does not split it.
        assertEquals(listOf(30..80), iconRuns(line(100, 30..50, 53..80)))
    }

    private val red = 0xFFE53935.toInt()
    private val green = 0xFF34A853.toInt()
    private val white = 0xFFFFFFFF.toInt()
    private val dark = 0xFF202124.toInt()

    /** A picture of [size] whose left half is [left] and right half [right], on a dark frame. */
    private fun icon(size: Int, left: Int, right: Int): (Int, Int) -> Int = { x, y ->
        val edge = size / 8
        when {
            x < edge || y < edge || x >= size - edge || y >= size - edge -> dark
            x < size / 2 -> left
            else -> right
        }
    }

    @Test
    fun an_icons_grid_averages_its_cells() {
        val g = iconGrid(icon(48, red, green), 0, 0, 48, 4)
        assertEquals(16, g.size)
        // The middle cells: red on the left, green on the right.
        assertEquals(red, g[1 * 4 + 1])
        assertEquals(green, g[1 * 4 + 2])
    }

    @Test
    fun the_closest_icon_by_its_middle_is_chosen() {
        val maps = iconGrid(icon(48, red, green), 0, 0, 48, 12)
        // On the rail the same icon at another size, inside a lighter frame.
        val drawnMaps = iconGrid({ x, y -> if (x < 4 || y < 4 || x >= 52 || y >= 52) white else icon(48, red, green)(x - 4, y - 4) }, 0, 0, 56, 12)
        val spotify = iconGrid(icon(56, green, dark), 0, 0, 56, 12)
        val phone = iconGrid(icon(56, green, green), 0, 0, 56, 12)
        assertEquals(1, closestIcon(listOf(spotify, drawnMaps, phone), maps))
        // Nothing like it: none.
        assertNull(closestIcon(listOf(spotify, phone), maps))
    }
}
