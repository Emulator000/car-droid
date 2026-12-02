// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from scrcpy's FakeContext (server/src/main/java/com/genymobile/scrcpy/FakeContext.java,
// tag v5.0.1, commit a60891a): Copyright (C) 2018 Genymobile, Copyright (C) 2018-2026 Romain
// Vimont, Licensed under the Apache License, Version 2.0.
package app.cardroid.privileged

import android.content.AttributionSource
import android.content.Context
import android.content.ContextWrapper
import android.os.Build
import android.os.Process

/**
 * The context the app's helper hands to system managers. The helper runs as the shell
 * user, and Android checks that a caller's package belongs to its uid, so it presents itself
 * as the shell's package, as scrcpy's server does.
 */
class ShellContext(base: Context) : ContextWrapper(base) {
    override fun getPackageName(): String = SHELL_PACKAGE

    override fun getOpPackageName(): String = SHELL_PACKAGE

    override fun getAttributionSource(): AttributionSource =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            AttributionSource.Builder(Process.SHELL_UID).setPackageName(SHELL_PACKAGE).build()
        } else {
            super.getAttributionSource()
        }

    override fun getApplicationContext(): Context = this

    companion object {
        const val SHELL_PACKAGE = "com.android.shell"
    }
}
