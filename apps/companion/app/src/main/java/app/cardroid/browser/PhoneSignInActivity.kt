// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.browser

/**
 * The car browser on the phone's own screen, to sign in to a streaming service with the
 * phone's keyboard and password manager: same storage as the car's, so the car is signed in.
 * A task of its own, so it never takes a service off the car.
 */
class PhoneSignInActivity : CarBrowserActivity() {
    override val forSignIn = true
}
