// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.car

import android.content.Intent
import android.content.pm.ApplicationInfo
import androidx.car.app.CarAppService
import androidx.car.app.CarContext
import androidx.car.app.Screen
import androidx.car.app.Session
import androidx.car.app.model.Action
import androidx.car.app.model.MessageTemplate
import androidx.car.app.model.Template
import androidx.car.app.validation.HostValidator
import app.cardroid.R
import app.cardroid.stream.CarDisplayService

/**
 * The app's tile in Android Auto's own app grid: opening it takes the car to the phone apps (the
 * key switches its screen to the car shell), with no corner gesture and no phone in hand.
 * Android Auto lists it from the Play Store, or from an APK with its own developer setting
 * "Unknown sources" on.
 */
class PhoneAppsCarAppService : CarAppService() {
    override fun createHostValidator(): HostValidator =
        if (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0) {
            HostValidator.ALLOW_ALL_HOSTS_VALIDATOR
        } else {
            HostValidator.Builder(applicationContext).addAllowedHosts(androidx.car.app.R.array.hosts_allowlist_sample).build()
        }

    override fun onCreate() {
        super.onCreate()
        // Android Auto bound the tile: its "Unknown sources" is on (the setup guide's optional step).
        app.cardroid.setup.SetupPrefs.markAndroidAutoTile(this)
    }

    override fun onCreateSession(): Session = object : Session() {
        override fun onCreateScreen(intent: Intent): Screen = SwitchScreen(carContext)
    }
}

/** Asks the key for the phone apps at once, and offers it again when Android Auto comes back here. */
private class SwitchScreen(car: CarContext) : Screen(car) {
    init {
        switch()
    }

    private fun switch() {
        runCatching { CarDisplayService.start(carContext, CarDisplayService.ACTION_MIRROR) }
    }

    override fun onGetTemplate(): Template = MessageTemplate.Builder(carContext.getString(R.string.car_phone_apps_opening))
        .setTitle(carContext.getString(R.string.car_phone_apps))
        .setHeaderAction(Action.APP_ICON)
        .addAction(Action.Builder().setTitle(carContext.getString(R.string.car_phone_apps_open_again)).setOnClickListener { switch() }.build())
        .build()
}
