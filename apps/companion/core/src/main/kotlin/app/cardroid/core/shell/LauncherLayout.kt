// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

/**
 * How the car launcher lays out its sections, chosen in Car Droid's settings (on the phone or on
 * the car): Continue and Watch beside the apps, each half scrolling on its own, or everything in
 * one column. [AUTO] puts them side by side where the launcher is wide enough ([sideBySide]).
 */
enum class LauncherLayout {
    AUTO,
    SIDE_BY_SIDE,
    ONE_COLUMN,
    ;

    companion object {
        /** A stored name, [AUTO] for none or one this version does not know. */
        fun of(name: String?): LauncherLayout = entries.firstOrNull { it.name == name } ?: AUTO
    }
}

/**
 * The launcher's width, in dp, from which [LauncherLayout.AUTO] puts its halves side by side:
 * inside Android Auto at 1280x720 the launcher is about 630 dp wide, at 800x480 about 590, and
 * narrower still in Android Auto's own split, where two halves would be too cramped.
 */
const val SIDE_BY_SIDE_MIN_DP = 600

/** Whether a launcher [widthDp] wide shows Continue and Watch beside the apps. */
fun sideBySide(layout: LauncherLayout, widthDp: Int): Boolean = when (layout) {
    LauncherLayout.SIDE_BY_SIDE -> true
    LauncherLayout.ONE_COLUMN -> false
    LauncherLayout.AUTO -> widthDp >= SIDE_BY_SIDE_MIN_DP
}
