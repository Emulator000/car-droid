// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid

import android.app.Application
import app.cardroid.debug.AppLog

/**
 * The app's process starts: the log follows the user's debug logging choice from the first line,
 * and the phone screen leaves the recent apps whenever Car Droid is on the car.
 */
class CarDroidApp : Application() {
    override fun onCreate() {
        super.onCreate()
        AppLog.init(this)
        PhoneRecents.follow(this)
    }
}
