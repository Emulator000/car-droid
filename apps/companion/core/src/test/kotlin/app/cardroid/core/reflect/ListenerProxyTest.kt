// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.reflect

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class ListenerProxyTest {
    /** Stands in for a hidden framework listener such as VirtualDeviceManager.ActivityListener. */
    interface Listener {
        fun onDisplayEmpty(displayId: Int)
        fun onTopActivityChanged(displayId: Int, name: String)
    }

    @Test
    fun calls_reach_the_handler_with_their_arguments() {
        val calls = mutableListOf<Pair<String, List<Any?>>>()
        val l = listenerProxy(Listener::class.java) { name, args -> calls += name to args.toList() } as Listener
        l.onDisplayEmpty(655)
        l.onTopActivityChanged(655, "x")
        assertEquals(listOf("onDisplayEmpty" to listOf<Any?>(655), "onTopActivityChanged" to listOf<Any?>(655, "x")), calls)
    }

    @Test
    fun the_proxy_can_be_kept_in_maps_and_sets() {
        // The framework keeps listeners in an ArrayMap: hashCode and equals must answer.
        val calls = mutableListOf<String>()
        val a = listenerProxy(Listener::class.java) { name, _ -> calls += name }
        val b = listenerProxy(Listener::class.java) { name, _ -> calls += name }
        assertEquals(System.identityHashCode(a), a.hashCode())
        assertTrue(a == a)
        assertFalse(a == b)
        assertEquals(2, hashSetOf(a, b, a).size)
        assertTrue(a.toString().isNotEmpty())
        assertTrue(calls.isEmpty(), "Object's methods never reach the handler")
    }
}
