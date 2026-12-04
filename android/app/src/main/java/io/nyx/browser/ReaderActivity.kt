package io.nyx.browser

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.view.Gravity
import android.view.ViewGroup
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewFeature
import java.lang.ref.WeakReference

/**
 * Vue de lecture (« Mode lecture ») : article nettoyé ([ReaderMode] →
 * Rust), rendu par [ReaderPage] dans une WebView légère — JavaScript
 * coupé, aucun accès fichier, document d'origine opaque
 * (`loadDataWithBaseURL` sans base) sous CSP stricte. Les images passent
 * encore par le bloqueur NyxGuard ; onglet privé : profil privé.
 *
 * En-tête : A− / A+ (taille du texte, `textZoom`, sans recharger) et
 * Aa (avec / sans empattements), retenus dans les préférences locales.
 * Un lien touché s'ouvre dans l'onglet d'origine ; Retour y revient.
 */
class ReaderActivity : AppCompatActivity() {

    /** Article prêt à afficher (champs HTML déjà nettoyés / échappés par Rust). */
    class Article(
        val pageUrl: String,
        val isPrivate: Boolean,
        val title: String,
        val site: String,
        val byline: String,
        val lang: String,
        val dir: String,
        val html: String,
        val minutes: Int,
    )

    private lateinit var article: Article
    private var source: WeakReference<WebView> = WeakReference(null)
    private var webView: WebView? = null

    /** Défilement relatif à rétablir après un nouveau rendu (police changée). */
    private var restoreRatio = -1f

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Palette changée pendant la lecture : écran et page re-teints sur place.
        NyxTheme.track(this) { rebuild() }
        val handoff = pending
        pending = null
        if (handoff == null) {
            // Processus recréé : l'article n'existe plus.
            finish()
            return
        }
        article = handoff.article
        source = handoff.source

