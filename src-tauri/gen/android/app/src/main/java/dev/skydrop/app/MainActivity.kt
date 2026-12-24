package dev.skydrop.app

import android.Manifest.permission.WRITE_EXTERNAL_STORAGE
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.app.AlertDialog
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsCompat.Type
import androidx.webkit.WebViewCompat

class MainActivity : TauriActivity() {
  override val handleBackNavigation = false

  /** Haut, droite, bas, gauche, clavier : ce que le système recouvre, en pixels de la page. */
  @Volatile private var insets = "[0,0,0,0,0]"

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    if (Build.VERSION.SDK_INT <= 29 && checkSelfPermission(WRITE_EXTERNAL_STORAGE) != PERMISSION_GRANTED) {
      requestPermissions(arrayOf(WRITE_EXTERNAL_STORAGE)) {}
    }
    checkWebView()
  }

  /** L'écran est une page web : le composant qui l'affiche doit être assez récent. */
  private fun checkWebView() {
    val found = WebViewCompat.getCurrentWebViewPackage(this) ?: return
    val version = found.versionName?.substringBefore('.')?.toIntOrNull() ?: return
    if (version >= 99) return
    AlertDialog.Builder(this)
      .setTitle(R.string.outdated)
      .setMessage(R.string.outdated_why)
      .setCancelable(false)
      .setPositiveButton(R.string.update) { _, _ ->
        runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("market://details?id=${found.packageName}"))) }
        finish()
      }
      .show()
  }

  /** Le jour ou la nuit vient de tomber : l'heure et la batterie doivent rester lisibles. */
  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    enableEdgeToEdge()
  }

  override fun onWebViewCreate(webView: WebView) {
    webView.setBackgroundColor(Color.TRANSPARENT)
    // Les tailles de texte du système déborderaient de la scène : elle s'agrandit autrement.
    webView.settings.textZoom = 100
    webView.isVerticalScrollBarEnabled = false
    webView.isHorizontalScrollBarEnabled = false
    webView.addJavascriptInterface(object {
      @JavascriptInterface fun insets() = insets
    }, "SkyDropScreen")

    ViewCompat.setOnApplyWindowInsetsListener(webView) { view, all ->
      val bars = all.getInsets(Type.systemBars() or Type.displayCutout())
      val keyboard = all.getInsets(Type.ime()).bottom
      val scale = view.resources.displayMetrics.density
      insets = listOf(bars.top, bars.right, bars.bottom, bars.left, keyboard).joinToString(",", "[", "]") { (it / scale).toString() }
      webView.evaluateJavascript("window.skydropInsets?.($insets)", null)
      // Tout est pris en charge par la page.
      WindowInsetsCompat.CONSUMED
    }
    ViewCompat.requestApplyInsets(webView)

    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        // La page referme ce qui est ouvert ; sinon on range l'app sans la quitter.
        webView.evaluateJavascript("!!window.skydropBack?.()") { if (it != "true") moveTaskToBack(true) }
      }
    })
  }

  override fun onDestroy() {
    super.onDestroy()
    // Le moteur ne survit pas proprement à sa fenêtre : on repart toujours à neuf.
    stopService(Intent(this, TransferService::class.java))
    Process.killProcess(Process.myPid())
  }
}
