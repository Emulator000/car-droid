// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

/**
 * Apps made for an upright phone only. On a wide display Android keeps such an app upright, a strip
 * in the middle as narrow as the display is wide: on a car, too narrow to use. Filling its place
 * instead, it is laid out for the size it has, as Android 16 itself does on tablets; most such apps
 * have a layout for a wide window too.
 *
 * Games keep their own shape, as on tablets (a game drawn for one shape is cut or stretched in
 * another), and the phone's desktop arranges its windows itself.
 */
fun fillsItsPlace(wanted: Boolean, game: Boolean, desktop: Boolean): Boolean = wanted && !game && !desktop

/** OVERRIDE_ANY_ORIENTATION_TO_USER: the app fills a display that ignores orientation requests (a phone's own does not). */
const val ANY_ORIENTATION_TO_USER = 310816437L

/** OVERRIDE_ANY_ORIENTATION: the changes for apps that ask for no orientation count for every app. */
const val ANY_ORIENTATION = 265464455L

/** OVERRIDE_UNDEFINED_ORIENTATION_TO_NOSENSOR: the app's orientation is the display's own. */
const val UNDEFINED_ORIENTATION_TO_NOSENSOR = 265451093L

/** FORCE_RESIZE_APP: an app that says it cannot be resized is not shrunk to its first size. */
const val FORCE_RESIZE = 174042936L

/**
 * Android's compatibility changes that make one app fill its display, switched on for that app while
 * it is on the car. None where the display ignores apps' shapes by itself ([displayIgnoresShapes],
 * most phones from Android 16), nor before Android 14, which has no such change.
 */
fun shapeChanges(sdk: Int, displayIgnoresShapes: Boolean, knowsAnyToUser: Boolean): List<Long> = when {
    displayIgnoresShapes || sdk < 34 -> emptyList()
    knowsAnyToUser -> listOf(ANY_ORIENTATION_TO_USER)
    else -> listOf(ANY_ORIENTATION, UNDEFINED_ORIENTATION_TO_NOSENSOR, FORCE_RESIZE)
}
