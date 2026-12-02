// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

/**
 * A display another app draws for the car (Android Auto's navigation map); [drawn] false when
 * Android Auto switched it off (another navigation app in front).
 */
data class CarScreen(val displayId: Int, val width: Int, val height: Int, val drawn: Boolean = true)

/**
 * The largest virtual display [pkg] owns, from `dumpsys display`: a navigation app draws its
 * Android Auto car screen on a display of its own (Google Maps: "com.google.android.apps.maps/…").
 */
fun carScreenOf(dump: String, pkg: String): CarScreen? {
    var id: Int? = null
    var owner: String? = null
    var best: CarScreen? = null
    for (line in dump.lineSequence()) {
        val t = line.trim()
        when {
            t.startsWith("mDisplayId=") -> {
                id = t.removePrefix("mDisplayId=").toIntOrNull()
                owner = null
            }
            t.startsWith("mPrimaryDisplayDevice=") -> owner = t.substringAfter("(virtual:", "").substringBefore(',').ifEmpty { null }
            t.startsWith("mBaseDisplayInfo=") && owner == pkg && id != null -> {
                val state = Regex("state ([A-Z_]+)").find(t)?.groupValues?.get(1)
                val size = Regex("real (\\d+) x (\\d+)").find(t) ?: continue
                val s = CarScreen(id, size.groupValues[1].toInt(), size.groupValues[2].toInt(), drawn = state == null || state == "ON")
                if (best == null || s.width * s.height > best.width * best.height) best = s
            }
        }
    }
    return best
}

/** Display [displayId]'s name, from `dumpsys display`. */
fun displayNameOf(dump: String, displayId: Int): String? =
    Regex("DisplayInfo\\{\"([^\"]*)\", displayId $displayId,").find(dump)?.groupValues?.get(1)

/** SurfaceFlinger's id for the display named [name] (what `screencap -d` takes), from `dumpsys SurfaceFlinger --display-id`. */
fun surfaceFlingerIdOf(dump: String, name: String): String? = dump.lineSequence()
    .firstOrNull { it.contains("displayName=\"$name\"") }
    ?.let { Regex("^Display (\\d+) ").find(it.trim())?.groupValues?.get(1) }

/** Where an app's task lives: its task id and its display. */
data class TaskPlace(val taskId: Int, val displayId: Int)

private val TASK_LINE = Regex("""^\s*\* Task\{\S+ #(\d+) .*?(?:A=\d+:(\S+)|I=([^/\s]+)/\S+).*? U=(\d+)""")

/**
 * The phone's own (user 0) root task of [pkg] and its display, from `dumpsys activity
 * activities`: an app already open on the phone's screen, which the car must move over rather
 * than start again.
 */
fun taskOf(dump: String, pkg: String): TaskPlace? {
    var display: Int? = null
    for (line in dump.lineSequence()) {
        line.trim().takeIf { it.startsWith("Display #") }?.let { d ->
            display = d.removePrefix("Display #").substringBefore(' ').toIntOrNull()
        }
        val m = TASK_LINE.find(line) ?: continue
        val owner = m.groupValues[2].ifEmpty { m.groupValues[3] }
        if (owner == pkg && m.groupValues[4] == "0") return TaskPlace(m.groupValues[1].toInt(), display ?: continue)
    }
    return null
}

/**
 * What [taskOf] looks for to find the task an activity of [pkg] opens in: its task affinity
 * ([affinity], from the activity's info) when it has one of its own, else its package. Car
 * Droid's car launcher (affinity `app.cardroid.car`) and its phone screen share a package, so
 * the package alone would find the phone screen's task.
 */
fun taskOwner(pkg: String, affinity: String?): String = affinity?.takeIf { it.isNotEmpty() } ?: pkg

/** The key's Wi-Fi as Android Auto opened it: the network's handle and the key's address. */
data class KeyNetwork(val handle: Long, val address: String)

private val NETWORK_HANDLE = Regex("""handle\{(\d+)\}""")
private val SERVER_ADDRESS = Regex("""ServerAddress: /([0-9.]+)""")
private val DEFAULT_ROUTE = Regex("""0\.0\.0\.0/0 ->""")

/**
 * The key's network from `dumpsys connectivity`, found by how it behaves rather than its name: a
 * local-only Wi-Fi (Android Auto's private link to the key, which the network list hides from
 * other apps while the phone is also on another Wi-Fi) with a DHCP server and no default route.
 */
fun keyNetworkOf(dump: String): KeyNetwork? = dump.lineSequence()
    .filter { "NetworkAgentInfo{" in it && "Transports: WIFI" in it && "mMatchLocalOnlySpecifiers=true" in it }
    .filterNot { DEFAULT_ROUTE.containsMatchIn(it) }
    .firstNotNullOfOrNull { line ->
        val handle = NETWORK_HANDLE.find(line)?.groupValues?.get(1)?.toLongOrNull()
        val server = SERVER_ADDRESS.find(line)?.groupValues?.get(1)
        if (handle != null && server != null) KeyNetwork(handle, server) else null
    }
