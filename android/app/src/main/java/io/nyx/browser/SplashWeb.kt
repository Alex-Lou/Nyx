package io.nyx.browser

import android.content.Context
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.core.content.ContextCompat

/**
 * WebView minimale de l'animation d'ouverture (`assets/splash/`), pour le
 * calque de démarrage ([SplashOverlay]) et l'aperçu des Paramètres
 * ([SplashPicker]).
 *
 * Fermée : seule la page du splash et son script, servis par la liste
 * blanche de [NewTabPage] (toute autre requête → 404, aucun réseau), aucune
 * navigation, aucun accès aux fichiers, aucun stockage. Le propriétaire la
 * détruit dès la fin de l'animation ([destroy]) : contexte WebGL et
 * processus de rendu rendus.
 */
object SplashWeb {

    /**
     * [mode] : `full` (calque), `preview` (aperçu rejoué au toucher).
     * [onGone] : processus de rendu perdu (la vue est déjà inutilisable).
     */
    fun create(context: Context, choice: String, mode: String, reduce: Boolean, onGone: () -> Unit): WebView {
        val loader = NewTabPage.loader(context)
        val web = WebView(context)
        // Même nuit que l'écran de démarrage du système : passage sans saut.
        web.setBackgroundColor(ContextCompat.getColor(context, R.color.nyx_splash_bg))
        web.isVerticalScrollBarEnabled = false
        web.isHorizontalScrollBarEnabled = false
        web.overScrollMode = WebView.OVER_SCROLL_NEVER
        web.importantForAccessibility = WebView.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        web.settings.apply {
            javaScriptEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            domStorageEnabled = false
            setSupportMultipleWindows(false)
            setGeolocationEnabled(false)
        }
        web.webViewClient = object : WebViewClient() {
            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse =
                if (NewTabPage.isAppAssets(request.url)) {
                    loader.shouldInterceptRequest(request.url) ?: NewTabPage.notFound()
                } else {
                    NewTabPage.notFound()
                }

            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean = true

            override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                onGone()
                return true
            }
        }
        val query = "?v=$choice&mode=$mode" + if (reduce) "&reduce=1" else ""
        web.loadUrl(NewTabPage.SPLASH_URL + query)
        return web
    }

    /** Arrêt et libération (vue déjà retirée de son parent ou non). */
    fun destroy(web: WebView) {
        (web.parent as? android.view.ViewGroup)?.removeView(web)
        web.stopLoading()
        web.webViewClient = WebViewClient()
        web.destroy()
    }
}
