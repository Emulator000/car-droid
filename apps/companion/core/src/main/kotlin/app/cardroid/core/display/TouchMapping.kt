// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.display

import app.cardroid.core.side.SideMsg
import app.cardroid.core.side.TouchKind

/** A car touch as the fields of an Android `MotionEvent` on the car display. */
class MotionSpec(val action: Int, val pointerIds: IntArray, val xs: FloatArray, val ys: FloatArray)

// MotionEvent's action codes; the pointer index sits in bits 8–15 for the pointer actions.
private const val ACTION_DOWN = 0
private const val ACTION_UP = 1
private const val ACTION_MOVE = 2
private const val ACTION_POINTER_DOWN = 5
private const val ACTION_POINTER_UP = 6

fun toMotion(t: SideMsg.Touch): MotionSpec = MotionSpec(
    action = when (t.kind) {
        TouchKind.Down -> ACTION_DOWN
        TouchKind.Up -> ACTION_UP
        TouchKind.Move -> ACTION_MOVE
        TouchKind.PointerDown -> ACTION_POINTER_DOWN or (t.actionIndex shl 8)
        TouchKind.PointerUp -> ACTION_POINTER_UP or (t.actionIndex shl 8)
    },
    pointerIds = IntArray(t.pointers.size) { t.pointers[it].id },
    xs = FloatArray(t.pointers.size) { t.pointers[it].x.toFloat() },
    ys = FloatArray(t.pointers.size) { t.pointers[it].y.toFloat() },
)
