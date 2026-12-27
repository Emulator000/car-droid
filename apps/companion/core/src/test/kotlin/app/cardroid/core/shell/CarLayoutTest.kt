// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import app.cardroid.core.side.Pointer
import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.TouchKind
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

class CarLayoutTest {
    /** A 1280x720 car at 160 dpi, so 1 dp is 1 px (rail 88, gap 8). */
    private val left = Geometry(1280, 720, 160, Side.LEFT)
    private val right = left.copy(side = Side.RIGHT)

    private fun boxOf(layers: List<Layer>, target: Target) = layers.single { it.target == target }.box

    @Test
    fun the_rail_sits_on_the_drivers_side() {
        assertEquals(88, left.railPx)
        // Apps get the whole area beside the rail, as in Android Auto: no margins round them.
        assertEquals(Box(88, 0, 1280, 720), left.appArea)
        assertEquals(Box(0, 0, 1192, 720), right.appArea)
        assertEquals(Box(0, 0, 88, 720), left.rail)
        assertEquals(Box(1192, 0, 1280, 720), right.rail)
        // The shell is always the full car screen, below everything else.
        assertEquals(Layer(Target.Shell, Box(0, 0, 1280, 720)), layers(left, Area.Launcher).single())
    }

    @Test
    fun the_choice_shows_over_open_apps() {
        // The choice between Android Auto and Car Droid is the shell's: apps still open from the
        // last drive covered it and took its taps. They come back once the driver chooses.
        val split = Area.Split(driver = 1, other = 2, share = 0.4f)
        assertEquals(listOf(Layer(Target.Shell, Box(0, 0, 1280, 720))), layers(left, split, splitArrows = true, chooser = true))
        assertEquals(Layer(Target.Shell, Box(0, 0, 1280, 720)), layers(left, Area.Fullscreen(1), chooser = true).single())
        assertEquals(layers(left, split), layers(left, split, chooser = false))
    }

    @Test
    fun inside_android_auto_the_rail_is_narrower() {
        // Android Auto's bar shows the clock and the phone's status: the rail keeps only buttons.
        val inside = left.copy(railDp = COMPACT_RAIL_DP)
        assertEquals(64, inside.railPx)
        assertEquals(Box(64, 0, 1280, 720), inside.appArea)
        assertEquals(Box(0, 0, 64, 720), inside.rail)
    }

    @Test
    fun single_fills_the_app_area() {
        val l = layers(left, Area.Single(1))
        assertEquals(listOf(Target.Shell, Target.App(1)), l.map { it.target })
        assertEquals(Box(88, 0, 1280, 720), boxOf(l, Target.App(1)))
    }

    @Test
    fun split_puts_navigation_on_the_drivers_side() {
        // Only the gap between the two apps stays, as in Android Auto's own split.
        val l = layers(left, Area.Split(driver = 1, other = 2, share = 0.4f))
        assertEquals(Box(88, 0, 562, 720), boxOf(l, Target.App(1)))
        assertEquals(Box(570, 0, 1280, 720), boxOf(l, Target.App(2)))
        val r = layers(right, Area.Split(driver = 1, other = 2, share = 0.4f))
        assertEquals(Box(718, 0, 1192, 720), boxOf(r, Target.App(1)))
        assertEquals(Box(0, 0, 710, 720), boxOf(r, Target.App(2)))
    }

    @Test
    fun a_full_screen_split_covers_the_rails_place_too() {
        // 0.4 of the screen less the gap (1272) is 509: the driver's app from the very edge.
        val full = Area.Split(driver = 1, other = 2, share = 0.4f, fullscreen = true)
        val l = layers(left, full)
        assertEquals(Box(0, 0, 509, 720), boxOf(l, Target.App(1)))
        assertEquals(Box(517, 0, 1280, 720), boxOf(l, Target.App(2)))
        val r = layers(right, full)
        assertEquals(Box(771, 0, 1280, 720), boxOf(r, Target.App(1)))
        assertEquals(Box(0, 0, 763, 720), boxOf(r, Target.App(2)))
        // The rail at the bottom: the apps reach the screen's bottom edge.
        val bottom = Geometry(800, 480, 160, Side.LEFT, bottomRailPx = 80)
        assertEquals(480, boxOf(layers(bottom, full), Target.App(1)).bottom)
        // The divider follows a finger over the whole width.
        assertEquals(0.5f, splitShareAt(left.forArea(full), 640), 0.002f)
        assertEquals(left, left.forArea(full.copy(fullscreen = false)))
        assertEquals(true, full.isFullscreen)
        assertEquals(false, full.copy(fullscreen = false).isFullscreen)
        assertEquals(true, Area.Fullscreen(1).isFullscreen)
    }

