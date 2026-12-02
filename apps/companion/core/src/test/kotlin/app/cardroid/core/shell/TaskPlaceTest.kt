// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

class TaskPlaceTest {
    // Shaped like `dumpsys activity activities` on a recent Android version; apps and ids made up.
    private val dump = """
        ACTIVITY MANAGER ACTIVITIES (dumpsys activity activities)
        Display #810 (activities from top to bottom):
          * Task{e113a88 #9240 type=standard A=10736:app.cardroid.car U=0 visible=true visibleRequested=true mode=fullscreen translucent=false sz=1}
        Display #0 (activities from top to bottom):
          * Task{a37db14 #8785 type=standard A=10729:com.example.notes U=0 visible=true visibleRequested=false mode=fullscreen translucent=false sz=1}
          * Task{ad6d1bc #1 type=home U=0 visible=false visibleRequested=false mode=fullscreen translucent=true sz=1}
            * Task{2771e13 #7569 type=home I=com.android.launcher3/.uioverrides.QuickstepLauncher U=0 rootTaskId=1 visible=false}
          * Task{60a5e98 #9211 type=standard A=1010248:com.android.chrome U=10 visible=false visibleRequested=false mode=fullscreen translucent=true sz=2}
          * Task{c19ff94 #9130 type=standard A=10248:com.android.chrome U=0 visible=false visibleRequested=false mode=fullscreen translucent=true sz=1}
          * Task{ee1ae29 #9206 type=standard I=com.example.reader/.MainActivity nonResizable U=0 visible=false}
    """.trimIndent()

    @Test
    fun finds_an_apps_task_and_its_display() {
        assertEquals(TaskPlace(8785, 0), taskOf(dump, "com.example.notes"))
        assertEquals(TaskPlace(9206, 0), taskOf(dump, "com.example.reader"))
        assertEquals(TaskPlace(9240, 810), taskOf(dump, "app.cardroid.car"))
    }

    @Test
    fun only_the_phones_own_user_counts() {
        // Chrome runs for user 10 (a work profile) and user 0: user 0's task is the one.
        assertEquals(TaskPlace(9130, 0), taskOf(dump, "com.android.chrome"))
    }

    @Test
    fun an_activity_with_its_own_affinity_finds_its_own_task() {
        // Car Droid's phone screen (affinity app.cardroid) and its car launcher (app.cardroid.car)
        // share a package: starting the launcher on a new car display must find the launcher's
        // task, never take the phone screen's task over to the car.
        val both = """
            Display #0 (activities from top to bottom):
              * Task{8f840ca #9403 type=standard A=10736:app.cardroid U=0 visible=true visibleRequested=true mode=fullscreen translucent=false sz=1}
              * Task{55ea635 #9440 type=standard A=10736:app.cardroid.car U=0 visible=false visibleRequested=false mode=fullscreen translucent=false sz=1}
        """.trimIndent()
        assertEquals(TaskPlace(9440, 0), taskOf(both, taskOwner("app.cardroid", "app.cardroid.car")))
        // An activity without an affinity of its own goes by its package.
        assertEquals("com.example", taskOwner("com.example", null))
        assertEquals("com.example", taskOwner("com.example", ""))
    }

    @Test
    fun no_task_is_null_and_a_prefix_is_not_a_match() {
        assertNull(taskOf(dump, "com.example"))
        assertNull(taskOf(dump, "org.videolan.vlc"))
    }
}
