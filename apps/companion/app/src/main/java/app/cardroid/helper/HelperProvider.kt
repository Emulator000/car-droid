// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.helper

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.net.Uri
import android.os.Binder
import android.os.Bundle
import android.os.Process
import app.cardroid.ICarDisplay
import app.cardroid.stream.ServiceChoice

/** Receives the helper's interface; only the shell user or root may hand one over. */
class HelperProvider : ContentProvider() {
    override fun call(method: String, arg: String?, extras: Bundle?): Bundle? {
        val caller = Binder.getCallingUid()
        if (caller != Process.SHELL_UID && caller != Process.ROOT_UID) throw SecurityException("not the helper")
        if (method == HelperMain.METHOD) {
            extras?.getBinder(HelperMain.KEY_BINDER)?.let { Helper.attach(ICarDisplay.Stub.asInterface(it), it) }
            // The helper put the app on the temporary allowlist first, so a start from here works.
            context?.let { ServiceChoice.startIfWanted(it, "helper") }
        }
        return Bundle()
    }

    override fun onCreate() = true
    override fun query(uri: Uri, p: Array<out String>?, s: String?, a: Array<out String>?, o: String?): Cursor? = null
    override fun getType(uri: Uri): String? = null
    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, s: String?, a: Array<out String>?) = 0
    override fun update(uri: Uri, v: ContentValues?, s: String?, a: Array<out String>?) = 0
}