    @Test
    fun the_split_divider_covers_the_gap_and_gives_the_share_a_finger_asks() {
        // The gap is 562..570; the divider reaches 24 dp over each app beside it.
        val l = layers(left, Area.Split(driver = 1, other = 2, share = 0.4f))
        assertEquals(Box(538, 0, 594, 720), boxOf(l, Target.Divider))
        // A finger in the gap keeps the share; dragged to the right, the driver's side grows.
        assertEquals(0.4f, splitShareAt(left, 566), 0.002f)
        assertEquals(0.5f, splitShareAt(left, 684), 0.002f)
        // Each app keeps 160 dp at least, however far the finger goes.
        assertEquals(160f / 1184, splitShareAt(left, 0), 0.001f)
        assertEquals(1 - 160f / 1184, splitShareAt(left, 5_000), 0.001f)
        // With the rail on the right the driver's side is the right one: dragged left, it grows.
        assertEquals(0.5f, splitShareAt(right, 596), 0.002f)
        assertEquals(1 - 160f / 1184, splitShareAt(right, 0), 0.001f)
    }

    @Test
    fun an_arrow_moves_the_divider_to_the_next_tenth_its_way() {
        // From navigation's two thirds: a tenth either way, then halves.
        assertEquals(0.6f, splitShareMoved(left, 0.66f, left = true), 0.001f)
        assertEquals(0.7f, splitShareMoved(left, 0.66f, left = false), 0.001f)
        assertEquals(0.5f, splitShareMoved(left, 0.6f, left = true), 0.001f)
        assertEquals(0.3f, splitShareMoved(left, 0.4f, left = true), 0.001f)
        // Each app keeps 160 dp: the last step stops there, and then the divider stays.
        assertEquals(160f / 1184, splitShareMoved(left, 0.2f, left = true), 0.001f)
        assertEquals(160f / 1184, splitShareMoved(left, 160f / 1184, left = true), 0.001f)
        assertEquals(1 - 160f / 1184, splitShareMoved(left, 0.8f, left = false), 0.001f)
        // With the rail on the right the driver's side is the right one: the left arrow grows it.
        assertEquals(0.5f, splitShareMoved(right, 0.4f, left = true), 0.001f)
        assertEquals(0.3f, splitShareMoved(right, 0.4f, left = false), 0.001f)
    }

    @Test
    fun the_split_arrows_sit_beside_the_grip_where_the_divider_can_go() {
        val split = Area.Split(driver = 1, other = 2, share = 0.4f)
        assertEquals(layers(left, split), layers(left, split, splitArrows = false))
        val l = layers(left, split, splitArrows = true)
        assertEquals(
            listOf(Target.Shell, Target.App(1), Target.App(2), Target.Divider, Target.SplitArrow(true), Target.SplitArrow(false)),
            l.map { it.target },
        )
        // Round buttons in the middle of the height, either side of the gap (562 to 570).
        assertEquals(Box(498, 332, 554, 388), boxOf(l, Target.SplitArrow(true)))
        assertEquals(Box(578, 332, 634, 388), boxOf(l, Target.SplitArrow(false)))
        // At the end of its way an arrow goes.
        val narrowest = layers(left, split.copy(share = 160f / 1184), splitArrows = true)
        assertEquals(listOf(Target.SplitArrow(false)), narrowest.map { it.target }.filterIsInstance<Target.SplitArrow>())
        // A tap on one reaches it, over the divider and the app under it.
        val tap = SideMsg.Touch(0, TouchKind.Down, 0, listOf(Pointer(0, 550, 360)))
        assertEquals(Routed(Target.SplitArrow(true), tap), TouchRouter().route(tap, l))
    }

