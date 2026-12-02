// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

/**
 * The user's Watch panel, kept across starts: their order of entries (services as
 * `site:<name>`, apps as `app:<package>`) and the services they took out.
 */
data class WatchSaved(val order: List<String> = emptyList(), val hidden: Set<String> = emptySet())

/**
 * What the Watch panel shows: the user's order first (entries still there: services on offer,
 * apps still installed), then the ranked services ([ranked], as `site:` keys) it does not hold
 * yet, leaving out those the user took out.
 */
fun watchOrder(saved: WatchSaved, ranked: List<String>, installedApps: Set<String>): List<String> {
    fun present(key: String) = if (key.startsWith("app:")) key.removePrefix("app:") in installedApps else key in ranked
    val head = saved.order.filter { present(it) && it !in saved.hidden }.distinct()
    val tail = ranked.filter { it !in head && it !in saved.hidden }
    return head + tail
}

/**
 * [key] dropped into the panel at position [at] of what it shows ([shown]): it moves there (once,
 * never doubled), and a service taken out earlier comes back.
 */
fun dropInto(saved: WatchSaved, shown: List<String>, key: String, at: Int): WatchSaved {
    val order = shown.filter { it != key }.toMutableList()
    order.add(at.coerceIn(0, order.size), key)
    return WatchSaved(order, saved.hidden - key)
}

/** [key] taken out of the panel: an app simply leaves it, a service stays hidden from then on. */
fun takeOut(saved: WatchSaved, shown: List<String>, key: String): WatchSaved {
    val hidden = if (key.startsWith("site:")) saved.hidden + key else saved.hidden
    return WatchSaved(shown.filter { it != key }, hidden)
}
