// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class MirrorFitTest {
    @Test
    fun a_place_as_big_as_the_picture_shows_it_whole() {
        // Android Auto's map (1190x700) in the whole app area (1184x704): practically 1:1.
        val f = fillFit(1190, 700, 1184, 704)
        assertEquals(1190, f.srcW)
        assertEquals(700, f.srcH)
        // A touch in the middle of the place lands in the middle of the picture.
        assertEquals(595 to 350, f.toSource(592, 352))
    }

    @Test
    fun a_narrow_place_shows_the_middle_at_full_size() {
        // The driver's side of a split (470x704): the map's middle, not a shrunken map.
        val f = fillFit(1190, 700, 470, 704)
        assertEquals(704 / 700.0, f.scale, 1e-9)
        // 467 of the map's 1190 columns show, from column 361.3.
        assertEquals((1190 - 470 / (704 / 700.0)) / 2, f.left, 1e-6)
        assertEquals(0.0, f.top, 1e-9)
        // The shown part is centred: its middle is the map's middle.
        assertEquals(595 to 350, f.toSource(235, 352))
        // Touches at the place's edges stay inside the picture.
        val (x0, _) = f.toSource(0, 0)
        val (x1, _) = f.toSource(469, 703)
        assertEquals(true, x0 >= 0 && x1 < 1190)
    }

    @Test
    fun a_narrow_place_keeps_the_drivers_side_of_the_map() {
        // Android Auto puts its turn card on the driver's side: the cut falls on the other side.
        val left = fillFit(1190, 700, 700, 704, alignX = 0.0)
        assertEquals(0.0, left.left, 1e-9)
        assertEquals(0 to 0, left.toSource(0, 0))
        val right = fillFit(1190, 700, 700, 704, alignX = 1.0)
        assertEquals(1190 - 700 / (704 / 700.0), right.left, 1e-6)
        assertEquals(1189, right.toSource(699, 0).first)
        // The crop's right edge is the picture's right edge.
        assertEquals(1f, right.crop()[2], 1e-6f)
    }

    @Test
    fun a_fit_of_part_of_the_picture_keeps_the_whole_pictures_pixels() {
        // The map's card (770x700 from its left edge) in a 776x704 place: touches and the crop
        // still speak of the whole 1190x700 picture.
        val f = fillFit(770, 700, 776, 704, alignX = 0.0).within(Bounds(0, 0, 770, 700), 1190, 700)
        assertEquals(1190, f.srcW)
        assertEquals(0, f.toSource(0, 0).first)
        assertTrue(f.crop()[2] < 770f / 1190 + 1e-3f, "the crop ends at the card")
        // A card further in (from column 300) moves the touches with it.
        val g = fillFit(770, 700, 776, 704, alignX = 0.0).within(Bounds(300, 0, 1070, 700), 1190, 700)
        assertEquals(300, g.toSource(0, 0).first)
    }
}

