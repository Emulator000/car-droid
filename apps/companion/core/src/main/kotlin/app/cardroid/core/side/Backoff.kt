// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.side

/** Wait before reconnection [attempt] (0 first): 0.5 s doubling up to 8 s. */
fun backoffMs(attempt: Int): Long = minOf(500L shl attempt.coerceIn(0, 5), 8_000L)
