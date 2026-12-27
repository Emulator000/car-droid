// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.display

import app.cardroid.core.side.StreamOffer

/**
 * The car display the app creates: the size of the part of the offer's video the car shows
 * (all of it without margins), at a density that keeps it a tablet.
 */
data class DisplaySpec(val width: Int, val height: Int, val densityDpi: Int) {
    companion object {
        /**
         * The offer's density, lowered so the short side is at least 600 dp: apps then use
         * their tablet layouts and the browser asks for desktop sites.
         */
        fun from(offer: StreamOffer): DisplaySpec =
            tablet(offer.area?.width ?: offer.width, offer.area?.height ?: offer.height, offer.density)

        /** [width]x[height] at [density], lowered so the short side is at least [shortSideDp]. */
        fun tablet(width: Int, height: Int, density: Int, shortSideDp: Int = 600): DisplaySpec =
            DisplaySpec(width, height, minOf(density, minOf(width, height) * 160 / shortSideDp))
    }
}

/** The display and the encoder must be rebuilt for [new] (another car, or another size). */
fun needsNewDisplay(old: StreamOffer?, new: StreamOffer): Boolean =
    old == null || old.width != new.width || old.height != new.height || old.fps != new.fps ||
        old.density != new.density || old.profileIdc != new.profileIdc || old.levelIdc != new.levelIdc ||
        old.area != new.area