    @Test
    fun a_paused_picture_keeps_taps_off_the_apps_under_it() {
        // Driving inside Android Auto: the car shows only the paused card, so the apps it hides
        // get no taps either; the card itself is the shell's.
        val l = layers(left, Area.Single(1))
        val tap = SideMsg.Touch(0, TouchKind.Down, 0, listOf(Pointer(0, 600, 300)))
        assertEquals(Target.App(1), TouchRouter().route(tap, touchable(l, paused = false))?.target)
        assertEquals(Routed(Target.Shell, tap), TouchRouter().route(tap, touchable(l, paused = true)))
    }

    @Test
    fun a_drag_on_the_divider_reaches_it_in_the_cars_coordinates() {
        val l = layers(left, Area.Split(driver = 1, other = 2, share = 0.4f))
        val router = TouchRouter()
        fun at(kind: TouchKind, x: Int) = SideMsg.Touch(0, kind, 0, listOf(Pointer(0, x, 300)))
        assertEquals(Routed(Target.Divider, at(TouchKind.Down, 560)), router.route(at(TouchKind.Down, 560), l))
        // The whole drag stays with the divider, wherever the finger goes.
        assertEquals(Routed(Target.Divider, at(TouchKind.Move, 900)), router.route(at(TouchKind.Move, 900), l))
        assertEquals(Routed(Target.Divider, at(TouchKind.Up, 900)), router.route(at(TouchKind.Up, 900), l))
    }

    @Test
    fun a_full_screen_app_with_a_floating_window_draws_it_and_its_handle_on_top() {
        val l = layers(left, Area.Fullscreen(1, floating = 2, x = 100, y = 300))
        assertEquals(listOf(Target.Shell, Target.App(1), Target.App(2), Target.Handle), l.map { it.target })
        assertEquals(Box(0, 0, 1280, 720), boxOf(l, Target.App(1)))
        assertEquals(true, smallWindow(Area.Fullscreen(1, floating = 2), 2))
        assertEquals(false, smallWindow(Area.Fullscreen(1, floating = 2), 1))
    }

    @Test
    fun the_floating_corners_go_from_the_drivers_side_to_the_other() {
        val c = floatingCorners(left)
        // The driver's side (left) at the bottom first: where a new floating window starts.
        assertEquals(floatingStart(left), c[0])
        assertEquals(c[0].first, c[1].first)
        assertEquals(c[2].first, c[3].first)
        assertEquals(true, c[2].first > c[0].first)
        assertEquals(c[1], nextFloatingCorner(left, c[0].first, c[0].second))
        assertEquals(c[0], nextFloatingCorner(left, c[3].first + 3, c[3].second - 2))
        // With the rail on the right the driver's side is the right one.
        assertEquals(true, floatingCorners(right)[0].first > floatingCorners(right)[2].first)
    }

    @Test
    fun floating_is_a_third_of_the_area_and_stays_inside() {
        val start = floatingStart(left)
        assertEquals(96 to 352, start)
        val l = layers(left, Area.Floating(base = 2, floating = 1, x = start.first, y = start.second))
        assertEquals(listOf(Target.Shell, Target.App(2), Target.App(1), Target.Handle), l.map { it.target })
        assertEquals(Box(88, 0, 1280, 720), boxOf(l, Target.App(2)))
        assertEquals(Box(96, 352, 493, 712), boxOf(l, Target.App(1)))
        // Its handle (24 dp) sits on top of it.
        assertEquals(Box(96, 320, 493, 352), boxOf(l, Target.Handle))
        // Dragged too far, it stops at the app area's edges (the handle included).
        assertEquals(883 to 32, clampFloating(left, 5_000, -5_000))
        assertEquals(88 to 360, clampFloating(left, 0, 5_000))
    }

    /** An 800x480 car at 170 dpi, where Android Auto's rail lies at the bottom, 85 px high. */
    private val radio800 = Geometry(800, 480, 170, Side.LEFT, bottomRailPx = 85)

