// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid;

import android.view.Surface;
import app.cardroid.ICarDisplayListener;

// The calls that need the shell user's rights, run by PrivilegedService in the app's helper.
interface ICarDisplay {
    // A display of the car shell rendering into `surface`; returns its display id. With `fill` its
    // apps fill it whatever shape they ask for (a portrait-only app too), where Android can.
    int createDisplay(in Surface surface, int width, int height, int densityDpi, boolean systemDecorations, boolean fill) = 1;
    void releaseDisplay(int displayId) = 2;
    // A touch on the car display (MotionEvent action, pointer ids and positions).
    void injectMotion(int displayId, int action, in int[] ids, in float[] xs, in float[] ys, long downTimeMs) = 3;
    void injectKey(int displayId, int keyCode, boolean down) = 4;
    // Powers the phone's own panel on or off without changing whether the phone sleeps.
    boolean setPanelOn(boolean on) = 5;
    // Shows the keyboard on the car display rather than on the phone.
    void showImeOn(int displayId) = 6;
    // Starts `component` (package/class) on the car display.
    boolean startOnDisplay(String component, int displayId) = 7;
    // The display group Android put the display in (0: the phone's own, which sleeps with it).
    int displayGroupOf(int displayId) = 8;
    // Where the key is: "<network handle> <address>" for the DHCP server of the local-only Wi-Fi
    // Android Auto opened (the app connects itself, bound to that network), or null.
    String findKey() = 9;
    // Lets the display draw into `surface` (the mirror shows) or nowhere (it does not: nothing is
    // composed or encoded); attaching makes Android draw the whole display again.
    void attachSurface(int displayId, in Surface surface) = 10;
    void detachSurface(int displayId) = 11;
    // Wakes the phone (its own display) as the wake-up key does; the car display wakes with it.
    void wakeUp() = 12;
    // A new size for a display (its app lays itself out again).
    void resizeDisplay(int displayId, int width, int height, int densityDpi) = 13;
    // Who hears about the apps on the displays (one listener; null to stop).
    void setListener(ICarDisplayListener listener) = 14;
    // Opens `uri` with `component` (package/class) on the display (a VIEW intent).
    boolean startViewOnDisplay(String component, String uri, int displayId) = 15;
    // Whether `pkg`'s window on the display asks to hide the system bars (a full-screen video).
    boolean hidesSystemBars(String pkg, int displayId) = 16;
    // The car screen `pkg` draws for Android Auto (a display it owns): id, width, height, and the
    // width and height of Android Auto's rail (0, 0 if unknown); empty if none.
    int[] carScreenOf(String pkg) = 17;
    // Pictures of display `sourceId` drawn into `surface` every `intervalMs` at most (0: as fast as
    // the phone can; a capture, as screencap takes); returns an id for attach/detach/releaseDisplay.
    int captureInto(int sourceId, in Surface surface, int width, int height, int intervalMs) = 20;
    // Capture `captureId` as fast as the phone can for `forMs` (someone is touching it).
    void hurryCapture(int captureId, int forMs) = 21;
    // The part of capture `captureId`'s picture a window shows (its pixels): Android Auto's
    // keyboard is drawn into it, shrunk to its width when wider.
    // keyboardWidth: the part of the keyboard's display its keys use (Android Auto lays them out
    // for the map's card), 0 for all of it.
    void captureView(int captureId, int left, int top, int right, int bottom, int keyboardWidth) = 22;
    // Android Auto's keyboard over capture `captureId`: width, height; empty while it is down.
    int[] captureKeyboard(int captureId) = 23;
    // Whether Android Auto draws its dashboard (cards beside or under the map) now.
    boolean androidAutoDashboard() = 24;
    // Android Auto's layout lines from its dump: its regions and its focusable windows.
    String androidAutoLayout() = 25;
    // Android Auto's dashboard drawn over capture `captureId` at this part of it (its pixels); an
    // empty part: none.
    void captureDashboard(int captureId, int left, int top, int right, int bottom) = 26;
    // The middle of the navigation app's icon on Android Auto's rail, in the rail's pixels
    // (x, y); empty when not found.
    int[] androidAutoNavIcon() = 27;
    // The middle of Android Auto's layout button on its rail (its split on or off), in the rail's
    // pixels (x, y); empty when not found.
    int[] androidAutoLayoutButton() = 28;
    // Starts `component` (package/class) on the display with an `action` on a `type` (no address):
    // the dialer's call history is a VIEW of the calls' type.
    boolean startTypedOnDisplay(String component, String action, String type, int displayId) = 29;
    // Starts Android's installer (`installer`, package/class) on the phone's own screen on Car
    // Droid's own APK, with Google Play named as installer: Android Auto lists Car Droid's car
    // app only then. The user confirms the update there.
    boolean startPlayInstall(String installer, String apk) = 30;
    // Every app icon along Android Auto's rail: count, then for each its middle (x, y) in the
    // rail's pixels and its picture as a `grid` x `grid` of average colours (ARGB, row by row).
    int[] androidAutoRailIcons(int grid) = 31;
    // The packages playing media now (a media session playing or buffering), as Android's media
    // controls see them: an app playing keeps its display on when it leaves the car's screen.
    String[] playingPackages() = 32;
    // Whether an app still has a task on the display (after a Back, which may have closed it):
    // asked directly, as Android before 14 never says a display went empty.
    boolean displayHasTasks(int displayId) = 33;
    // For the next moment Back does not close the app on the display at its last screen (false:
    // this Android cannot); Back the app itself handles works as ever.
    boolean keepOnBack(int displayId) = 34;
    // Ends the helper.
    void destroy() = 16777114;
}
