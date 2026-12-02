// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class AndroidAutoLayoutTest {
    // The two lines of Android Auto's dump the launcher reads (synthetic ids, shortened), narrowed
    // to 652 with its dashboard on.
    private val narrow = """
        regionInfoMap: {ACTIVITY=RegionInfo{bounds=Rect(0, 0 - 652, 640), padding=Rect(10, 10 - 10, 0), roundedCorners=30, z=444}, IME=RegionInfo{bounds=Rect(0, 400 - 652, 640), padding=Rect(10, 0 - 10, 0), z=477}, MAP_IME=RegionInfo{bounds=Rect(0, 400 - 652, 640), padding=Rect(10, 0 - 10, 0), z=438}, RAIL=RegionInfo{bounds=Rect(0, 640 - 652, 720), padding=Rect(0, 0 - 0, 0), z=474}, DASHBOARD=RegionInfo{bounds=Rect(0, 444 - 652, 640), padding=Rect(10, 10 - 10, 0), z=441}, MAP=RegionInfo{bounds=Rect(0, 0 - 652, 640), padding=Rect(10, 10 - 10, 0), z=432}}
        Focusable windows: (com.google.android.projection.gearhead:GhFacetBar, Rect(0, 640 - 652, 720)) (com.google.android.projection.gearhead:Dashboard, Rect(0, 444 - 652, 640)) (GmmCarProjectionService, Rect(0, 0 - 652, 444))
    """.trimIndent()

    private val launcherOpen = """
        regionInfoMap: {MAP=RegionInfo{bounds=Rect(80, 0 - 1280, 720), padding=Rect(0, 10 - 10, 10), z=432}, MAP_IME=RegionInfo{bounds=Rect(80, 410 - 1280, 720), padding=Rect(0, 0 - 10, 10), z=438}, DASHBOARD=RegionInfo{bounds=Rect(850, 0 - 1280, 720), padding=Rect(10, 10 - 10, 10), z=441}}
        Focusable windows: (com.google.android.projection.gearhead:GhFacetBar, Rect(0, 0 - 80, 720)) (GhAppLauncherService, Rect(80, 0 - 860, 720)) (GmmCarProjectionService, Rect(860, 0 - 1280, 720))
    """.trimIndent()

    @Test
    fun the_map_and_the_keyboard_sit_where_android_auto_says() {
        val l = parseAndroidAutoLayout(narrow)!!
        // The map's region less its padding: the navigation app's display.
        assertEquals(Bounds(10, 10, 642, 640), l.map)
        // The keyboard over the map, in the map's own pixels.
        assertEquals(Bounds(0, 390, 632, 630), l.keyboardOnMap)
    }

    @Test
    fun the_dashboard_on_show_is_drawn_over_the_map() {
        val l = parseAndroidAutoLayout(narrow)!!
        // Its region less padding, in the map's pixels: what the window must show there.
        assertEquals(Bounds(0, 444, 632, 630), l.dashboardOnMap)
        assertFalse(l.mapCovered, "the dashboard belongs to the layout: drawn, not a cover")
    }

    @Test
    fun another_window_over_the_map_is_a_cover() {
        val l = parseAndroidAutoLayout(launcherOpen)!!
        assertEquals(Bounds(80, 10, 1270, 710), l.map)
        assertNull(l.dashboardOnMap)
        assertTrue(l.mapCovered, "Android Auto's launcher takes the touches over the map")
    }

    @Test
    fun a_dump_without_the_layout_gives_nothing() {
        assertNull(parseAndroidAutoLayout("CAR.WM : nothing here"))
    }

    // Android Auto's own split: the map's card beside its dashboard column (as on the car).
    private val split = """
        regionInfoMap: {MAP=RegionInfo{bounds=Rect(80, 0 - 1280, 720), padding=Rect(0, 10 - 10, 10), z=432}, DASHBOARD=RegionInfo{bounds=Rect(850, 0 - 1280, 720), padding=Rect(10, 10 - 10, 10), z=441}}
        Focusable windows: (com.google.android.projection.gearhead:GhFacetBar, Rect(0, 0 - 80, 720)) (GmmCarProjectionService, Rect(80, 0 - 860, 720)) (com.google.android.projection.gearhead:Dashboard, Rect(850, 0 - 1280, 720))
    """.trimIndent()

    @Test
    fun the_maps_card_is_where_the_map_takes_touches() {
        val l = parseAndroidAutoLayout(split)!!
        // Maps' window takes the touches from 80 to 850 (the dashboard starts there), rows 10 to
        // 710 of the map's display: its card, in the map's pixels.
        assertEquals(Bounds(0, 0, 770, 700), l.card)
        // Alone on the screen, the card is the whole map.
        val alone = parseAndroidAutoLayout(
            narrow.replace("(com.google.android.projection.gearhead:Dashboard, Rect(0, 444 - 652, 640)) ", "")
                .replace("Rect(0, 0 - 652, 444)", "Rect(0, 0 - 652, 640)"),
        )!!
        assertEquals(Bounds(0, 0, 632, 630), alone.card)
    }

    @Test
    fun the_keyboard_over_the_map_does_not_shorten_the_card() {
        val typing = split.replace(
            "(com.google.android.projection.gearhead:Dashboard, Rect(850, 0 - 1280, 720))",
            "(com.google.android.projection.gearhead:Dashboard, Rect(850, 0 - 1280, 720)) (com.google.android.projection.gearhead:TouchInputMethod, Rect(80, 410 - 860, 720))",
        )
        assertEquals(Bounds(0, 0, 770, 700), parseAndroidAutoLayout(typing)!!.card)
        // Nor does Maps' own window ending above the keyboard while one types.
        val shortened = split.replace("(GmmCarProjectionService, Rect(80, 0 - 860, 720))", "(GmmCarProjectionService, Rect(80, 0 - 860, 410))")
        assertEquals(Bounds(0, 0, 770, 700), parseAndroidAutoLayout(shortened)!!.card)
    }

    @Test
    fun the_rails_first_app_icon_is_its_first_tall_bright_run() {
        // Down Android Auto's rail: the clock (short), a badge (short), then the app icons (68
        // tall, 68 apart), then the microphone and the launcher (short).
        val column = BooleanArray(720)
        fun bright(from: Int, to: Int) { for (i in from until to) column[i] = true }
        bright(20, 40); bright(130, 160); bright(226, 290); bright(294, 358); bright(590, 620); bright(660, 690)
        assertEquals(257, firstIconCenter(column))
        // A run broken by a dark pixel or two is still one icon.
        column[240] = false
        assertEquals(257, firstIconCenter(column))
        assertNull(firstIconCenter(BooleanArray(720)))
    }

    @Test
    fun the_rail_is_part_of_the_layout() {
        assertEquals(Bounds(0, 0, 80, 720), parseAndroidAutoLayout(split.replace("regionInfoMap: {", "regionInfoMap: {RAIL=RegionInfo{bounds=Rect(0, 0 - 80, 720), padding=Rect(0, 0 - 0, 0), z=474}, "))!!.rail)
    }

    @Test
    fun the_rail_is_read_without_a_map_on_show() {
        // Android Auto showing another app (no MAP region): its rail still says where it lies.
        val other = "    regionInfoMap: {ACTIVITY=RegionInfo{bounds=Rect(0, 0 - 800, 395), padding=Rect(0, 0 - 0, 0), z=450}, RAIL=RegionInfo{bounds=Rect(0, 395 - 800, 480), padding=Rect(0, 0 - 0, 0), z=474}}"
        assertEquals(Bounds(0, 395, 800, 480), androidAutoRailIn(other))
        assertEquals(Bounds(0, 640, 652, 720), androidAutoRailIn(narrow))
        assertNull(androidAutoRailIn("nothing here"))
    }

    @Test
    fun the_rails_layout_button_is_its_far_end() {
        val column = BooleanArray(720)
        fun bright(from: Int, to: Int) { for (i in from until to) column[i] = true }
        bright(20, 40); bright(226, 290); bright(590, 620); bright(660, 690)
        // Upright, it is the last control at the bottom; lying, the first one on the left.
        assertEquals(675, layoutButtonCenter(column, upright = true))
        assertEquals(29, layoutButtonCenter(column, upright = false))
    }
}

