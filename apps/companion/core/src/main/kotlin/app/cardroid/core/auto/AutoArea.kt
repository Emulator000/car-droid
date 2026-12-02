// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.auto

import app.cardroid.core.display.DisplaySpec
import app.cardroid.core.shell.Bounds

/**
 * The surface Android Auto gives Car Droid as a navigation app: [width]x[height] pixels at [dpi],
 * and its stable area ([stable]), the part Android Auto's own controls never cover.
 */
data class AutoSurface(val width: Int, val height: Int, val dpi: Int, val stable: Bounds?)

/**
 * Car Droid's area on the surface: the stable area (Android Auto's rail may cover a side of it),
 * up to the top edge, or the whole surface when there is none. The stable area leaves out a
 * whole row at the top for the template's action strip, which holds one small round button at
 * the right: Car Droid draws under it rather than leave that row empty.
 */
fun contentOf(s: AutoSurface): Bounds = s.stable?.let { Bounds(it.left, 0, it.right, it.bottom) } ?: Bounds(0, 0, s.width, s.height)

/**
 * Short side of the car display inside Android Auto, in dp: its map area is smaller than a key's
 * whole screen; at the key's 600 dp the text comes out a fifth smaller than on the key, and at
 * 480 dp it is still small.
 */
const val INSIDE_SHORT_SIDE_DP = 400

/** The car display for that area, a tablet as on the key ([DisplaySpec.tablet]), at [INSIDE_SHORT_SIDE_DP]. */
fun displayOf(s: AutoSurface): DisplaySpec = contentOf(s).let { DisplaySpec.tablet(it.width, it.height, s.dpi, INSIDE_SHORT_SIDE_DP) }

/** What a new surface from Android Auto asks of the car display. */
enum class SurfaceStep {
    /** None yet: create it. */
    Create,

    /** Same area as before: only point the picture at the new surface; the apps stay. */
    Attach,

    /** Another area (another car, another layout): the display is built again at its size. */
    Rebuild,
}

/** The step for [next] after [previous] (null: no surface so far). */
fun stepFor(previous: AutoSurface?, next: AutoSurface): SurfaceStep = when {
    previous == null -> SurfaceStep.Create
    displayOf(previous) == displayOf(next) && contentOf(previous) == contentOf(next) -> SurfaceStep.Attach
    else -> SurfaceStep.Rebuild
}
