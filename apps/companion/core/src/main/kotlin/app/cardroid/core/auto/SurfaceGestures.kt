// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.auto

import app.cardroid.core.shell.Bounds
import app.cardroid.core.side.Pointer
import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.TouchKind
import kotlin.math.roundToInt

/**
 * Android Auto's gestures on a navigation app's surface, as touches on Car Droid's area
 * ([content], in the surface's pixels): Android Auto gives such a surface clicks, scrolls, flings
 * and pinches, never raw touches (`androidx.car.app.SurfaceCallback`). Every touch is in the
 * area's own pixels and stays inside it.
 *
 * A click is a tap. Scrolls make one drag: it starts where [dragStart] puts it from the last click
 * (the shell moves it off its rail's buttons, [app.cardroid.core.shell.dragStart]; null: at that
 * click, or the area's middle before any), follows each scroll (Android Auto reports how far the
 * content scrolled since the last report, as Android's gesture detector does, so the finger moves
 * the other way), and lifts after [DRAG_QUIET_MS] without one ([tick]) or with a fling, which
 * keeps the finger going its way. A pinch is two fingers 100 px apart around the focus, spread or
 * brought together by the factor.
 *
 * A drag goes down only once its scrolls add up to [holdPx]: a tap that moved a little reaches
 * the app as a short scroll, and pressed at the last tap it typed the key typed before on a
 * keyboard. Shorter, it is dropped (the tap is lost, nothing wrong happens); longer, it goes down
 * and moves by all of it.
 */
class SurfaceGestures(
    private val content: Bounds,
    private val holdPx: Int = 0,
    private val dragStart: (Pair<Int, Int>?) -> Pair<Int, Int>? = { null },
) {
    private var anchor: Pair<Int, Int>? = null

    /** A drag not down yet: how far Android Auto scrolled so far, short of [holdPx]. */
    private var held: Pair<Float, Float>? = null
    /** The finger of a drag in progress. */
    private var finger: Pair<Int, Int>? = null
    private var lastMs = 0L

    fun click(x: Float, y: Float, nowMs: Long): List<SideMsg.Touch> {
        val out = lift(nowMs).toMutableList()
        val p = inside(x - content.left, y - content.top)
        anchor = p
        out += touch(nowMs, TouchKind.Down, p)
        out += touch(nowMs, TouchKind.Up, p)
        return out
    }

    fun scroll(dx: Float, dy: Float, nowMs: Long): List<SideMsg.Touch> {
        val out = mutableListOf<SideMsg.Touch>()
        var sx = dx
        var sy = dy
        if (finger == null) {
            val (hx, hy) = held ?: (0f to 0f)
            sx += hx
            sy += hy
            lastMs = nowMs
            if (kotlin.math.hypot(sx, sy) < holdPx) {
                held = sx to sy
                return out
            }
            held = null
        }
        val from = finger ?: start().also { out += touch(nowMs, TouchKind.Down, it) }
        val to = inside(from.first - sx, from.second - sy)
        out += touch(nowMs, TouchKind.Move, to)
        finger = to
        lastMs = nowMs
        return out
    }

    fun fling(vx: Float, vy: Float, nowMs: Long): List<SideMsg.Touch> {
        val out = mutableListOf<SideMsg.Touch>()
        var at = finger ?: start().also { out += touch(nowMs, TouchKind.Down, it) }
        held?.let { (hx, hy) ->
            at = inside(at.first - hx, at.second - hy)
            out += touch(nowMs, TouchKind.Move, at)
        }
        held = null
        for (i in 1..FLING_STEPS) {
            at = inside(at.first + vx * FLING_STEP_MS / 1000f, at.second + vy * FLING_STEP_MS / 1000f)
            out += touch(nowMs + i * FLING_STEP_MS, TouchKind.Move, at)
        }
        out += touch(nowMs + FLING_STEPS * FLING_STEP_MS + 1, TouchKind.Up, at)
        finger = null
        return out
    }

    fun scale(fx: Float, fy: Float, factor: Float, nowMs: Long): List<SideMsg.Touch> {
        val out = lift(nowMs).toMutableList()
        val (cx, cy) = inside(fx - content.left, fy - content.top)
        fun pair(half: Float) = listOf(
            Pointer(0, inside(cx - half, cy.toFloat()).first, cy),
            Pointer(1, inside(cx + half, cy.toFloat()).first, cy),
        )
        val start = pair(PINCH_HALF)
        val t = nowMs * 1000
        out += SideMsg.Touch(t, TouchKind.Down, 0, start.take(1))
        out += SideMsg.Touch(t, TouchKind.PointerDown, 1, start)
        var last = start
        for (i in 1..PINCH_STEPS) {
            last = pair(PINCH_HALF * (1 + (factor - 1) * i / PINCH_STEPS))
            out += SideMsg.Touch(t + i * FLING_STEP_MS * 1000, TouchKind.Move, 0, last)
        }
        val end = t + (PINCH_STEPS + 1) * FLING_STEP_MS * 1000
        out += SideMsg.Touch(end, TouchKind.PointerUp, 1, last)
        out += SideMsg.Touch(end + 1, TouchKind.Up, 0, last.take(1))
        return out
    }

    /** A drag left alone for [DRAG_QUIET_MS] lifts; one that never went down is dropped. */
    fun tick(nowMs: Long): List<SideMsg.Touch> {
        if (nowMs - lastMs < DRAG_QUIET_MS) return emptyList()
        held = null
        return if (finger != null) lift(nowMs) else emptyList()
    }

    /** Lifts a finger still down (the surface went away, another gesture starts). */
    fun lift(nowMs: Long): List<SideMsg.Touch> {
        held = null
        val f = finger ?: return emptyList()
        finger = null
        return listOf(touch(nowMs, TouchKind.Up, f))
    }

    /** Where a new drag's finger goes down. */
    private fun start(): Pair<Int, Int> {
        val (x, y) = dragStart(anchor) ?: anchor ?: (content.width / 2 to content.height / 2)
        return inside(x.toFloat(), y.toFloat())
    }

    private fun inside(x: Float, y: Float): Pair<Int, Int> =
        x.roundToInt().coerceIn(0, content.width - 1) to y.roundToInt().coerceIn(0, content.height - 1)

    private fun touch(nowMs: Long, kind: TouchKind, p: Pair<Int, Int>) =
        SideMsg.Touch(nowMs * 1000, kind, 0, listOf(Pointer(0, p.first, p.second)))

    companion object {
        /** A drag with no scroll for this long has ended. */
        const val DRAG_QUIET_MS = 150L

        /**
         * How far scrolls must go before a drag goes down: three times Android's touch slop, more
         * than a tap that moved, less than any scroll meant as one.
         */
        const val DRAG_HOLD_DP = 24

        /** [DRAG_HOLD_DP] in the pixels of a surface at [dpi]. */
        fun holdPx(dpi: Int): Int = DRAG_HOLD_DP * dpi / 160
        private const val FLING_STEPS = 3
        private const val FLING_STEP_MS = 16L
        private const val PINCH_STEPS = 3
        private const val PINCH_HALF = 50f
    }
}