    @Test
    fun a_rail_at_the_bottom_leaves_android_autos_map_shape_above_it() {
        assertEquals(true, radio800.railAtBottom)
        assertEquals(Box(0, 395, 800, 480), radio800.rail)
        // Exactly the 800x395 Android Auto gives its map: the map shows 1:1.
        assertEquals(Box(0, 0, 800, 395), radio800.appArea)
        assertEquals(Box(0, 0, 800, 395), boxOf(layers(radio800, Area.Single(1)), Target.App(1)))
        // The split halves it, with the gap (8 dp, 9 px at 170 dpi) between the two apps.
        val l = layers(radio800, Area.Split(driver = 1, other = 2, share = 0.5f))
        assertEquals(Box(0, 0, 396, 395), boxOf(l, Target.App(1)))
        assertEquals(Box(405, 0, 800, 395), boxOf(l, Target.App(2)))
        // The floating window stays above the rail.
        assertEquals(9 to 189, floatingStart(radio800))
        assertEquals(534 to 34, clampFloating(radio800, 5_000, -5_000))
        assertEquals(0 to 198, clampFloating(radio800, -5_000, 5_000))
    }

    @Test
    fun the_rail_goes_where_android_auto_keeps_its_own() {
        // Android Auto's rail lying at the bottom: Car Droid's at the bottom, as high.
        assertEquals(85, bottomRailFor(800, 480, 170, Bounds(0, 395, 800, 480)))
        // Standing on the side (a wide screen): Car Droid's on the driver's side, as before.
        assertEquals(0, bottomRailFor(1280, 720, 160, Bounds(0, 0, 80, 720)))
        // Not read yet: a guess from the screen's shape (80 dp at the bottom under 1.7:1).
        assertEquals(85, bottomRailFor(800, 480, 170, null))
        assertEquals(0, bottomRailFor(1280, 720, 160, null))
    }

    @Test
    fun only_the_split_and_the_floating_window_are_small() {
        assertEquals(true, smallWindow(Area.Split(driver = 1, other = 2, share = 0.66f), 1))
        assertEquals(true, smallWindow(Area.Split(driver = 2, other = 1, share = 0.34f), 1))
        assertEquals(true, smallWindow(Area.Floating(base = 2, floating = 1, x = 0, y = 0), 1))
        assertEquals(false, smallWindow(Area.Floating(base = 1, floating = 2, x = 0, y = 0), 1))
        assertEquals(false, smallWindow(Area.Single(1), 1))
        assertEquals(false, smallWindow(Area.Fullscreen(1), 1))
        assertEquals(false, smallWindow(Area.Launcher, 1))
    }

    @Test
    fun displays_for_web_pages_count_as_large_screens() {
        // Chrome asks for desktop sites on screens of 10 inches or more: the whole app area
        // (1184x704, 1377 px across) at 131 dpi is 10.5 inches.
        assertEquals(131, largeScreenDpi(1184, 704, 160))
        // Never denser than the car's own density.
        assertEquals(160, largeScreenDpi(4000, 3000, 160))
        // A narrow place gets the density its size needs, within reason (not under 96).
        assertEquals(96, largeScreenDpi(470, 704, 160))
    }

    @Test
    fun touches_go_to_the_layer_under_the_first_finger_in_its_coordinates() {
        val l = layers(left, Area.Split(driver = 1, other = 2, share = 0.4f))
        val router = TouchRouter()
        val down = router.route(SideMsg.Touch(1, TouchKind.Down, 0, listOf(Pointer(0, 600, 100))), l)!!
        assertEquals(Target.App(2), down.target)
        assertEquals(listOf(Pointer(0, 30, 100)), down.touch.pointers)
        // The finger slides over the other app: the gesture stays where it began, clamped.
        val move = router.route(SideMsg.Touch(2, TouchKind.Move, 0, listOf(Pointer(0, 500, 120))), l)!!
        assertEquals(Target.App(2), move.target)
        assertEquals(listOf(Pointer(0, 0, 120)), move.touch.pointers)
        val up = router.route(SideMsg.Touch(3, TouchKind.Up, 0, listOf(Pointer(0, 500, 120))), l)!!
        assertEquals(Target.App(2), up.target)
        // The next gesture starts on the sidebar: the shell, in the car's own coordinates.
        val rail = router.route(SideMsg.Touch(4, TouchKind.Down, 0, listOf(Pointer(0, 40, 300))), l)!!
        assertEquals(Target.Shell, rail.target)
        assertEquals(listOf(Pointer(0, 40, 300)), rail.touch.pointers)
        // A gesture that never had a start (a lost Down) goes nowhere.
        assertNull(TouchRouter().route(SideMsg.Touch(5, TouchKind.Move, 0, listOf(Pointer(0, 10, 10))), l))
    }

