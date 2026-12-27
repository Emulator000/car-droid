// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.auto

import app.cardroid.core.shell.Bounds
import app.cardroid.core.side.Pointer
import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.TouchKind
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class SurfaceGesturesTest {
    /** Car Droid's area inside an 820x420 surface, 10 px in from its corner. */
    private val content = Bounds(10, 10, 810, 410)

    private fun kinds(t: List<SideMsg.Touch>) = t.map { it.kind }
    private fun first(t: SideMsg.Touch) = t.pointers[0].let { it.x to it.y }

    @Test
    fun a_click_is_a_tap() {
        val t = SurfaceGestures(content).click(110f, 60f, 0)
        assertEquals(listOf(TouchKind.Down, TouchKind.Up), kinds(t))
        assertEquals(listOf(100 to 50, 100 to 50), t.map { first(it) })
    }

    @Test
    fun scrolls_make_one_drag_that_lifts_after_a_quiet_spell() {
        val g = SurfaceGestures(content)
        g.click(110f, 60f, 0)
        // Android Auto reports how far the content scrolled since the last report, as Android's
        // gesture detector does: -20 on x is the finger moving 20 px to the right.
        val a = g.scroll(-20f, 0f, 1_000)
        assertEquals(listOf(TouchKind.Down, TouchKind.Move), kinds(a))
        assertEquals(100 to 50, first(a[0]))
        assertEquals(120 to 50, first(a[1]))
        val b = g.scroll(-20f, 0f, 1_016)
        assertEquals(listOf(TouchKind.Move), kinds(b))
        assertEquals(140 to 50, first(b[0]))
        assertTrue(g.tick(1_100).isEmpty(), "still dragging")
        assertEquals(listOf(TouchKind.Up), kinds(g.tick(1_200)))
    }

    @Test
    fun a_shaky_tap_android_auto_reads_as_a_scroll_presses_nothing() {
        // Android Auto never says where a finger went down, so a drag starts at the last tap. A
        // tap that moved a little and came as a scroll pressed there: on a keyboard, the key
        // typed before. A drag shorter than holdPx is dropped; a longer one starts with all its moves.
        val g = SurfaceGestures(content, holdPx = 40)
        g.click(110f, 60f, 0)
        assertTrue(g.scroll(-10f, 0f, 1_000).isEmpty())
        assertTrue(g.scroll(-10f, -10f, 1_016).isEmpty())
        assertTrue(g.tick(1_200).isEmpty(), "dropped: nothing went down, nothing lifts")
        // A real scroll: past holdPx it goes down where the tap was and moves by all of it.
        assertTrue(g.scroll(0f, -20f, 2_000).isEmpty())
        val b = g.scroll(0f, -30f, 2_016)
        assertEquals(listOf(TouchKind.Down, TouchKind.Move), kinds(b))
        assertEquals(100 to 50, first(b[0]))
        assertEquals(100 to 100, first(b[1]))
        assertEquals(listOf(TouchKind.Up), kinds(g.tick(2_200)))
        // A fling after a held scroll keeps the moves so far.
        g.scroll(0f, -10f, 3_000)
        val f = g.fling(0f, 1_000f, 3_016)
        assertEquals(TouchKind.Down, f[0].kind)
        assertEquals(100 to 50, first(f[0]))
        assertEquals(100 to 60, first(f[1]))
        // A click in between starts afresh.
        g.scroll(0f, -10f, 4_000)
        assertEquals(listOf(TouchKind.Down, TouchKind.Up), kinds(g.click(210f, 60f, 4_016)))
        assertTrue(g.tick(4_500).isEmpty())
    }

    @Test
    fun a_scroll_with_no_click_before_starts_in_the_middle() {
        val a = SurfaceGestures(content).scroll(0f, 30f, 0)
        assertEquals(400 to 200, first(a[0]))
        assertEquals(400 to 170, first(a[1]), "+30 on y: the finger moved up")
    }

    @Test
    fun a_scroll_starts_where_the_shell_puts_it_from_the_last_click() {
        // The click was on the shell's rail: the shell moves the drag into the app area.
        val asked = mutableListOf<Pair<Int, Int>?>()
        val g = SurfaceGestures(content) { tap -> asked += tap; 500 to 300 }
        g.click(30f, 40f, 0)
        val a = g.scroll(0f, 30f, 1_000)
        assertEquals(listOf<Pair<Int, Int>?>(20 to 30), asked, "the click in the area's own pixels")
        assertEquals(500 to 300, first(a[0]))
        assertEquals(500 to 270, first(a[1]))
        // The drag's own moves never ask again; the next drag (a fling alone) does.
        g.scroll(0f, 30f, 1_016)
        assertEquals(1, asked.size)
        g.tick(1_200)
        val f = g.fling(0f, 1_000f, 2_000)
        assertEquals(TouchKind.Down, f[0].kind)
        assertEquals(500 to 300, first(f[0]))
        assertEquals(2, asked.size)
    }

    @Test
    fun a_fling_ends_the_drag_still_moving_its_way() {
        val g = SurfaceGestures(content)
        g.scroll(-20f, 0f, 0)
        val f = g.fling(1_000f, 0f, 50)
        assertEquals(TouchKind.Up, f.last().kind)
        val moves = f.dropLast(1)
        assertTrue(moves.isNotEmpty() && moves.all { it.kind == TouchKind.Move })
        val xs = moves.map { it.pointers[0].x }
        assertTrue(xs.zipWithNext().all { (a, b) -> b > a }, "the finger keeps going right: $xs")
        assertTrue(f.zipWithNext().all { (a, b) -> b.timestampUs > a.timestampUs }, "spaced in time")
    }

    @Test
    fun a_pinch_is_two_fingers_around_the_focus() {
        val t = SurfaceGestures(content).scale(410f, 210f, 2f, 0)
        assertEquals(TouchKind.Down, t.first().kind)
        val down2 = t[1]
        assertEquals(TouchKind.PointerDown, down2.kind)
        assertEquals(1, down2.actionIndex)
        assertEquals(listOf(Pointer(0, 350, 200), Pointer(1, 450, 200)), down2.pointers)
        val spread = t.last { it.kind == TouchKind.Move }.pointers
        assertEquals(listOf(300, 500), spread.map { it.x }, "100 px apart at the start, 200 at the end")
        assertEquals(listOf(TouchKind.PointerUp, TouchKind.Up), kinds(t).takeLast(2))
    }

    @Test
    fun touches_stay_inside_the_area() {
        val t = SurfaceGestures(content).click(0f, 999f, 0)
        assertEquals(0 to 399, first(t[0]))
    }

    @Test
    fun losing_the_surface_lifts_the_finger() {
        val g = SurfaceGestures(content)
        assertTrue(g.lift(0).isEmpty())
        g.scroll(-20f, 0f, 10)
        assertEquals(listOf(TouchKind.Up), kinds(g.lift(30)))
        assertTrue(g.tick(1_000).isEmpty(), "nothing left down")
    }
}
