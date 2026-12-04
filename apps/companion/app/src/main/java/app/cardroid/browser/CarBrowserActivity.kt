// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.browser

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.PermissionRequest
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import androidx.webkit.UserAgentMetadata
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import app.cardroid.R
import app.cardroid.core.sites.chromeUserAgent
import app.cardroid.core.sites.desktopUserAgent
import app.cardroid.core.sites.keepsInside
import app.cardroid.shell.ShellBus
import app.cardroid.ui.CarDroidTheme

/**
 * The car browser for the streaming tiles, one instance per service (each its own task, keyed
 * by the site's address, so a service opened again comes back as it was): a WebView on the car
 * with no address bar, logins kept in the app and shared by every service, protected web video allowed (the WebView's own permission for it, nothing
 * else), and every page kept inside it, so a site cannot hand the user over to its app. It
 * offers the "Desktop site" choice every browser has. Back goes back a page; at the first page
 * it closes and the car shell shows what was there before.
 */
open class CarBrowserActivity : ComponentActivity() {
    /** On the phone, for signing in: the bar says so. */
    protected open val forSignIn = false

    private lateinit var web: WebView
    private lateinit var frame: FrameLayout
    private var fullscreen: View? = null
    private var title by mutableStateOf("")
    private var desktop by mutableStateOf(true)
    private var mobileUa = ""
    private var host = ""

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The desktop-site choice is kept per service (its host): some sites play only as phone sites.
        host = intent?.data?.host ?: ""
        desktop = prefs().getBoolean(DESKTOP + host, prefs().getBoolean(DESKTOP, true))
        web = WebView(this)
        mobileUa = web.settings.userAgentString
        with(web.settings) {
            javaScriptEnabled = true
            domStorageEnabled = true
            mediaPlaybackRequiresUserGesture = false
            useWideViewPort = true
            loadWithOverviewMode = true
            setSupportMultipleWindows(false)
        }
        applyAgent()
        if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
            // Sites that look for Chrome's own object find it; a protected video the WebView cannot
            // play is reported (the service then moves to Chrome's engine, here and from now on).
            WebViewCompat.addDocumentStartJavaScript(web, CHROME_OBJECT + PROTECTED_WATCH, setOf("*"))
            web.addJavascriptInterface(MediaBridge(), "CarDroidMedia")
        }
        // Debug builds: the pages can be inspected from a PC (chrome://inspect), to see why a site refuses.
        if (applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0) WebView.setWebContentsDebuggingEnabled(true)
        // The phone's password manager (Google, Samsung Pass) can fill sign-in forms.
        web.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_YES
        CookieManager.getInstance().setAcceptCookie(true)
        CookieManager.getInstance().setAcceptThirdPartyCookies(web, true)
        web.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) = !keepsInside(request.url.toString())

            override fun onPageFinished(view: WebView, url: String) {
                title = view.title ?: url
            }
        }
        web.webChromeClient = object : WebChromeClient() {
            override fun onPermissionRequest(request: PermissionRequest) {
                val allowed = request.resources.filter { it == PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID }
                if (allowed.isEmpty()) request.deny() else request.grant(allowed.toTypedArray())
            }

            override fun onShowCustomView(view: View, callback: CustomViewCallback) {
                fullscreen = view
                frame.addView(view, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
                // The video takes the whole car screen: the shell hides its sidebar.
                ShellBus.actions?.fullscreen(display.displayId, true)
            }

            override fun onHideCustomView() {
                fullscreen?.let { frame.removeView(it) }
                fullscreen = null
                ShellBus.actions?.fullscreen(display.displayId, false)
            }

            override fun onReceivedTitle(view: WebView, t: String?) {
                title = t ?: ""
            }
        }
        val bar = ComposeView(this).apply {
            setContent {
                CarDroidTheme(dark = true) {
                    Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
                        Row(
                            Modifier.fillMaxWidth().padding(start = 20.dp, end = 12.dp, top = 4.dp, bottom = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Text(
                                if (forSignIn) stringResource(R.string.car_browser_sign_in_title, title) else title,
                                style = MaterialTheme.typography.titleMedium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            TextButton(onClick = { web.reload() }) { Text(stringResource(R.string.car_browser_reload)) }
                            Text(stringResource(R.string.car_browser_desktop_site), style = MaterialTheme.typography.bodyMedium)
                            Switch(checked = desktop, onCheckedChange = {
                                desktop = it
                                prefs().edit { putBoolean(DESKTOP + host, it) }
                                applyAgent()
                                web.reload()
                            })
                        }
                    }
                }
            }
        }
        val column = android.widget.LinearLayout(this).apply {
            orientation = android.widget.LinearLayout.VERTICAL
            addView(bar, android.widget.LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(web, android.widget.LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        }
        frame = FrameLayout(this).apply { addView(column) }
        setContentView(frame)
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                when {
                    fullscreen != null -> web.webChromeClient?.onHideCustomView()
                    web.canGoBack() -> web.goBack()
                    else -> finish()
                }
            }
        })
        if (savedInstanceState == null) load(intent) else web.restoreState(savedInstanceState)
    }

    /** Called from the page: its protected video asked for more than the WebView's Widevine level. */
    private inner class MediaBridge {
        @android.webkit.JavascriptInterface
        fun refused() {
            runOnUiThread {
                val url = web.url ?: return@runOnUiThread
                if (host.isEmpty() || forSignIn) return@runOnUiThread
                SiteEngine.learnNeedsChrome(this@CarBrowserActivity, host)
                ShellBus.actions?.reopenInChrome(display.displayId, url)
                // Chrome's tab takes this place; this browser leaves once it is there.
                web.postDelayed({ finish() }, 1_500)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        load(intent)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        web.saveState(outState)
    }

    override fun onPause() {
        // Logins reach the disk at once: the other instance (car or phone) sees them.
        CookieManager.getInstance().flush()
        super.onPause()
    }

    override fun onDestroy() {
        CookieManager.getInstance().flush()
        web.destroy()
        super.onDestroy()
    }

    private fun load(intent: Intent?) {
        val url = intent?.dataString ?: return
        if (keepsInside(url)) web.loadUrl(url)
    }

    /**
     * The browser's identity, for compatibility: it presents itself as Chrome (user agent line,
     * client hints, `window.chrome`), since streaming sites serve only browsers they know; the
     * "Desktop site" switch then picks Chrome's desktop or phone identity, as Chrome's own does.
     * Protected video still goes through Widevine and the service's licence as in any browser.
     */
    private fun applyAgent() {
        web.settings.userAgentString = if (desktop) desktopUserAgent(mobileUa) else chromeUserAgent(mobileUa)
        if (WebViewFeature.isFeatureSupported(WebViewFeature.USER_AGENT_METADATA)) {
            val base = defaultMetadata ?: WebSettingsCompat.getUserAgentMetadata(web.settings).also { defaultMetadata = it }
            val brands = base.brandVersionList.map { b ->
                if ("WebView" in b.brand) {
                    UserAgentMetadata.BrandVersion.Builder().setBrand("Google Chrome").setMajorVersion(b.majorVersion).setFullVersion(b.fullVersion).build()
                } else {
                    b
                }
            }
            val builder = UserAgentMetadata.Builder(base).setBrandVersionList(brands)
            if (desktop) builder.setPlatform("Linux").setPlatformVersion("").setModel("").setMobile(false)
            WebSettingsCompat.setUserAgentMetadata(web.settings, builder.build())
        }
    }

    private var defaultMetadata: UserAgentMetadata? = null

    private fun prefs() = getSharedPreferences("car-browser", Context.MODE_PRIVATE)

    private companion object {
        const val CHROME_OBJECT = "if (!window.chrome) { window.chrome = { runtime: {}, app: { isInstalled: false } }; }"

        /** Reports Widevine requests that all fail within a few seconds (a successful one cancels it). */
        const val PROTECTED_WATCH = """
(function () {
  if (!navigator.requestMediaKeySystemAccess || window.__carDroidWatch) return;
  window.__carDroidWatch = true;
  var ok = false, reported = false, original = navigator.requestMediaKeySystemAccess.bind(navigator);
  navigator.requestMediaKeySystemAccess = function (keySystem, configs) {
    return original(keySystem, configs).then(function (access) { ok = true; return access; }, function (e) {
      if (keySystem.indexOf('widevine') >= 0) {
        setTimeout(function () { if (!ok && !reported && window.CarDroidMedia) { reported = true; CarDroidMedia.refused(); } }, 3000);
      }
      throw e;
    });
  };
})();
"""
        const val DESKTOP = "desktop-site"
    }
}