    @Test
    fun a_drag_inside_android_auto_starts_at_the_last_tap_on_an_app_or_the_launcher() {
        // Android Auto never tells where a finger went down: a driver taps an app, then scrolls it.
        assertEquals(300 to 500, dragStart(left, layers(left, Area.Launcher), null, 300 to 500))
        val split = Area.Split(driver = 1, other = 2, share = 0.4f)
        val l = layers(left, split)
        assertEquals(1000 to 200, dragStart(left, l, 1, 1000 to 200))
        // On the split's grip it drags the grip, as a finger there would.
        assertEquals(560 to 100, dragStart(left, l, 1, 560 to 100))
        // A full-screen app covers the rail's place.
        val full = layers(left, Area.Fullscreen(app = 1, floating = null, x = 0, y = 0))
        assertEquals(40 to 40, dragStart(left, full, 1, 40 to 40))
    }

    @Test
    fun a_drag_after_a_tap_on_the_rail_starts_in_the_middle_of_the_app_in_front() {
        // Home on the rail brings the launcher: a drag from the rail's button would scroll nothing.
        assertEquals(684 to 360, dragStart(left, layers(left, Area.Launcher), null, 40 to 40))
        assertEquals(684 to 360, dragStart(left, layers(left, Area.Launcher), null, null))
        val split = Area.Split(driver = 1, other = 2, share = 0.4f)
        val l = layers(left, split)
        assertEquals(325 to 360, dragStart(left, l, 1, 40 to 40))
        assertEquals(925 to 360, dragStart(left, l, 2, 40 to 40))
        // The split's arrows take taps only: a drag goes to the app in front.
        val arrows = layers(left, split, splitArrows = true)
        assertEquals(925 to 360, dragStart(left, arrows, 2, 520 to 360))
        // On the right-hand side the rail is on the right.
        assertEquals(596 to 360, dragStart(right, layers(right, Area.Launcher), null, 1240 to 40))
    }

    @Test
    fun after_a_tap_on_the_rails_arrow_a_drag_scrolls_the_rail() {
        // The arrow at the bottom of the rail's scrolling part, and that part's middle.
        val rail = RailDrag(arrow = Box(0, 600, 96, 650), spot = 48 to 380)
        val launcher = layers(left, Area.Launcher)
        assertEquals(48 to 380, dragStart(left, launcher, null, 40 to 620, rail = rail))
        // Over an app in front too: the swipe after the arrow is the rail's.
        val single = layers(left, Area.Single(app = 1))
        assertEquals(48 to 380, dragStart(left, single, 1, 40 to 620, rail = rail))
        // A tap elsewhere since (Home) leaves the rail alone.
        assertEquals(684 to 360, dragStart(left, launcher, null, 40 to 40, rail = rail))
        // With no arrow tapped (the shell forgets it at the next tap on the rail), as before.
        assertEquals(684 to 360, dragStart(left, launcher, null, 40 to 620))
    }

    @Test
    fun on_the_launcher_a_drag_with_no_place_of_its_own_goes_to_the_launchers_apps() {
        // Side by side the app area's middle is the line between the halves: the launcher says
        // where its apps are (the right half, or the left one in a right-to-left language).
        val launcher = layers(left, Area.Launcher)
        assertEquals(980 to 360, dragStart(left, launcher, null, 40 to 40, spot = 980 to 360))
        assertEquals(390 to 360, dragStart(left, launcher, null, null, spot = 390 to 360))
        // A spot off the app area (none reported yet, or stale) is not used.
        assertEquals(684 to 360, dragStart(left, launcher, null, 40 to 40, spot = 40 to 360))
        // An app in front keeps the drag, and a tap in the launcher stays where it was.
        val single = layers(left, Area.Single(app = 1))
        assertEquals(684 to 360, dragStart(left, single, 1, 40 to 40, spot = 980 to 360))
        assertEquals(300 to 200, dragStart(left, launcher, null, 300 to 200, spot = 980 to 360))
    }
}
