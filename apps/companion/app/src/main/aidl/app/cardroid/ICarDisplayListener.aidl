// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid;

// What the helper's virtual device reports about the apps on the car's displays.
oneway interface ICarDisplayListener {
    // `component` (package/class) is now in front on `displayId`.
    void onTopActivity(int displayId, String component) = 1;
    // Nothing runs on `displayId` any more (its app closed, or moved to the phone).
    void onDisplayEmpty(int displayId) = 2;
}
