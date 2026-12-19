package com.voiscrption.app

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.View
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  companion object {
    /** The window was closed for good while the process stayed (the floating dot kept it running). */
    @Volatile private var windowGone = false
    @Volatile var instance: MainActivity? = null
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    if (windowGone) {
      // The app's page cannot be attached to a new window in this process: start again in a fresh one.
      super.onCreate(savedInstanceState)
      startActivity(Intent(this, Restart::class.java).putExtra("pid", android.os.Process.myPid()).setData(intent.data))
      finish()
      Handler(Looper.getMainLooper()).postDelayed({ android.os.Process.killProcess(android.os.Process.myPid()) }, 150)
      return
    }
    super.onCreate(savedInstanceState)
    instance = this
    fitScreen()
    if (savedInstanceState == null) openLink(intent)
    // Voice typing and recordings need the microphone, and Android 13 and newer ask before an app may show
    // notifications (the dot, a new version). Android remembers the answers.
    val wanted = mutableListOf(Manifest.permission.RECORD_AUDIO)
    if (Build.VERSION.SDK_INT >= 33) wanted += Manifest.permission.POST_NOTIFICATIONS
    val missing = wanted.filter { ContextCompat.checkSelfPermission(this, it) != PackageManager.PERMISSION_GRANTED }
    if (missing.isNotEmpty()) ActivityCompat.requestPermissions(this, missing.toTypedArray(), 1)
  }

  override fun onResume() {
    super.onResume()
    // The dot comes back with the app if it was on. Newer Android versions allow this only for an app on the screen.
    if (!windowGone && getSharedPreferences(BubbleService.PREFS, MODE_PRIVATE).getBoolean("on", false) &&
      Phone.overlayAllowed(this) && !BubbleService.running) {
      Phone.bubble(this, true)
    }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    openLink(intent)
  }

  /** The way back from a sign-in in the browser: com.voiscrption.app://auth?... */
  private fun openLink(intent: Intent?) {
    val link = intent?.data ?: return
    if (link.scheme == "com.voiscrption.app" && link.host == "auth") runCatching { Native.link(link.toString()) }
  }

  /**
   * Android 15 and newer draw every app behind the clock, the camera and the navigation bar. The same is done on all
   * versions, and the page keeps clear of those areas and of the keyboard.
   */
  private fun fitScreen() {
    WindowCompat.setDecorFitsSystemWindows(window, false)
    if (Build.VERSION.SDK_INT < 35) {
      @Suppress("DEPRECATION")
      window.statusBarColor = Color.TRANSPARENT
      @Suppress("DEPRECATION")
      window.navigationBarColor = Color.TRANSPARENT
    }
    if (Build.VERSION.SDK_INT >= 29) window.isNavigationBarContrastEnforced = false
    ViewCompat.setOnApplyWindowInsetsListener(findViewById<View>(android.R.id.content)) { v, insets ->
      val space = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
      )
      v.setPadding(space.left, space.top, space.right, space.bottom)
      WindowInsetsCompat.CONSUMED
    }
    paintBars()
  }

  /** The theme's background beside the page, with dark or light symbols on it. */
  fun paintBars() {
    val saved = getSharedPreferences("bars", MODE_PRIVATE)
    val light = saved.getBoolean("light", false)
    findViewById<View>(android.R.id.content).setBackgroundColor(saved.getInt("colour", Color.rgb(23, 12, 22)))
    WindowCompat.getInsetsController(window, window.decorView).run {
      isAppearanceLightStatusBars = light
      isAppearanceLightNavigationBars = light
    }
  }

  override fun onDestroy() {
    if (!isChangingConfigurations) windowGone = true
    if (instance === this) instance = null
    super.onDestroy()
  }

  /**
   * The page's client is set right after this is called, so it is wrapped one turn later. The wrapper passes
   * everything on and adds one thing: when the system ends the page's renderer (MIUI does when Voiscription is
   * removed from Recent apps), the app is not killed with it, so the floating dot keeps working.
   */
  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    if (Build.VERSION.SDK_INT < 26) return
    Handler(Looper.getMainLooper()).post {
      val inner = webView.webViewClient
      if (inner !is KeepAlive) webView.webViewClient = KeepAlive(inner, this)
    }
  }

  private class KeepAlive(private val inner: WebViewClient, private val activity: MainActivity) : WebViewClient() {
    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? =
      inner.shouldInterceptRequest(view, request)

    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean =
      inner.shouldOverrideUrlLoading(view, request)

    override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) = inner.onPageStarted(view, url, favicon)

    override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) =
      inner.doUpdateVisitedHistory(view, url, isReload)

    override fun onPageFinished(view: WebView, url: String) = inner.onPageFinished(view, url)

    override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) =
      inner.onReceivedError(view, request, error)

    override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
      // The page cannot be shown again: close this window. Opening Voiscription again makes a new one.
      runCatching { (view.parent as? android.view.ViewGroup)?.removeView(view) }
      runCatching { view.destroy() }
      if (!activity.isFinishing) activity.finish()
      return true
    }
  }
}
