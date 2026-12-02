// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import app.cardroid.core.side.Pointer
import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.TouchKind
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class AndroidAutoMapTest {
    // As `dumpsys display` lists Android Auto's rail (synthetic ids).
    private val dump = """
        DisplayDeviceInfo{"GhFacetBar": uniqueId="virtual:com.google.android.projection.gearhead,10001,GhFacetBar,42", 80 x 720, modeId 7, renderFrameRate 60.0}
        DisplayDeviceInfo{"com.google.android.apps.maps/abc": uniqueId="virtual:com.google.android.apps.maps,10002,com.google.android.apps.maps/abc,43", 1190 x 700, modeId 8}
    """.trimIndent()

    @Test
    fun android_autos_rail_is_read_from_the_display_list() {
        assertEquals(Rail(80, 720), androidAutoRailOf(dump))
        assertNull(androidAutoRailOf("DisplayDeviceInfo{\"Built-in Screen\": uniqueId=\"local:1\", 1080 x 2400}"))
    }

    @Test
    fun beside_a_rail_on_the_left_the_map_is_centred_top_to_bottom() {
        // Measured on a 1280x720 car: Maps' 1190x700 display at (80, 10), the rail on the left.
        assertEquals(80 to 10, androidAutoMapOrigin(1280, 720, 1190, 700, Rail(80, 720), Side.LEFT))
        // The rail on the right: the map takes the other end.
        assertEquals(10 to 10, androidAutoMapOrigin(1280, 720, 1190, 700, Rail(80, 720), Side.RIGHT))
    }

    @Test
    fun over_a_rail_at_the_bottom_the_map_keeps_a_gutter_on_its_other_sides() {
        // Narrowed to 781 pixels Android Auto puts its rail at the bottom (781x80) and Maps'
        // display is 761x630: a 10-pixel gutter left, right and on top.
        assertEquals(10 to 10, androidAutoMapOrigin(1280, 720, 761, 630, Rail(781, 80), Side.LEFT))
    }

    @Test
    fun a_touch_on_the_maps_window_lands_on_the_same_spot_of_android_autos_picture() {
        // The map in a 700x704 place on the driver's side (cut on the right), the rail on the left.
        val fit = fillFit(1190, 700, 700, 704, alignX = 0.0)
        val touch = SideMsg.Touch(
            timestampUs = 77,
            kind = TouchKind.PointerDown,
            actionIndex = 1,
            pointers = listOf(Pointer(0, 0, 0), Pointer(1, 350, 352)),
        )
        val out = androidAutoTouch(touch, fit, 80 to 10)
        // The place's corner is the map's corner; its middle is the map's (348, 350).
        assertEquals(
            SideMsg.Touch(77, TouchKind.PointerDown, 1, listOf(Pointer(0, 80, 10), Pointer(1, 80 + 348, 10 + 350))),
            out,
        )
    }

    @Test
    fun at_full_width_the_keyboard_sits_where_android_auto_has_it() {
        // The whole map (1190x700) on show: the keyboard (1190x300) at its own size on the map's bottom.
        val k = keyboardPlace(1190, 300, View(0.0, 0.0, 1190.0, 700.0))
        assertEquals(KeyboardPlace(0.0, 400.0, 1.0, 1190, 300), k)
        // A key there is the same spot as the map's own touch would be: (600, 500) of the map.
        assertEquals(600 to 100, k.toKeyboard(600.0, 500.0))
        assertEquals(80 + 600 to 10 + 400 + 100, androidAutoKeyboardSpot(k.toKeyboard(600.0, 500.0), 80 to 10, 1190, 700, 1190, 300))
    }

    @Test
    fun in_a_narrow_window_the_keyboard_shrinks_to_its_width() {
        // The split shows the map's left 630 columns: the keyboard shrinks to them, at the bottom.
        val k = keyboardPlace(1190, 300, View(0.0, 0.0, 630.0, 700.0))
        assertEquals(630.0 / 1190, k.scale, 1e-9)
        assertEquals(0.0, k.left, 1e-9)
        assertEquals(700 - 300 * 630.0 / 1190, k.top, 1e-9)
        assertTrue(k.contains(315.0, 620.0))
        assertFalse(k.contains(315.0, 500.0))
        assertFalse(k.contains(700.0, 620.0))
        // A touch on the drawn "p" goes to the "p" of Android Auto's keyboard.
        val (kx, ky) = k.toKeyboard(315.0, 620.0)
        assertEquals(595, kx)
        assertEquals(149, ky)
        assertEquals(80 + 595 to 410 + 149, androidAutoKeyboardSpot(kx to ky, 80 to 10, 1190, 700, 1190, 300))
    }

    @Test
    fun a_keyboard_narrower_than_the_map_is_centred_across_it() {
        // 880 wide under a 1080-wide map: centred, as Android Auto shows it.
        val k = keyboardPlace(880, 300, View(0.0, 0.0, 1080.0, 630.0))
        assertEquals(KeyboardPlace(100.0, 330.0, 1.0, 880, 300), k)
        assertEquals(10 + 100 + 5 to 10 + 330 + 7, androidAutoKeyboardSpot(5 to 7, 10 to 10, 1080, 630, 880, 300))
    }

    @Test
    fun a_narrow_window_asks_for_a_map_of_its_own_shape() {
        // A 700x704 window: Android Auto, narrowed, puts its rail at the bottom and gives Maps
        // the height left (720 - 80 - 10 = 630); 626 columns keep the window's shape, plus the
        // two 10-pixel gutters.
        assertEquals(SideMsg.AndroidAutoView(0, 0, 646, 720), androidAutoViewFor(700, 704, 1280, 720, Side.LEFT, dashboard = false, railH = 80, gutter = 10))
        assertEquals(SideMsg.AndroidAutoView(634, 0, 1280, 720), androidAutoViewFor(700, 704, 1280, 720, Side.RIGHT, dashboard = false, railH = 80, gutter = 10))
    }

    @Test
    fun at_800x480_a_split_half_asks_for_a_map_of_its_shape() {
        // 800x480: Android Auto's rail lies at the bottom (85), its map takes the 395 rows above
        // it with no gutter (measured narrowed to 620: a 620x395 map). A 396x395 half: 396 wide.
        assertEquals(SideMsg.AndroidAutoView(0, 0, 396, 480), androidAutoViewFor(396, 395, 800, 480, Side.LEFT, dashboard = false, railH = 85))
        assertEquals(SideMsg.AndroidAutoView(404, 0, 800, 480), androidAutoViewFor(396, 395, 800, 480, Side.RIGHT, dashboard = false, railH = 85))
        // The floating window (266x197): a map of its shape, 533 wide.
        assertEquals(SideMsg.AndroidAutoView(0, 0, 533, 480), androidAutoViewFor(266, 197, 800, 480, Side.LEFT, dashboard = false, railH = 85))
    }

    @Test
    fun a_window_whose_map_would_be_as_wide_as_the_screen_covers_nothing() {
        // 630 rows at 2:1 and the gutters take the whole width: nothing to narrow.
        assertEquals(SideMsg.AndroidAutoView(0, 0, 1280, 720), androidAutoViewFor(1200, 600, 1280, 720, Side.LEFT, dashboard = false, railH = 80, gutter = 10))
    }

    @Test
    fun with_android_autos_dashboard_on_nothing_is_narrowed() {
        // Narrowed with its dashboard, Android Auto gave the map only the start of a gesture (a
        // tap showed its press and did nothing): the wide layout, cut in the window, works.
        assertEquals(SideMsg.AndroidAutoView(0, 0, 1280, 720), androidAutoViewFor(700, 704, 1280, 720, Side.LEFT, dashboard = true, railH = 80, gutter = 10))
    }
}

