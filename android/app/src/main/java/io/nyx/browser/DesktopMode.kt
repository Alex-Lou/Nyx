package io.nyx.browser

import android.content.Context
import android.content.SharedPreferences
import android.net.Uri
import android.util.Log
import android.webkit.WebSettings
import android.webkit.WebView
import androidx.webkit.ScriptHandler
import androidx.webkit.UserAgentMetadata
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import java.util.WeakHashMap
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/**
 * « Version ordinateur », comme Chrome : trois signaux changent ensemble,
 * sinon les sites voient encore un téléphone.
 *  - l'UA (dérivé de l'UA mobile par `NyxCore.desktopUserAgent`) ;
 *  - les Client Hints (`Sec-CH-UA-Mobile: ?0`, plateforme Linux) lus par
 *    Google, YouTube… avant l'UA ;
 *  - la largeur : la balise viewport `width=device-width` est remplacée dès
 *    le début du document par une largeur de bureau, puis la page est
 *    réduite pour tenir à l'écran (overview).
 *
 * Défaut : activé sur tablette (`smallestScreenWidthDp ≥ 600`), désactivé
 * sur téléphone, modifiable dans les Réglages. Le choix fait depuis le menu
 * ⋮ est retenu par site (hôte → oui/non, [MAX_SITES] derniers sites) dans
 * les préférences privées de l'app — jamais synchronisé. Thread UI.
 */
object DesktopMode {
    private const val TAG = "NyxDesktop"
    private const val PREFS = "nyx_prefs"
    private const val KEY_DEFAULT = "desktop_default"
    private const val KEY_SITES = "desktop_sites"
    const val MAX_SITES = 500

    private var sites: LinkedHashMap<String, Boolean>? = null
    private var mobileUa: String? = null
    private var mobileMetadata: UserAgentMetadata? = null
    /** Script viewport par WebView (retiré en mode mobile). */
    private val viewportScripts = WeakHashMap<WebView, ScriptHandler>()

    /** Largeur de mise en page « ordinateur » (px CSS). */
    private const val DESKTOP_WIDTH = 1280

    /**
     * Force une largeur de bureau : réécrit (ou crée) la balise viewport dès
     * le début du document et pendant le chargement (les frameworks la
     * réinjectent parfois), puis arrête d'observer une fois la page chargée.
     */
    private val VIEWPORT_JS = """
        (function () {
            var want = 'width=$DESKTOP_WIDTH';
            function fix() {
                var m = document.querySelector('meta[name="viewport"]');
                if (!m) {
                    var root = document.head || document.documentElement;
                    if (!root) return;
                    m = document.createElement('meta');
                    m.name = 'viewport';
                    root.appendChild(m);
                }
                if (m.getAttribute('content') !== want) m.setAttribute('content', want);
            }
            fix();
            var mo = new MutationObserver(fix);
            mo.observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['content'] });
            window.addEventListener('load', function () { fix(); setTimeout(function () { mo.disconnect(); }, 2000); });
        })();
    """.trimIndent()

