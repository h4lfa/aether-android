package app.aether.android

import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import java.lang.ref.WeakReference
import kotlin.math.ceil

class MainActivity : TauriActivity() {

    companion object {
        @Volatile
        private var safeAreaCssPx: IntArray = intArrayOf(0, 0, 0, 0) // top, right, bottom, left

        @Volatile
        private var cachedWebView: WeakReference<WebView>? = null

        fun registerWebView(webView: WebView) {
            cachedWebView = WeakReference(webView)
            pushSafeAreaToWebView(webView)
        }

        fun getSafeAreaCssPx(): IntArray = safeAreaCssPx.copyOf()

        fun pushSafeAreaToWebView(webView: WebView?) {
            val target = webView ?: cachedWebView?.get() ?: return
            val insets = safeAreaCssPx.copyOf()
            val js = """
                (function() {
                  var r = document.documentElement;
                  if (!r) return;
                  r.style.setProperty('--safe-top', '${insets[0]}px');
                  r.style.setProperty('--safe-right', '${insets[1]}px');
                  r.style.setProperty('--safe-bottom', '${insets[2]}px');
                  r.style.setProperty('--safe-left', '${insets[3]}px');
                })();
            """.trimIndent()
            target.post {
                try {
                    target.evaluateJavascript(js, null)
                } catch (_: Throwable) {
                    // WebView may still be attaching
                }
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)

        val controller = WindowCompat.getInsetsController(window, window.decorView)
        controller.isAppearanceLightStatusBars = false
        controller.isAppearanceLightNavigationBars = false
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            window.isNavigationBarContrastEnforced = false
        }

        val decor = window.decorView
        ViewCompat.setOnApplyWindowInsetsListener(decor) { view, windowInsets ->
            val bars = windowInsets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
            )
            val density = resources.displayMetrics.density.coerceAtLeast(1f)
            safeAreaCssPx = intArrayOf(
                ceil(bars.top / density).toInt(),
                ceil(bars.right / density).toInt(),
                ceil(bars.bottom / density).toInt(),
                ceil(bars.left / density).toInt()
            )
            val webView = cachedWebView?.get() ?: findWebView(decor)
            if (webView != null) {
                cachedWebView = WeakReference(webView)
                pushSafeAreaToWebView(webView)
            }
            ViewCompat.onApplyWindowInsets(view, windowInsets)
        }
        ViewCompat.requestApplyInsets(decor)
    }

    override fun onResume() {
        super.onResume()
        ViewCompat.requestApplyInsets(window.decorView)
        pushSafeAreaToWebView(cachedWebView?.get() ?: findWebView(window.decorView))
    }

    private fun findWebView(root: View?): WebView? {
        if (root is WebView) return root
        if (root is ViewGroup) {
            for (i in 0 until root.childCount) {
                val found = findWebView(root.getChildAt(i))
                if (found != null) return found
            }
        }
        return null
    }
}
