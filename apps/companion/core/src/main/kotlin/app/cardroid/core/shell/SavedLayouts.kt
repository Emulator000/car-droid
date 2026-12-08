// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * A split screen the user saved, to open again with one tap: [driver] on the driver's side with
 * [share] of the width, [other] beside it. Apps go by the names the shell gives them: a package,
 * a streaming service (`site:`), Android Auto's map of a navigation app, the phone's desktop.
 */
data class SavedLayout(val driver: String, val other: String, val share: Float) {
    /** Which layout this is, whatever its size: the two apps on their sides. */
    val id: String get() = "$driver\t$other"

    /** The two apps' shares of the screen in whole percents, left one first, as the car shows them. */
    fun percents(driverLeft: Boolean): Pair<Int, Int> {
        val d = (share * 100).roundToInt().coerceIn(0, 100)
        return if (driverLeft) d to 100 - d else 100 - d to d
    }
}

/** How many layouts the launcher keeps: a new one beyond them takes the oldest one's place. */
const val MAX_LAYOUTS = 4

/**
 * [layouts] with [new] first: the same two apps on the same sides saved again take its new size,
 * and the oldest beyond [MAX_LAYOUTS] goes.
 */
fun withLayout(layouts: List<SavedLayout>, new: SavedLayout): List<SavedLayout> =
    (listOf(new) + layouts.filter { it.id != new.id }).take(MAX_LAYOUTS)

/** [layouts] without the one called [id]. */
fun withoutLayout(layouts: List<SavedLayout>, id: String): List<SavedLayout> = layouts.filter { it.id != id }

/** Whether [layout] is saved already, at about its size: the launcher then has nothing to offer. */
fun isSaved(layouts: List<SavedLayout>, layout: SavedLayout): Boolean =
    layouts.any { it.id == layout.id && abs(it.share - layout.share) < 0.01f }

/** The layout to open when Car Droid starts on the car: the one called [startId], if still saved. */
fun startLayout(layouts: List<SavedLayout>, startId: String?): SavedLayout? = layouts.firstOrNull { it.id == startId }

/** [layouts] as stored: a line each, the two apps and the size between tabs. */
fun encodeLayouts(layouts: List<SavedLayout>): String = layouts.joinToString("\n") { "${it.driver}\t${it.other}\t${it.share}" }

/** Stored layouts back, skipping any line this version cannot read. */
fun decodeLayouts(text: String?): List<SavedLayout> = text.orEmpty().lines().mapNotNull { line ->
    val parts = line.split('\t')
    val share = parts.getOrNull(2)?.toFloatOrNull()
    if (parts.size != 3 || parts[0].isEmpty() || parts[1].isEmpty() || parts[0] == parts[1] || share == null || share !in 0f..1f) null
    else SavedLayout(parts[0], parts[1], share)
}.take(MAX_LAYOUTS)
