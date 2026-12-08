// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class ShellPolicyTest {
    private val g = Geometry(1280, 720, 160, Side.LEFT)
    private val maps = "com.google.android.apps.maps"
    private val youtube = "com.google.android.youtube"
    private val spotify = "com.spotify.music"

    private fun ShellPolicy.slotOf(pkg: String) = running().single { it.pkg == pkg }.slot

    @Test
    fun opening_an_app_beside_navigation_splits_by_itself() {
        val p = ShellPolicy(g)
        val m = p.open(maps, navigation = true)
        assertEquals(Area.Single(m), p.area)
        val y = p.open(youtube, navigation = false)
        // The map, a landscape picture, takes the larger side; a phone app fits the narrower one.
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
        // The other way round too: navigation joins a film on the driver's side.
        val q = ShellPolicy(g)
        val film = q.open(youtube, navigation = false)
        val nav = q.open(maps, navigation = true)
        assertEquals(Area.Split(driver = nav, other = film, share = 0.66f), q.area)
    }

    @Test
    fun the_split_holds_the_last_two_apps_opened() {
        val p = ShellPolicy(g)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
        // Spotify takes the place of the map (opened longer ago); YouTube stays where it was.
        val s = p.open(spotify, navigation = false)
        assertEquals(Area.Split(driver = s, other = y, share = 0.5f), p.area)
        assertEquals(listOf(spotify, youtube, maps), p.running().map { it.pkg })
        assertEquals(listOf(true, true, false), p.running().map { it.visible })
        // The map again takes the place of YouTube (now the older of the two), with its larger share.
        assertEquals(m, p.open(maps, navigation = true))
        assertEquals(Area.Split(driver = s, other = m, share = 0.34f), p.area)
        // Opening an app already on show changes nothing and starts no other copy.
        assertEquals(s, p.open(spotify, navigation = false))
        assertEquals(Area.Split(driver = s, other = m, share = 0.34f), p.area)
        // Without a split an app simply takes the whole area.
        val q = ShellPolicy(g)
        q.open(youtube, navigation = false)
        val sp = q.open(spotify, navigation = false)
        assertEquals(Area.Single(sp), q.area)
    }

    @Test
    fun closing_an_app_falls_back() {
        val p = ShellPolicy(g)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        p.closed(y)
        assertEquals(Area.Single(m), p.area)
        p.closed(m)
        assertEquals(Area.Launcher, p.area)
        assertEquals(emptyList<Running>(), p.running())
        // An app closing out of sight changes nothing on screen.
        val q = ShellPolicy(g)
        val a = q.open(youtube, navigation = false)
        val b = q.open(spotify, navigation = false)
        q.closed(a)
        assertEquals(Area.Single(b), q.area)
    }

    @Test
    fun home_shows_the_launcher_and_keeps_the_apps() {
        val p = ShellPolicy(g)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        p.home()
        assertEquals(Area.Launcher, p.area)
        assertEquals(listOf(youtube, maps), p.running().map { it.pkg })
        assertEquals(listOf(false, false), p.running().map { it.visible })
        // Back from Home: the sidebar's icon brings the split back.
        p.open(youtube, navigation = false)
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
    }

    @Test
    fun fullscreen_video_covers_the_whole_screen_and_returns() {
        val p = ShellPolicy(g)
        val y = p.open(youtube, navigation = false)
        p.fullscreen(y, true)
        assertEquals(Area.Fullscreen(y), p.area)
        // The sidebar is gone: the app takes every pixel of the car screen.
        assertEquals(listOf(Target.Shell, Target.App(y)), layers(g, p.area).map { it.target })
        assertEquals(Box(0, 0, 1280, 720), layers(g, p.area).last().box)
        p.fullscreen(y, false)
        assertEquals(Area.Single(y), p.area)
        // Only an app on screen can go full screen, and closing it leaves full screen.
        p.fullscreen(99, true)
        assertEquals(Area.Single(y), p.area)
        p.fullscreen(y, true)
        p.closed(y)
        assertEquals(Area.Launcher, p.area)
        // Home leaves full screen too.
        val s = p.open(spotify, navigation = false)
        p.fullscreen(s, true)
        p.home()
        assertEquals(Area.Launcher, p.area)
    }

    @Test
    fun full_screen_keeps_a_split_over_the_whole_screen() {
        val p = ShellPolicy(g)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        // The film's full screen (its own button or the rail's): the rail goes, navigation stays beside it.
        p.fullscreen(y, true)
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f, fullscreen = true), p.area)
        assertEquals(true, p.area.isFullscreen)
        assertEquals(listOf(true, true), p.running().map { it.visible })
        val l = layers(g, p.area)
        assertEquals(listOf(Target.Shell, Target.App(m), Target.App(y), Target.Divider), l.map { it.target })
        assertEquals(Box(0, 0, 840, 720), l[1].box)
        assertEquals(Box(848, 0, 1280, 720), l[2].box)
        assertEquals(y, p.fullscreenCandidate())
        // Its size changes there as anywhere, and stays once the rail is back.
        p.moveSplit(left = true)
        p.fullscreen(y, false)
        val back = p.area as Area.Split
        assertEquals(Triple(m, y, false), Triple(back.driver, back.other, back.fullscreen))
        assertEquals(0.6f, back.share, 0.001f)
        // An app opened leaves full screen, as one of the two closing does.
        p.fullscreen(y, true)
        val s = p.open(spotify, navigation = false)
        assertEquals(false, p.area.isFullscreen)
        p.fullscreen(s, true)
        assertEquals(true, p.area.isFullscreen)
        p.closed(y)
        assertEquals(Area.Single(s), p.area)
    }

    @Test
    fun a_full_screen_split_too_narrow_for_two_shows_the_app_in_front_full_screen() {
        val p = ShellPolicy(card)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        assertEquals(Area.Single(y), p.area)
        // Not even the rail's place makes room for two: the film alone, full screen.
        p.fullscreen(y, true)
        assertEquals(Area.Fullscreen(y), p.area)
        // The whole area again: the split, still full screen.
        p.resize(wide)
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f, fullscreen = true), p.area)
        p.resize(card)
        p.fullscreen(y, false)
        assertEquals(Area.Single(y), p.area)
        p.resize(wide)
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
    }

    @Test
    fun the_sidebars_full_screen_takes_the_app_in_front() {
        val p = ShellPolicy(g)
        assertEquals(null, p.fullscreenCandidate(), "nothing on screen")
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        // In a split the app beside navigation is the one to watch.
        assertEquals(y, p.fullscreenCandidate())
        p.toggleFloat()
        assertEquals(y, p.fullscreenCandidate(), "the film under the floating map")
        p.home()
        assertEquals(null, p.fullscreenCandidate())
        p.open(maps, navigation = true)
        assertEquals(m, p.fullscreenCandidate(), "navigation alone")
    }

    @Test
    fun split_and_float_toggle() {
        val p = ShellPolicy(g)
        val a = p.open(youtube, navigation = false)
        val b = p.open(spotify, navigation = false)
        // Two ordinary apps: the one in front goes beside the previous one, half and half.
        p.toggleSplit()
        assertEquals(Area.Split(driver = a, other = b, share = 0.5f), p.area)
        p.toggleSplit()
        // Leaving the split keeps the app on the left.
        assertEquals(Area.Single(a), p.area)
        // The split was turned off: the map opens alone; the split button puts it beside the film.
        val m = p.open(maps, navigation = true)
        assertEquals(Area.Single(m), p.area)
        p.toggleSplit()
        // With navigation running, float puts it over the app in front, docked back by the same button.
        assertEquals(Area.Split(driver = m, other = a, share = 0.66f), p.area)
        p.toggleFloat()
        val (x, y) = floatingStart(g)
        assertEquals(Area.Floating(base = a, floating = m, x = x, y = y), p.area)
        p.moveFloating(100, -50)
        assertEquals(Area.Floating(base = a, floating = m, x = x + 100, y = y - 50), p.area)
        p.moveFloating(10_000, 0)
        assertEquals(clampFloating(g, 10_000, y - 50).first, (p.area as Area.Floating).x)
        p.toggleFloat()
        assertEquals(Area.Split(driver = m, other = a, share = 0.66f), p.area)
    }

    @Test
    fun a_small_map_touched_expands_to_the_whole_area() {
        val p = ShellPolicy(g)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
        // As in Android Auto: the map's card, touched, opens the full map.
        p.expand(m)
        assertEquals(Area.Single(m), p.area)
        // The split button gives the split back.
        p.toggleSplit()
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
        // From the floating window too.
        p.toggleFloat()
        p.expand(m)
        assertEquals(Area.Single(m), p.area)
        // An app already in the whole area, or not on show, changes nothing.
        p.expand(m)
        assertEquals(Area.Single(m), p.area)
        p.expand(y)
        assertEquals(Area.Single(m), p.area)
    }

    @Test
    fun a_rail_tap_on_an_app_in_the_split_swaps_the_sides() {
        val p = ShellPolicy(g)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
        // The film goes to the driver's side, the map to the other: still split, the map keeping
        // its larger share there; the rail lists the apps as they sit, from the left.
        assertEquals(true, p.swap(y))
        assertEquals(Area.Split(driver = y, other = m, share = 0.34f), p.area)
        assertEquals(listOf(youtube, maps), p.running().filter { it.visible }.map { it.pkg })
        // And back.
        assertEquals(true, p.swap(m))
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
        assertEquals(listOf(maps, youtube), p.running().filter { it.visible }.map { it.pkg })
        // An app not in a split is not swapped: the caller opens it.
        val q = ShellPolicy(g)
        val alone = q.open(spotify, navigation = false)
        assertEquals(false, q.swap(alone))
    }

    @Test
    fun leaving_the_split_keeps_the_app_on_the_left() {
        val p = ShellPolicy(g)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        // The film was opened last, but the map sits on the left: the map stays.
        p.toggleSplit()
        assertEquals(Area.Single(m), p.area)
        // Swapped, the film sits on the left: the film stays.
        val q = ShellPolicy(g)
        q.open(maps, navigation = true)
        val film = q.open(youtube, navigation = false)
        q.swap(film)
        q.toggleSplit()
        assertEquals(Area.Single(film), q.area)
    }

    @Test
    fun a_split_turned_off_stays_off_for_navigation_too() {
        val p = ShellPolicy(g)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        p.toggleSplit()
        assertEquals(Area.Single(m), p.area)
        // The film from the rail: alone.
        p.open(youtube, navigation = false)
        assertEquals(Area.Single(y), p.area)
        // The map from the rail: alone too, until the user splits again.
        p.open(maps, navigation = true)
        assertEquals(Area.Single(m), p.area)
        // Split again by the button: apps once more open beside navigation.
        p.toggleSplit()
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
        p.home()
        p.open(youtube, navigation = false)
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
        // A map card touched opens the full map; the split stays on for the next app.
        p.expand(m)
        p.open(youtube, navigation = false)
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
    }

    @Test
    fun the_app_in_front_is_the_last_one_opened_on_show() {
        val p = ShellPolicy(g)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        // The film sits on the right of the split, but it was opened last: Back goes to it.
        assertEquals(y, p.front())
        p.swap(m)
        assertEquals(y, p.front(), "a swap moves sides, not which app is in front")
        p.open(maps, navigation = true)
        assertEquals(m, p.front())
        assertEquals(null, ShellPolicy(g).front())
    }

    @Test
    fun close_all_leaves_only_the_launcher() {
        val p = ShellPolicy(g)
        p.open(maps, navigation = true)
        p.open(youtube, navigation = false)
        p.closeAll()
        assertEquals(Area.Launcher, p.area)
        assertEquals(emptyList<Running>(), p.running())
        // Opened again, an app takes the whole area: no split is waiting.
        val s = p.open(spotify, navigation = false)
        assertEquals(Area.Single(s), p.area)
    }

    // Inside Android Auto: its whole app area, and its split's card beside the media card.
    private val wide = Geometry(1190, 700, 280, Side.LEFT, railDp = COMPACT_RAIL_DP)
    private val card = Geometry(770, 700, 280, Side.LEFT, railDp = COMPACT_RAIL_DP)

    @Test
    fun a_split_too_narrow_shows_its_app_in_front_until_the_area_widens() {
        val p = ShellPolicy(wide)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        val split = Area.Split(driver = m, other = y, share = 0.66f)
        assertEquals(split, p.area)
        // Android Auto's split leaves too little room for two apps: YouTube, the app in front, alone.
        p.resize(card)
        assertEquals(false, p.splitFits())
        assertEquals(Area.Single(y), p.area)
        assertEquals(listOf(youtube to true, maps to false), p.running().map { it.pkg to it.visible })
        // Its whole area again: the same split.
        p.resize(wide)
        assertEquals(split, p.area)
    }

    @Test
    fun in_a_narrow_area_the_rail_shows_the_other_app_and_the_split_button_waits() {
        val p = ShellPolicy(wide)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        p.resize(card)
        // The split button cannot make two apps fit.
        p.toggleSplit()
        assertEquals(Area.Single(y), p.area)
        // A rail tap on the map, hidden half of the split: no swap, it opens and comes in front.
        assertEquals(false, p.swap(m))
        assertEquals(m, p.open(maps, navigation = true))
        assertEquals(Area.Single(m), p.area)
        // Wide again: the split, as it was.
        p.resize(wide)
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
    }

    @Test
    fun an_app_opened_in_a_narrow_area_shows_alone_and_joins_the_split_later() {
        val p = ShellPolicy(card)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        assertEquals(Area.Single(y), p.area)
        p.resize(wide)
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
    }

    @Test
    fun a_dragged_split_size_is_remembered_and_mirrored_when_the_sides_swap() {
        val p = ShellPolicy(wide)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        // A split starts at Android Auto's sizes; the map dragged to 45%.
        assertEquals(Area.Split(driver = m, other = y, share = 0.66f), p.area)
        p.resizeSplit(0.45f)
        assertEquals(0.45f, p.savedShare)
        // Through Android Auto's narrow card and back, the size stays.
        p.resize(card)
        p.resize(wide)
        assertEquals(Area.Split(driver = m, other = y, share = 0.45f), p.area)
        // The sides swapped: mirrored, each app keeps its width.
        assertEquals(true, p.swap(y))
        assertEquals(y, (p.area as Area.Split).driver)
        assertEquals(0.55f, (p.area as Area.Split).share, 0.0001f)
        // A new split takes the saved size: navigation beside YouTube keeps its 45%.
        val q = ShellPolicy(wide).apply { savedShare = 0.45f }
        val film = q.open(youtube, navigation = false)
        val nav = q.open(maps, navigation = true)
        assertEquals(Area.Split(driver = nav, other = film, share = 0.45f), q.area)
        // Dragged with navigation on the other side, it is saved as navigation's share.
        q.swap(film)
        q.resizeSplit(0.7f)
        assertEquals(0.3f, q.savedShare!!, 0.0001f)
        // Nothing to resize without a split.
        val r = ShellPolicy(wide)
        val alone = r.open(youtube, navigation = false)
        r.resizeSplit(0.3f)
        assertEquals(Area.Single(alone), r.area)
        assertEquals(null, r.savedShare)
    }

    @Test
    fun a_full_screen_app_keeps_the_window_floating_over_it() {
        val p = ShellPolicy(g)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        p.toggleFloat()
        val floating = p.area as Area.Floating
        assertEquals(y to m, floating.base to floating.floating)
        // YouTube's own full screen (a film): the map stays floating over it.
        p.fullscreen(y, true)
        assertEquals(Area.Fullscreen(y, m, floating.x, floating.y), p.area)
        assertEquals(listOf(true, true), p.running().map { it.visible })
        // Moved over the film, it comes back where it was moved to.
        p.nextFloatingCorner()
        val moved = p.area as Area.Fullscreen
        p.fullscreen(y, false)
        assertEquals(Area.Floating(y, m, moved.x, moved.y), p.area)
        // The floating app going full screen itself shows alone.
        p.fullscreen(m, true)
        assertEquals(Area.Fullscreen(m), p.area)
    }

    @Test
    fun a_tap_on_the_handle_takes_the_window_round_its_four_corners() {
        val p = ShellPolicy(g)
        p.open(maps, navigation = true)
        p.open(youtube, navigation = false)
        p.toggleFloat()
        val start = (p.area as Area.Floating).let { it.x to it.y }
        val places = (1..4).map { p.nextFloatingCorner(); (p.area as Area.Floating).let { it.x to it.y } }
        // Four different places, then back to the start.
        assertEquals(4, places.toSet().size)
        assertEquals(start, places.last())
    }

    @Test
    fun the_split_arrows_move_the_divider_a_tenth_and_the_size_is_remembered() {
        val p = ShellPolicy(g)
        p.open(maps, navigation = true)
        p.open(youtube, navigation = false)
        assertEquals(0.66f, (p.area as Area.Split).share)
        // Navigation on the left: the left arrow narrows it.
        p.moveSplit(left = true)
        assertEquals(0.6f, (p.area as Area.Split).share, 0.001f)
        p.moveSplit(left = true)
        assertEquals(0.5f, (p.area as Area.Split).share, 0.001f)
        p.moveSplit(left = false)
        assertEquals(0.6f, (p.area as Area.Split).share, 0.001f)
        assertEquals(0.6f, p.savedShare!!, 0.001f)
    }

    @Test
    fun closing_the_window_over_a_full_screen_app_keeps_that_app_full_screen() {
        val p = ShellPolicy(g)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        p.toggleFloat()
        p.fullscreen(y, true)
        p.closed(m)
        assertEquals(Area.Fullscreen(y), p.area)
        // Leaving full screen shows it alone.
        p.fullscreen(y, false)
        assertEquals(Area.Single(y), p.area)
    }

    @Test
    fun a_saved_layout_puts_two_open_apps_side_by_side_at_its_size() {
        val p = ShellPolicy(g)
        val y = p.open(youtube, navigation = false)
        val m = p.open(maps, navigation = true)
        val s = p.open(spotify, navigation = false)
        // Splitting turned off first: a layout splits all the same.
        p.toggleSplit()
        p.home()
        assertEquals(true, p.arrange(driver = m, other = y, share = 0.4f))
        assertEquals(Area.Split(driver = m, other = y, share = 0.4f), p.area)
        // The film is the app in front; the size the user dragged to stays theirs.
        assertEquals(y, p.front())
        assertEquals(listOf(maps to true, youtube to true, spotify to false), p.running().map { it.pkg to it.visible })
        assertEquals(null, p.savedShare)
        // From full screen too; an app not open, or the same app twice, changes nothing.
        p.fullscreen(y, true)
        assertEquals(true, p.arrange(driver = y, other = s, share = 0.02f))
        assertEquals(Area.Split(driver = y, other = s, share = ShellPolicy.MIN_LAYOUT_SHARE), p.area)
        assertEquals(false, p.arrange(driver = m, other = 99, share = 0.5f))
        assertEquals(false, p.arrange(driver = m, other = m, share = 0.5f))
        assertEquals(Area.Split(driver = y, other = s, share = ShellPolicy.MIN_LAYOUT_SHARE), p.area)
    }

    @Test
    fun a_saved_layout_too_wide_for_the_area_shows_the_app_to_watch() {
        val p = ShellPolicy(card)
        val m = p.open(maps, navigation = true)
        val y = p.open(youtube, navigation = false)
        p.open(maps, navigation = true)
        p.arrange(driver = m, other = y, share = 0.4f)
        assertEquals(Area.Single(y), p.area)
        p.resize(wide)
        assertEquals(Area.Split(driver = m, other = y, share = 0.4f), p.area)
    }
}
