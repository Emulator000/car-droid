// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.setup

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import java.io.File
import java.io.FileNotFoundException

/**
 * Car Droid's own APK, for Android's package installer: the step that installs it again with
 * Google Play recorded as its installer, so that Android Auto lists Car Droid's car app. The
 * manifest lets only holders of INSTALL_PACKAGES read it (the system installer, the shell);
 * the file is the app's own, already world-readable APK, and nothing else is served.
 */
class OwnApkProvider : ContentProvider() {
    override fun onCreate() = true

    override fun getType(uri: Uri): String? = if (isOwnApk(uri)) APK_TYPE else null

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        if (!isOwnApk(uri) || mode != "r") throw FileNotFoundException(uri.toString())
        return ParcelFileDescriptor.open(apk(), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun query(uri: Uri, p: Array<out String>?, s: String?, a: Array<out String>?, o: String?): Cursor? {
        if (!isOwnApk(uri)) return null
        return MatrixCursor(arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)).apply {
            addRow(arrayOf<Any>(FILE, apk().length()))
        }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, s: String?, a: Array<out String>?) = 0
    override fun update(uri: Uri, v: ContentValues?, s: String?, a: Array<out String>?) = 0

    private fun apk() = File(requireNotNull(context).applicationInfo.sourceDir)

    private fun isOwnApk(uri: Uri) = uri.authority == AUTHORITY && uri.path == "/$FILE"

    companion object {
        const val AUTHORITY = "app.cardroid.apk"
        const val FILE = "car-droid.apk"
        const val APK_TYPE = "application/vnd.android.package-archive"
        const val URI_STRING = "content://$AUTHORITY/$FILE"
        val URI: Uri = Uri.parse(URI_STRING)
    }
}
