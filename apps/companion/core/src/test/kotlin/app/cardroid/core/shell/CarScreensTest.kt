// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

class CarScreensTest {
    // Lines of `dumpsys display` with Android Auto connected (ids made up).
    private val dump = """
  Display 0:
    mDisplayId=0
    mPrimaryDisplayDevice=Built-in Screen(local:4619827259835644672)
    mBaseDisplayInfo=DisplayInfo{"Built-in Screen", displayId 0, displayGroupId 0, real 1080 x 2400, largest app 2400 x 2400
  Display 710:
    mDisplayId=710
    mPrimaryDisplayDevice=Dashboard(virtual:com.google.android.projection.gearhead,10225,Dashboard,703)
    mBaseDisplayInfo=DisplayInfo{"Dashboard", displayId 710, displayGroupId 0, FLAG_PRIVATE, real 410 x 700, largest app 410 x 700
  Display 711:
    mDisplayId=711
    mLayerStack=711
    mPrimaryDisplayDevice=com.google.android.apps.maps/trq(virtual:com.google.android.apps.maps,10254,com.google.android.apps.maps/trq,704)
    mBaseDisplayInfo=DisplayInfo{"com.google.android.apps.maps/trq", displayId 711, displayGroupId 0, FLAG_PRIVATE, FLAG_PRESENTATION, real 1190 x 700, largest app 1190 x 700
  Display 724:
    mDisplayId=724
    mPrimaryDisplayDevice=Car Droid(virtual:com.android.shell,2000,Car Droid,709)
    mBaseDisplayInfo=DisplayInfo{"Car Droid", displayId 724, displayGroupId 129, real 1184 x 704, largest app 1184 x 704
""".trimIndent()

    @Test
    fun a_navigation_apps_own_display_is_its_car_screen() {
        assertEquals(CarScreen(711, 1190, 700), carScreenOf(dump, "com.google.android.apps.maps"))
    }

    @Test
    fun surfaceflinger_names_the_display_screencap_needs() {
        // As `dumpsys SurfaceFlinger --display-id` lists them.
        val sf = """
Display 4619827259835644672 (HWC display 0): port=0 pnpId=GGL screenPartStatus=UNSUPPORTED displayName=""
Display 11529215048833272108 (Virtual display): displayName="GhostActivityDisplay:ComponentInfo{com.google.android.apps.maps/x}"
Display 11529215049274052154 (Virtual display): displayName="com.google.android.apps.maps/trq"
""".trimIndent()
        assertEquals("11529215049274052154", surfaceFlingerIdOf(sf, "com.google.android.apps.maps/trq"))
        assertNull(surfaceFlingerIdOf(sf, "Dashboard"))
        // And the display's name comes from `dumpsys display`.
        assertEquals("com.google.android.apps.maps/trq", displayNameOf(dump, 711))
    }

    @Test
    fun a_car_screen_android_auto_switched_off_is_not_a_map() {
        // With Car Droid as Android Auto's navigation app, Maps' display stays but Android Auto
        // stops drawing it ("state OFF"): showing it gives a blank window.
        // Maps stays listed in the launcher; only opening it needs a drawn map.
        val off = dump.replace("real 1190 x 700, largest app 1190 x 700", "real 1190 x 700, largest app 1190 x 700, state OFF")
        assertEquals(CarScreen(711, 1190, 700, drawn = false), carScreenOf(off, "com.google.android.apps.maps"))
        val on = dump.replace("real 1190 x 700, largest app 1190 x 700", "real 1190 x 700, largest app 1190 x 700, state ON")
        assertEquals(CarScreen(711, 1190, 700, drawn = true), carScreenOf(on, "com.google.android.apps.maps"))
    }

    @Test
    fun apps_without_a_display_of_their_own_have_none() {
        assertNull(carScreenOf(dump, "com.waze"))
        // Our own displays (the shell's, owned by the helper) are not car screens of anyone.
        assertNull(carScreenOf(dump, "app.cardroid"))
    }
}
