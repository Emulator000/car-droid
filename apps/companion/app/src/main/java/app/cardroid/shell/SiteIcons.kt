// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.shell

import app.cardroid.debug.AppLog
import android.content.Context
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.core.graphics.drawable.toBitmap
import app.cardroid.core.sites.StreamingSite
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/**
 * A streaming service's icon: its Android app's own icon when the app is on the phone, else
 * the site's icon, fetched once for every listed service (the same requests on every phone,
 * so they say nothing about which apps it has) and kept in the app's files.
 */
object SiteIcons {
    private const val TAG = "cardroid-car-shell"

    fun load(context: Context, site: StreamingSite, px: Int): ImageBitmap? {
        val pm = context.packageManager
        for (pkg in site.packages) {
            val icon = runCatching { pm.getApplicationIcon(pkg) }.getOrNull() ?: continue
            return icon.toBitmap(px, px).asImageBitmap()
        }
        val host = Uri.parse(site.url).host ?: return null
        val file = File(File(context.filesDir, "site-icons").apply { mkdirs() }, "$host.png")
        if (!file.exists()) fetch(host, file)
        return runCatching { BitmapFactory.decodeFile(file.path)?.asImageBitmap() }.getOrNull()
    }

    private fun fetch(host: String, file: File) {
        runCatching {
            val url = URL("https://www.google.com/s2/favicons?domain=$host&sz=128")
            val c = url.openConnection() as HttpURLConnection
            c.connectTimeout = 5_000
            c.readTimeout = 5_000
            c.inputStream.use { input -> File(file.path + ".part").outputStream().use { input.copyTo(it) } }
            File(file.path + ".part").renameTo(file)
        }.onFailure { AppLog.i(TAG) { "no icon for $host: ${it.message}" } }
    }
}
