// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class ImmersiveTest {
    // As `dumpsys window <package>` prints it for YouTube's full-screen player.
    private val fullscreen = """
  Window #0 Window{99f2848 u0 com.google.android.youtube/com.google.android.youtube.app.honeycomb.Shell${'$'}HomeActivity}:
    mDisplayId=713 taskId=9134 mSession=Session{ea62330 21542:u0a10255} mClient=android.os.BinderProxy@e44a2eb
    Requested non-default-visibility types: statusBars navigationBars captionBar
  mTopFocusedDisplayId=713
""".trimIndent()

    @Test
    fun an_app_hiding_the_system_bars_is_full_screen() {
        assertTrue(hidesSystemBars(fullscreen, 713))
    }

    @Test
    fun windows_on_other_displays_do_not_count() {
        assertFalse(hidesSystemBars(fullscreen, 714))
    }

    @Test
    fun an_app_with_its_bars_is_not() {
        val normal = fullscreen.lines().filterNot { "non-default-visibility" in it }.joinToString("\n")
        assertFalse(hidesSystemBars(normal, 713))
        // Hiding only the IME or the caption bar is not full screen.
        assertFalse(hidesSystemBars(fullscreen.replace("statusBars navigationBars captionBar", "ime captionBar"), 713))
    }

    @Test
    fun hiding_only_the_status_bar_is_not_a_full_screen_video() {
        // Samsung's Settings in a short window (800x395) hides its status bar and shows it again
        // at the whole screen's height: taken for a video, the launcher went full screen and back
        // every second. A video player hides both bars.
        assertFalse(hidesSystemBars(fullscreen.replace("statusBars navigationBars captionBar", "statusBars captionBar ime"), 713))
        assertFalse(hidesSystemBars(fullscreen.replace("statusBars navigationBars captionBar", "navigationBars"), 713))
    }

    // Android 13 lists each bar's requested visibility; Chrome's video player also sets the old flags.
    private val android13 = """
  Window #0 Window{50edc88 u0 com.android.chrome/com.google.android.apps.chrome.Main}:
    mDisplayId=4 rootTaskId=102 mSession=Session{76044a5 3047:u0a10117} mClient=android.os.BinderProxy@e0d802b
      fl=KEEP_SCREEN_ON LAYOUT_IN_SCREEN LAYOUT_INSET_DECOR SPLIT_TOUCH HARDWARE_ACCELERATED
      vsysui=LOW_PROFILE HIDE_NAVIGATION FULLSCREEN LAYOUT_HIDE_NAVIGATION IMMERSIVE_STICKY
    Requested visibilities: ITYPE_STATUS_BAR: invisible, ITYPE_NAVIGATION_BAR: invisible, ITYPE_CLIMATE_BAR: invisible
""".trimIndent()

    @Test
    fun android_13_says_it_with_each_bars_visibility() {
        val bars = android13.lines().filterNot { "vsysui=" in it }.joinToString("\n")
        assertTrue(hidesSystemBars(bars, 4))
        assertFalse(hidesSystemBars(bars, 3))
        assertFalse(hidesSystemBars(bars.replace(": invisible", ": visible"), 4))
        // The status bar alone hidden is no video.
        assertFalse(hidesSystemBars(bars.replace("ITYPE_NAVIGATION_BAR: invisible", "ITYPE_NAVIGATION_BAR: visible"), 4))
    }

    @Test
    fun the_old_system_ui_flags_say_it_on_any_version() {
        val flags = android13.lines().filterNot { "Requested visibilities" in it }.joinToString("\n")
        assertTrue(hidesSystemBars(flags, 4))
        // Laid out under the bars is not hiding them; whole flags only.
        assertFalse(hidesSystemBars(flags.replace("HIDE_NAVIGATION FULLSCREEN ", ""), 4))
        assertFalse(hidesSystemBars(flags.replace(" FULLSCREEN ", " LAYOUT_FULLSCREEN "), 4))
    }
}

