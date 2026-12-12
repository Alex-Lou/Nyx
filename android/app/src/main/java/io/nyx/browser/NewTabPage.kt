package io.nyx.browser

import android.content.Context
import android.net.Uri
import android.webkit.WebResourceResponse
import android.webkit.WebView
import androidx.webkit.WebViewAssetLoader
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.FileInputStream
import java.io.IOException

/**
 * Page « Nouvel onglet » : `assets/newtab.html` du dépôt, servie par
 * [WebViewAssetLoader] sur une origine https dédiée (jamais `file://`), avec
 * la palette Nyx substituée au placeholder `{{TOKENS}}` (même rendu que le
 * desktop, via `nyx_core::theme`).
 *
 * Seuls `newtab.html`, les scripts de ses fonds animés
 * (`newtab/<nom>.js`, liste blanche [NEWTAB_SCRIPTS]) et l'animation
 * d'ouverture (`splash/<nom>`, liste blanche [SPLASH_FILES]), identiques à
 * `nyx_core::newtab_assets` — vérifié par un test Rust, sont exposés : toute
 * autre ressource de ce domaine répond 404, pour qu'un site distant ne
 * puisse pas sonder les assets. Le nom demandé n'est jamais utilisé pour
 * construire un chemin : seul un nom de la liste est ouvert.
 *
 * « Suivre WuOS » : jetons rendus depuis la palette WuOS
 * (`NyxCore.renderPageWu`, même correspondance que le desktop) ; le rendu
 * en cache est refait dès que la palette change. Les polices WuOS en cache
 * sont servies à [FONT_TEXT] / [FONT_DIGITS], et seulement à la page
 * Nouvel onglet elle-même (cf. [WebViewSetup.Client]).
 */
object NewTabPage {
    /** = `WebViewAssetLoader.DEFAULT_DOMAIN`. */
    const val HOST = "appassets.androidplatform.net"
    const val URL = "https://$HOST/newtab.html"

    const val FONT_TEXT = "/wuos/font-text"

    /** Scripts servis sous `newtab/` (ordre sans importance ; cf. newtab.html). */
    private val NEWTAB_SCRIPTS = setOf(
        "core.js", "gl-util.js", "stage3d.js", "theme-fluid.js", "theme-aurora.js", "theme-loom.js",
        "theme-rose.js", "theme-vortex.js", "theme-flux.js", "theme-sphere.js", "theme-tess.js",
        "theme-geode.js", "theme-topo.js", "theme-meduses.js", "theme-solaire.js", "theme-recif.js",
        "picker.js", "shortcuts.js",
    )
    private const val SCRIPT_DIR = "newtab/"

    /** Animation d'ouverture (cf. [SplashOverlay], [SplashPicker]). */
    private val SPLASH_FILES = setOf("splash.html", "splash.js")
    private const val SPLASH_DIR = "splash/"
    private const val SPLASH_PAGE = "splash/splash.html"
    const val SPLASH_URL = "https://$HOST/$SPLASH_PAGE"
    const val FONT_DIGITS = "/wuos/font-digits"

    /** Rendu + état WuOS (ou `Unit` : thème Nyx) qui l'a produit. */
    private class Rendered(val key: Any, val bytes: ByteArray)

    @Volatile private var cached: Rendered? = null
    @Volatile private var cachedSplash: Rendered? = null

    fun isNewTab(url: String?): Boolean =
        url != null && url.startsWith("https://$HOST/")

    fun isAppAssets(uri: Uri): Boolean =
        uri.scheme == "https" && uri.host == HOST

    fun loader(context: Context): WebViewAssetLoader {
        val appContext = context.applicationContext
        return WebViewAssetLoader.Builder()
            .setDomain(HOST)
            .addPathHandler("/", WebViewAssetLoader.PathHandler { path ->
                when (path) {
                    "newtab.html" -> htmlResponse(appContext)
                    FONT_TEXT.removePrefix("/") -> fontResponse(NyxTheme.wuState(appContext)?.textFont)
                    FONT_DIGITS.removePrefix("/") -> fontResponse(NyxTheme.wuState(appContext)?.digitsFont)
                    else -> splashResponse(appContext, path) ?: scriptResponse(appContext, path)
                }
            })
            .build()
    }

