package io.nyx.browser

import android.content.Context
import android.content.SharedPreferences
import android.net.Uri
import android.util.Log
import android.webkit.WebSettings
import android.webkit.WebView
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/**
 * « Version ordinateur » : UA de bureau (dérivé de l'UA mobile par
 * `NyxCore.desktopUserAgent`) + vue large.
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

    /** Mode voulu pour cette URL : choix retenu pour le site, sinon défaut. */
    fun forUrl(context: Context, url: String): Boolean {
        val host = hostOf(url) ?: return defaultOn(context)
        return load(context)[host] ?: defaultOn(context)
    }

    /** Choix explicite (menu ⋮) retenu pour le site, le plus récent en dernier. */
    fun remember(context: Context, url: String, desktop: Boolean) {
        val host = hostOf(url) ?: return
        val map = load(context)
        map.remove(host)
        map[host] = desktop
        while (map.size > MAX_SITES) map.remove(map.keys.first())
        val arr = JSONArray()
        for ((h, d) in map) arr.put(JSONObject().put("h", h).put("d", d))
        prefs(context).edit().putString(KEY_SITES, arr.toString()).apply()
    }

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

    /** Applique le mode à la WebView ; `true` si l'UA a changé. */
    fun apply(context: Context, webView: WebView, desktop: Boolean): Boolean {
        val mobile = mobileUserAgent(context)
        val ua = if (desktop) NyxCore.safeDesktopUserAgent(mobile) else mobile
        val s = webView.settings
        // Vue large dans les deux modes : les pages mobiles gardent leur viewport.
        s.useWideViewPort = true
        s.loadWithOverviewMode = true
        if (s.userAgentString == ua) return false
        s.userAgentString = ua
        return true
    }
}
