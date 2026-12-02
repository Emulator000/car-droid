// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.auto

import app.cardroid.core.display.DisplaySpec
import app.cardroid.core.shell.Bounds
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class AutoAreaTest {
    private val radio800 = AutoSurface(800, 480, 170, Bounds(96, 0, 800, 480))

    @Test
    fun the_stable_area_is_the_content() {
        assertEquals(Bounds(96, 0, 800, 480), contentOf(radio800))
    }

    @Test
    fun the_action_strips_row_at_the_top_is_used_too() {
        // The stable area leaves out a whole row for Android Auto's action strip, which holds
        // one small round button at the right; Car Droid draws under it instead.
        val railBelow = AutoSurface(800, 395, 170, Bounds(0, 88, 800, 395))
        assertEquals(Bounds(0, 0, 800, 395), contentOf(railBelow))
    }

    @Test
    fun no_stable_area_means_the_whole_surface() {
        assertEquals(Bounds(0, 0, 800, 480), contentOf(radio800.copy(stable = null)))
    }

    @Test
    fun the_display_keeps_400_dp_on_its_short_side() {
        // Inside Android Auto the area is smaller than the key's whole screen: 400 dp on its short
        // side (not the key's 600) makes the text bigger than on the key.
        // 704x480 at the car's 170 dpi would be 282 dp tall: lowered so 480 px make 400 dp.
        assertEquals(DisplaySpec(704, 480, 170), displayOf(radio800))
        // Android Auto's map area above a rail at the bottom, 383 px tall: 153 dpi (a key's 128 there).
        assertEquals(DisplaySpec(776, 383, 153), displayOf(AutoSurface(800, 395, 170, Bounds(12, 88, 788, 383))))
    }

    @Test
    fun a_new_surface_creates_the_display() {
        assertEquals(SurfaceStep.Create, stepFor(null, radio800))
    }

    @Test
    fun a_surface_of_the_same_size_is_attached_again() {
        assertEquals(SurfaceStep.Attach, stepFor(radio800, radio800.copy()))
    }

    @Test
    fun a_surface_of_another_size_rebuilds() {
        assertEquals(SurfaceStep.Rebuild, stepFor(radio800, AutoSurface(1280, 720, 160, null)))
        assertEquals(SurfaceStep.Rebuild, stepFor(radio800, radio800.copy(stable = Bounds(0, 0, 800, 400))))
    }
}