    fun notFound(): WebResourceResponse =
        WebResourceResponse(
            "text/plain", "utf-8", 404, "Not Found",
            emptyMap(), ByteArrayInputStream(ByteArray(0)),
        )

    /** Police WuOS servie à la page (null → 404). */
    fun isFont(uri: Uri): Boolean = isAppAssets(uri) && (uri.path == FONT_TEXT || uri.path == FONT_DIGITS)

    private fun fontResponse(font: WuFont?): WebResourceResponse? {
        if (font == null) return null
        return try {
            WebResourceResponse(font.mime, null, FileInputStream(font.file))
        } catch (e: IOException) {
            null
        }
    }

    /** Script de la liste blanche (null → 404). */
    private fun scriptResponse(context: Context, path: String): WebResourceResponse? {
        if (!path.startsWith(SCRIPT_DIR)) return null
        val name = NEWTAB_SCRIPTS.firstOrNull { it == path.substring(SCRIPT_DIR.length) } ?: return null
        return try {
            WebResourceResponse("text/javascript", "utf-8", context.assets.open(SCRIPT_DIR + name))
        } catch (e: IOException) {
            null
        }
    }

    /**
     * Animation d'ouverture : page (palette substituée, comme la page
     * Nouvel onglet) ou script, liste blanche [SPLASH_FILES] ; null → 404.
     */
    private fun splashResponse(context: Context, path: String): WebResourceResponse? {
        if (!path.startsWith(SPLASH_DIR)) return null
        val name = SPLASH_FILES.firstOrNull { it == path.substring(SPLASH_DIR.length) } ?: return null
        if (name == "splash.html") {
            val state = NyxTheme.wuState(context)
            val key: Any = state ?: Unit
            val hit = cachedSplash?.takeIf { it.key === key }
            val bytes = hit?.bytes ?: render(context, state, asset = SPLASH_PAGE).also { cachedSplash = Rendered(key, it) }
            return WebResourceResponse("text/html", "utf-8", ByteArrayInputStream(bytes))
        }
        return try {
            WebResourceResponse("text/javascript", "utf-8", context.assets.open(SPLASH_DIR + name))
        } catch (e: IOException) {
            null
        }
    }

    private fun htmlResponse(context: Context): WebResourceResponse {
        val state = NyxTheme.wuState(context)
        val key: Any = state ?: Unit
        val hit = cached?.takeIf { it.key === key }
        val bytes = hit?.bytes ?: render(context, state).also { cached = Rendered(key, it) }
        return WebResourceResponse("text/html", "utf-8", ByteArrayInputStream(bytes))
    }

    /**
     * Thème changé, page déjà ouverte : nouveaux jetons appliqués à chaud
     * (`window.nyxApplyTokens`, les dessins se recolorent sans recharger).
     * Page sans cette fonction (ancienne version en mémoire) → rechargement.
     */
    fun applyLive(context: Context, webView: WebView) {
        val tokens = renderTokens(context, NyxTheme.wuState(context))
        if (!tokens.startsWith("<style")) {
            // Bibliothèque native absente : pas de jetons à pousser.
            webView.reload()
            return
        }
        val js = "(window.nyxApplyTokens?nyxApplyTokens(" + JSONObject.quote(tokens) + "):false)"
        webView.evaluateJavascript(js) { result ->
            if (result != "true" && isNewTab(webView.url)) webView.reload()
        }
    }

    /** Bloc `<style>` des jetons seul (même rendu que dans la page). */
    private fun renderTokens(context: Context, state: WuLookState?): String =
        String(render(context, state, TOKENS), Charsets.UTF_8)

    private const val TOKENS = "{{TOKENS}}"

    private fun render(context: Context, state: WuLookState?, raw: String? = null, asset: String = "newtab.html"): ByteArray {
        val template = raw ?: context.assets.open(asset).bufferedReader(Charsets.UTF_8).use { it.readText() }
        val page = if (state == null) {
            NyxCore.safeRenderPage(template)
        } else {
            NyxCore.safeRenderPageWu(
                template,
                state.palette,
                if (state.textFont != null) FONT_TEXT else "",
                if (state.digitsFont != null) FONT_DIGITS else "",
            )
        }
        return page.toByteArray(Charsets.UTF_8)
    }
}