    private fun prefs(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun isTablet(context: Context): Boolean = context.resources.configuration.smallestScreenWidthDp >= 600

    fun defaultOn(context: Context): Boolean {
        val p = prefs(context)
        return if (p.contains(KEY_DEFAULT)) p.getBoolean(KEY_DEFAULT, false) else isTablet(context)
    }

    fun setDefault(context: Context, on: Boolean) {
        prefs(context).edit().putBoolean(KEY_DEFAULT, on).apply()
    }

    /** Hôte retenu (sans `www.`) ; `null` hors http(s). */
    private fun hostOf(url: String): String? {
        val uri = Uri.parse(url)
        val scheme = uri.scheme?.lowercase()
        if (scheme != "http" && scheme != "https") return null
        return uri.host?.lowercase()?.removePrefix("www.")?.takeIf { it.isNotEmpty() }
    }

    /**
     * Choix faits dans les onglets privés : en mémoire seulement (jamais
     * écrits, ils trahiraient les sites visités), oubliés avec la session
     * privée ([forgetPrivate]). Thread UI.
     */
    private val privateSites = HashMap<String, Boolean>()

    /**
     * Mode voulu pour cette URL : choix retenu pour le site, sinon défaut.
     * [isPrivate] : les choix de la session privée passent d'abord.
     */
    fun forUrl(context: Context, url: String, isPrivate: Boolean = false): Boolean {
        val host = hostOf(url) ?: return defaultOn(context)
        if (isPrivate) privateSites[host]?.let { return it }
        return load(context)[host] ?: defaultOn(context)
    }

    /**
     * Choix explicite (menu ⋮) retenu pour le site, le plus récent en
     * dernier. [isPrivate] : pour la session privée seulement, en mémoire.
     */
    fun remember(context: Context, url: String, desktop: Boolean, isPrivate: Boolean = false) {
        val host = hostOf(url) ?: return
        if (isPrivate) {
            if (privateSites.size >= MAX_SITES) privateSites.clear()
            privateSites[host] = desktop
            return
        }
        val map = load(context)
        map.remove(host)
        map[host] = desktop
        while (map.size > MAX_SITES) map.remove(map.keys.first())
        val arr = JSONArray()
        for ((h, d) in map) arr.put(JSONObject().put("h", h).put("d", d))
        prefs(context).edit().putString(KEY_SITES, arr.toString()).apply()
    }

    /** Session privée terminée : ses choix par site sont oubliés. */
    fun forgetPrivate() = privateSites.clear()

    /** Nombre de sites retenus (Réglages). */
    fun rememberedCount(context: Context): Int = load(context).size

    fun forgetAll(context: Context) {
        sites = LinkedHashMap()
        prefs(context).edit().remove(KEY_SITES).apply()
    }

    private fun load(context: Context): LinkedHashMap<String, Boolean> {
        sites?.let { return it }
        val map = LinkedHashMap<String, Boolean>()
        try {
            val arr = JSONArray(prefs(context).getString(KEY_SITES, null) ?: "[]")
            for (i in 0 until arr.length()) {
                val o = arr.optJSONObject(i) ?: continue
                val h = o.optString("h")
                if (h.isNotEmpty()) map[h] = o.optBoolean("d")
            }
        } catch (e: JSONException) {
            Log.w(TAG, "Choix par site illisibles, ignorés", e)
        }
        sites = map
        return map
    }

    /** UA mobile « navigateur » : sans `; wv` ni `Version/4.0` (Google & co). */
    fun mobileUserAgent(context: Context): String {
        mobileUa?.let { return it }
        val ua = WebSettings.getDefaultUserAgent(context)
            .replace("; wv", "")
            .replace(Regex(" Version/\\d+(\\.\\d+)*"), "")
        mobileUa = ua
        return ua
    }

    /** Applique le mode à la WebView ; `true` si quelque chose a changé (recharger). */
    fun apply(context: Context, webView: WebView, desktop: Boolean): Boolean {
        val mobile = mobileUserAgent(context)
        val ua = if (desktop) NyxCore.safeDesktopUserAgent(mobile) else mobile
        val s = webView.settings
        s.useWideViewPort = true
        s.loadWithOverviewMode = true
        var changed = false
        if (s.userAgentString != ua) {
            s.userAgentString = ua
            changed = true
        }
        if (applyClientHints(s, desktop)) changed = true
        if (applyViewport(webView, desktop)) changed = true
        return changed
    }

    /** `Sec-CH-UA-Mobile` / `navigator.userAgentData` cohérents avec l'UA. */
    private fun applyClientHints(s: WebSettings, desktop: Boolean): Boolean {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.USER_AGENT_METADATA)) return false
        return try {
            val current = WebSettingsCompat.getUserAgentMetadata(s)
            val base = mobileMetadata ?: current.takeIf { it.isMobile }?.also { mobileMetadata = it } ?: return false
            val wanted = if (desktop) {
                UserAgentMetadata.Builder()
                    .setBrandVersionList(base.brandVersionList)
                    .setFullVersion(base.fullVersion)
                    .setPlatform("Linux")
                    .setPlatformVersion("6.0.0")
                    .setArchitecture("x86")
                    .setModel("")
                    .setMobile(false)
                    .setBitness(64)
                    .setWow64(false)
                    .build()
            } else {
                base
            }
            if (current == wanted) return false
            WebSettingsCompat.setUserAgentMetadata(s, wanted)
            true
        } catch (e: RuntimeException) {
            Log.w(TAG, "Client Hints non modifiables sur ce WebView", e)
            false
        }
    }

    /** Ajoute / retire le script de largeur de bureau pour cette WebView. */
    private fun applyViewport(webView: WebView, desktop: Boolean): Boolean {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) return false
        val existing = viewportScripts[webView]
        return when {
            desktop && existing == null -> {
                viewportScripts[webView] = WebViewCompat.addDocumentStartJavaScript(webView, VIEWPORT_JS, setOf("*"))
                true
            }
            !desktop && existing != null -> {
                existing.remove()
                viewportScripts.remove(webView)
                true
            }
            else -> false
        }
    }
}
