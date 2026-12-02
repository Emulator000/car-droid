// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class WatchOrderTest {
    private val ranked = listOf("site:YouTube", "site:NOW", "site:RaiPlay")

    @Test
    fun without_a_saved_order_the_ranked_services_show() {
        assertEquals(ranked, watchOrder(WatchSaved(), ranked, installedApps = emptySet()))
    }

    @Test
    fun the_saved_order_comes_first_then_new_services_in_rank() {
        val saved = WatchSaved(order = listOf("site:RaiPlay", "app:com.netflix.mediaclient"))
        val shown = watchOrder(saved, ranked, installedApps = setOf("com.netflix.mediaclient"))
        assertEquals(listOf("site:RaiPlay", "app:com.netflix.mediaclient", "site:YouTube", "site:NOW"), shown)
    }

    @Test
    fun removed_services_stay_hidden_and_gone_apps_drop_out() {
        val saved = WatchSaved(order = listOf("app:gone.app", "site:NOW"), hidden = setOf("site:YouTube"))
        assertEquals(listOf("site:NOW", "site:RaiPlay"), watchOrder(saved, ranked, installedApps = emptySet()))
    }

    @Test
    fun dropping_an_app_puts_it_where_it_was_dropped_once() {
        val shown = listOf("site:YouTube", "site:NOW")
        val after = dropInto(WatchSaved(), shown, "app:org.videolan.vlc", at = 1)
        assertEquals(listOf("site:YouTube", "app:org.videolan.vlc", "site:NOW"), after.order)
        // Dropped again elsewhere: it moves, it is not doubled.
        val again = dropInto(after, after.order, "app:org.videolan.vlc", at = 0)
        assertEquals(listOf("app:org.videolan.vlc", "site:YouTube", "site:NOW"), again.order)
    }

    @Test
    fun a_drop_index_past_the_end_appends() {
        val after = dropInto(WatchSaved(), listOf("site:YouTube"), "site:NOW", at = 9)
        assertEquals(listOf("site:YouTube", "site:NOW"), after.order)
    }

    @Test
    fun taking_a_service_out_hides_it_and_a_dropped_back_one_shows_again() {
        val shown = listOf("site:YouTube", "site:NOW", "app:org.videolan.vlc")
        val out = takeOut(WatchSaved(order = shown), shown, "site:NOW")
        assertEquals(listOf("site:YouTube", "app:org.videolan.vlc"), out.order)
        assertEquals(setOf("site:NOW"), out.hidden)
        val back = dropInto(out, out.order, "site:NOW", at = 0)
        assertEquals(emptySet<String>(), back.hidden)
        assertEquals("site:NOW", back.order.first())
        // An app taken out is simply no longer there.
        val app = takeOut(out, out.order, "app:org.videolan.vlc")
        assertEquals(listOf("site:YouTube"), app.order)
        assertEquals(setOf("site:NOW"), app.hidden)
    }
}
