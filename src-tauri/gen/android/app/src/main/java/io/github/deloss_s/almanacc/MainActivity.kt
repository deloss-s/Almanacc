package io.github.deloss_s.almanacc

import android.annotation.SuppressLint
import android.content.Intent
import android.os.Bundle
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.ViewGroup.MarginLayoutParams
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.updateLayoutParams
import org.json.JSONObject

class MainActivity : TauriActivity() {
  /** The page decides what Back closes. See ui/src/lib/layers.svelte.ts. */
  override val handleBackNavigation = false

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  /** Two fingers enlarge the open message. Everywhere else they belong to the page. */
  @Volatile private var isReading = false

  /** For the page. Messages could reach it only with scripts, which their frame never runs. */
  private inner class Bridge {
    @JavascriptInterface
    fun setReading(reading: Boolean) {
      isReading = reading
    }

    /** The theme of the page can differ from the system's, and the icons of the system bars must fit it. */
    @JavascriptInterface
    fun setDark(dark: Boolean) = runOnUiThread {
      WindowCompat.getInsetsController(window, window.decorView).run {
        isAppearanceLightStatusBars = !dark
        isAppearanceLightNavigationBars = !dark
      }
    }
  }

  /**
   * Enlarges the open message. The page cannot see fingers on the frame of a message, because no
   * scripts run there.
   */
  @SuppressLint("ClickableViewAccessibility")
  private fun watchPinch(webView: WebView) {
    var pinching = false
    val listener = object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
      override fun onScale(detector: ScaleGestureDetector): Boolean {
        webView.evaluateJavascript("window.almanaccPinch?.(${detector.scaleFactor})", null)
        return true
      }
    }
    val detector = ScaleGestureDetector(this, listener)
    webView.setOnTouchListener { view, event ->
      if (!isReading && !pinching) return@setOnTouchListener false
      detector.onTouchEvent(event)
      if (!pinching && event.pointerCount > 1) {
        pinching = true
        // The page must not take the first finger for a tap or a swipe.
        val cancel = MotionEvent.obtain(event).apply { action = MotionEvent.ACTION_CANCEL }
        view.onTouchEvent(cancel)
        cancel.recycle()
      }
      val handled = pinching
      if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL) {
        pinching = false
      }
      handled
    }
  }

  private var page: WebView? = null
  private var latestTarget = 0

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    showTarget(intent)
  }

  /** What was tapped in a widget. Repeats until the page has loaded. See ui/src/shell/target.ts. */
  private fun showTarget(intent: Intent) {
    // Any web page can open the address of the sign-in, and must not choose what the app shows.
    if (intent.data != null) return
    val target = intent.getStringExtra("io.github.deloss_s.almanacc.OPEN") ?: return
    intent.removeExtra("io.github.deloss_s.almanacc.OPEN")
    // Android repeats the last intent when the app is opened from the list of recent apps.
    if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
    val webView = page ?: return
    val current = ++latestTarget
    var attempts = 0
    fun send() {
      webView.evaluateJavascript("window.almanaccOpen?.(${JSONObject.quote(target)}) ?? false") { done ->
        if (done != "true" && current == latestTarget && ++attempts < 300) webView.postDelayed(::send, 100)
      }
    }
    send()
  }

  override fun onWebViewCreate(webView: WebView) {
    page = webView
    showTarget(intent)
    watchPinch(webView)
    webView.addJavascriptInterface(Bridge(), "almanaccAndroid")
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        webView.evaluateJavascript("window.almanaccBack?.() ?? false") { handled ->
          if (handled != "true") moveTaskToBack(true)
        }
      }
    })

    // Not every WebView version reports the gesture bar and the keyboard to the page.
    ViewCompat.setOnApplyWindowInsetsListener(webView) { view, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
      )
      val keyboard = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
      view.updateLayoutParams<MarginLayoutParams> {
        bottomMargin = keyboard
        // Buttons or a camera at the side of a phone that lies.
        leftMargin = bars.left
        rightMargin = bars.right
      }
      val density = resources.displayMetrics.density
      sendInsets(webView, bars.top / density, if (keyboard > 0) 0f else bars.bottom / density)
      WindowInsetsCompat.CONSUMED
    }
  }

  private var latestInsets = 0

  /** Repeats until the page has loaded, unless newer insets replace these. */
  private fun sendInsets(webView: WebView, top: Float, bottom: Float) {
    val current = ++latestInsets
    fun send() {
      webView.evaluateJavascript("window.almanaccInsets?.($top, $bottom) ?? false") { done ->
        if (done != "true" && current == latestInsets) webView.postDelayed(::send, 100)
      }
    }
    send()
  }
}
