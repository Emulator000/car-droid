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
 * manifest lets only holders of INSTALL_PACKAGES read it (the system installer, the shell). It
 * serves the app's own, already world-readable APK, and a newer Car Droid that SelfUpdate
 * downloaded and checked; nothing else.
 */
class OwnApkProvider : ContentProvider() {
    override fun onCreate() = true

    override fun getType(uri: Uri): String? = if (fileOf(uri) != null) APK_TYPE else null

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        val file = fileOf(uri)?.takeIf { mode == "r" && it.exists() } ?: throw FileNotFoundException(uri.toString())
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun query(uri: Uri, p: Array<out String>?, s: String?, a: Array<out String>?, o: String?): Cursor? {
        val file = fileOf(uri) ?: return null
        return MatrixCursor(arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)).apply {
            addRow(arrayOf<Any>(file.name, file.length()))
        }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, s: String?, a: Array<out String>?) = 0
    override fun update(uri: Uri, v: ContentValues?, s: String?, a: Array<out String>?) = 0

    private fun apk() = File(requireNotNull(context).applicationInfo.sourceDir)

    /** The app's own APK, or the update it downloaded and checked (SelfUpdate); nothing else. */
    private fun fileOf(uri: Uri): File? = when {
        uri.authority != AUTHORITY -> null
        uri.path == "/$FILE" -> apk()
        uri.path == "/$UPDATE_FILE" -> updateFile(requireNotNull(context))
        else -> null
    }

    companion object {
        const val AUTHORITY = "app.cardroid.apk"
        const val FILE = "car-droid.apk"
        const val APK_TYPE = "application/vnd.android.package-archive"
        const val URI_STRING = "content://$AUTHORITY/$FILE"
        val URI: Uri = Uri.parse(URI_STRING)

        /** A newer Car Droid from GitHub, downloaded and checked by SelfUpdate. */
        const val UPDATE_FILE = "car-droid-update.apk"
        val UPDATE_URI: Uri = Uri.parse("content://$AUTHORITY/$UPDATE_FILE")

        fun updateFile(context: android.content.Context) = File(File(context.filesDir, "update"), UPDATE_FILE)
    }
}