        val view = WebView(NyxTheme.ui(this))
        // Onglet privé : la lecture reste dans le profil privé (cache, cookies).
        if (article.isPrivate && !PrivateMode.attach(view)) {
            view.destroy()
            finish()
            return
        }
        configure(view)
        webView = view
        build()
    }

    // ── Interface ───────────────────────────────────────────────────────

    /** (Re)construit l'écran autour de la WebView, puis rend la page. */
    private fun build() {
        val view = webView ?: return
        val p = NyxTheme.of(this)
        (view.parent as? ViewGroup)?.removeView(view)
        view.setBackgroundColor(p.bg)

        val root = NyxUi.root(this)
        val actions = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(sizeButton(R.string.reader_smaller, R.string.cd_reader_smaller, -ZOOM_STEP))
            addView(sizeButton(R.string.reader_larger, R.string.cd_reader_larger, ZOOM_STEP))
            addView(NyxUi.textButton(this@ReaderActivity, getString(R.string.reader_serif)) { toggleSerif() }.apply {
                textSize = 16f
                updateSerifLabel(this)
            })
        }
        root.addView(NyxUi.header(this, getString(R.string.reader_title), actions))
        root.addView(view, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        setContentView(root)
        render()
    }

    private fun sizeButton(label: Int, description: Int, delta: Int): TextView =
        NyxUi.textButton(this, getString(label)) { changeZoom(delta) }.apply {
            textSize = 16f
            contentDescription = getString(description)
            minWidth = NyxUi.dp(this@ReaderActivity, 44)
        }

    /** « Aa » : police courante annoncée, l'autre au toucher. */
    private fun updateSerifLabel(button: TextView) {
        val serif = serif(this)
        button.typeface = if (serif) android.graphics.Typeface.SERIF else android.graphics.Typeface.SANS_SERIF
        button.contentDescription = getString(if (serif) R.string.cd_reader_sans else R.string.cd_reader_serif)
    }

    private fun changeZoom(delta: Int) {
        val zoom = (zoom(this) + delta).coerceIn(MIN_ZOOM, MAX_ZOOM)
        prefs(this).edit().putInt(KEY_ZOOM, zoom).apply()
        webView?.settings?.textZoom = zoom
        NyxToast.show(this, getString(R.string.reader_size, zoom))
    }

    private fun toggleSerif() {
        prefs(this).edit().putBoolean(KEY_SERIF, !serif(this)).apply()
        rebuild()
    }

    /** Nouveau rendu (police, palette) en gardant la position de lecture. */
    private fun rebuild() {
        val view = webView ?: return
        val height = view.contentHeight * resources.displayMetrics.density
        restoreRatio = if (height > 0f) view.scrollY / height else -1f
        build()
    }

    /** Rend l'article avec la palette et la police en vigueur. */
    private fun render() {
        val view = webView ?: return
        val minutes = getString(R.string.reader_minutes, article.minutes)
        val html = ReaderPage.render(article, NyxTheme.of(this), serif(this), minutes)
        view.loadDataWithBaseURL(null, html, "text/html", "utf-8", null)
    }

    // ── WebView de lecture ─────────────────────────────────────────────

    private fun configure(view: WebView) {
        val s = view.settings
        s.javaScriptEnabled = false
        s.domStorageEnabled = false
        s.allowFileAccess = false
        s.allowContentAccess = false
        s.setGeolocationEnabled(false)
        s.setSupportMultipleWindows(false)
        s.mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        s.setSupportZoom(true)
        s.builtInZoomControls = true
        s.displayZoomControls = false
        s.textZoom = zoom(this)
        // Couleurs fournies par la page elle-même : jamais d'assombrissement automatique.
        if (WebViewFeature.isFeatureSupported(WebViewFeature.ALGORITHMIC_DARKENING)) {
            WebSettingsCompat.setAlgorithmicDarkeningAllowed(s, false)
        }
        view.webViewClient = ReaderClient(article.pageUrl, WeakReference(this))
    }

    /**
     * Navigation : jamais dans la vue de lecture. Requêtes : images https
     * seulement (CSP), filtrées par NyxGuard comme sur la page d'origine.
     * Classe statique (référence faible) : la WebView ne retient pas l'écran.
     */
    private class ReaderClient(
        private val pageUrl: String,
        private val screen: WeakReference<ReaderActivity>,
    ) : WebViewClient() {

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            screen.get()?.openLink(request.url)
            return true
        }

        override fun onPageFinished(view: WebView, url: String?) {
            screen.get()?.restoreScroll(view)
        }

        /** Thread réseau : aucun appel aux méthodes de WebView ici. */
        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
            val uri = request.url
            if (uri.scheme?.lowercase() != "https") return NewTabPage.notFound()
            val headers = request.requestHeaders
            val accept = headers["Accept"] ?: headers["accept"] ?: "image/*"
            val dest = headers["Sec-Fetch-Dest"] ?: headers["sec-fetch-dest"] ?: "image"
            val blocked = NyxCore.safeBlockResponse(uri.toString(), pageUrl, accept, dest)
            return if (blocked != null) NewTabPage.notFound() else null
        }
    }

    private fun restoreScroll(view: WebView) {
        val ratio = restoreRatio
        if (ratio < 0f) return
        restoreRatio = -1f
        // Mise en page pas forcément terminée à onPageFinished : au tour suivant.
        view.postDelayed({
            val height = view.contentHeight * resources.displayMetrics.density
            if (!isDestroyed) view.scrollTo(0, (ratio * height).toInt())
        }, RESTORE_DELAY_MS)
    }

    /** Lien touché : ouvert dans l'onglet d'origine (http/https) ou par l'appli adéquate (mailto). */
    private fun openLink(uri: Uri) {
        when (uri.scheme?.lowercase()) {
            "http", "https" -> {
                val tab = source.get()
                if (tab != null) {
                    try {
                        tab.loadUrl(uri.toString())
                    } catch (e: RuntimeException) {
                        // Onglet détruit entre-temps : rien à ouvrir.
                    }
                } else if (!article.isPrivate) {
                    // Onglet fermé : nouvel onglet normal (jamais pour un onglet privé).
                    startActivity(Intent(Intent.ACTION_VIEW, uri, this, MainActivity::class.java))
                }
                finish()
            }
            "mailto" -> try {
                startActivity(Intent(Intent.ACTION_SENDTO, uri))
            } catch (e: ActivityNotFoundException) {
                // Aucune messagerie : rien.
            }
            else -> Unit
        }
    }

    override fun onResume() {
        super.onResume()
        webView?.onResume()
    }

    override fun onPause() {
        webView?.onPause()
        super.onPause()
    }

    override fun onDestroy() {
        webView?.let { view ->
            (view.parent as? ViewGroup)?.removeView(view)
            view.stopLoading()
            view.webViewClient = WebViewClient()
            view.destroy()
        }
        webView = null
        super.onDestroy()
    }

    private class Pending(val article: Article, val source: WeakReference<WebView>)

    companion object {
        private const val PREFS = "nyx_reader"
        private const val KEY_ZOOM = "text_zoom"
        private const val KEY_SERIF = "serif"
        private const val ZOOM_STEP = 10
        private const val MIN_ZOOM = 70
        private const val MAX_ZOOM = 200
        private const val RESTORE_DELAY_MS = 120L

        /**
         * Article passé à l'écran (trop gros pour un extra d'Intent : limite
         * binder). Consommé une fois dans `onCreate`.
         */
        private var pending: Pending? = null

        fun open(context: Context, article: Article, source: WeakReference<WebView>) {
            pending = Pending(article, source)
            context.startActivity(Intent(context, ReaderActivity::class.java))
        }

        private fun prefs(context: Context) =
            context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

        private fun zoom(context: Context): Int = prefs(context).getInt(KEY_ZOOM, 100).coerceIn(MIN_ZOOM, MAX_ZOOM)

        private fun serif(context: Context): Boolean = prefs(context).getBoolean(KEY_SERIF, true)
    }
}
