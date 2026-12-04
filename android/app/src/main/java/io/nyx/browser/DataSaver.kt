package io.nyx.browser

import android.app.Activity
import android.content.Context
import android.content.SharedPreferences
import android.net.ConnectivityManager
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.ViewGroup
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.widget.SwitchCompat
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.ScriptHandler
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONException
import org.json.JSONObject
import java.io.IOException
import java.util.Collections
import java.util.WeakHashMap
import java.util.concurrent.ConcurrentHashMap

/**
 * « Économie de données — images chargées au toucher » (Réglages,
 * section Navigation ; coupé par défaut, préférence locale jamais
 * synchronisée).
 *
 * Page « économe » : décidé à chaque navigation principale (réglage actif,
 * et réseau facturé à l'usage si « Seulement sur données mobiles »). Alors :
 * - les requêtes d'images (`Sec-Fetch-Dest: image`, ou `Accept: image/…`)
 *   reçoivent une réponse vide, sauf celles touchées par l'utilisateur ;
 * - `assets/datasaver/datasaver.js` (début de document, tous les cadres)
 *   pose un cadre discret à la place de chaque image refusée ; un toucher
 *   autorise CETTE adresse pour l'onglet et recharge l'image ;
 * - les vidéos ne démarrent plus seules (`autoplay` retiré, préchargement
 *   coupé ; la lecture exige déjà un geste, cf. [WebViewSetup]).
 *
 * WebView sans scripts de début de document ni pont de messages : repli
 * plus simple, `loadsImagesAutomatically = false` (aucune image, pas de
 * toucher image par image).
 *
 * Onglets ouverts : réglage appliqué sans recharger — il vaut à partir du
 * prochain chargement de chaque page ; le couper libère aussitôt les
 * images demandées ensuite. Navigation privée comprise, rien n'est écrit.
 *
 * État par onglet : thread UI pour le script, threads réseau pour la
 * décision ([intercept]) — d'où les champs volatils et l'ensemble
 * concurrent. Onglet fermé : [detach] (appelé par [WebViewSetup.releaseTab]).
 */
object DataSaver {
    private const val TAG = "NyxDataSaver"
    private const val PREFS = "nyx_datasaver"
    private const val KEY_ON = "enabled"
    private const val KEY_MOBILE = "mobile_only"
    private const val CHANNEL = "nyxdatasaver"
    private const val SCRIPT = "datasaver/datasaver.js"
    private const val MAX_ALLOWED = 512
    private const val MAX_MESSAGE = 8192

    /** État d'un onglet suivi. */
    private class State {
        /** Page courante « économe » (décidé à la navigation principale). */
        @Volatile var active = false
        /** Images touchées sur la page courante (adresses exactes). */
        val allowed: MutableSet<String> = ConcurrentHashMap.newKeySet()
        /** Script de début de document enregistré (thread UI). */
        var script: ScriptHandler? = null
        /** Repli : `loadsImagesAutomatically` coupé (thread UI). */
        var imagesOff = false
    }

    private val states: MutableMap<BrowserTab, State> = Collections.synchronizedMap(WeakHashMap())
    private val main = Handler(Looper.getMainLooper())
    @Volatile private var appContext: Context? = null

    /** Réglages relus sans toucher au disque depuis les threads réseau. */
    @Volatile private var enabledCache: Boolean? = null
    @Volatile private var mobileOnlyCache: Boolean? = null

    private fun prefs(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun isEnabled(context: Context): Boolean =
        enabledCache ?: prefs(context).getBoolean(KEY_ON, false).also { enabledCache = it }

    fun mobileOnly(context: Context): Boolean =
        mobileOnlyCache ?: prefs(context).getBoolean(KEY_MOBILE, false).also { mobileOnlyCache = it }

    fun setEnabled(context: Context, on: Boolean) {
        prefs(context).edit().putBoolean(KEY_ON, on).apply()
        enabledCache = on
        refreshAll(context)
    }

    fun setMobileOnly(context: Context, on: Boolean) {
        prefs(context).edit().putBoolean(KEY_MOBILE, on).apply()
        mobileOnlyCache = on
        refreshAll(context)
    }

    /** Scripts de début de document + pont de messages disponibles ? */
    private val tapToLoad: Boolean by lazy {
        WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT) &&
            WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)
    }

    private val scriptJs: String? by lazy {
        val app = appContext ?: return@lazy null
        try {
            app.assets.open(SCRIPT).bufferedReader(Charsets.UTF_8).use { it.readText() }
        } catch (e: IOException) {
            Log.e(TAG, "datasaver.js introuvable", e)
            null
        }
    }

    // ── WebView ──────────────────────────────────────────────────────────

    /**
     * À la configuration d'une WebView (onglet, appli web), avant le premier
     * chargement : pont de messages posé, script ajouté si le réglage est actif.
     */
    fun attach(context: Context, tab: BrowserTab) {
        val app = context.applicationContext
        appContext = app
        val webView = tab.webViewOrNull ?: return
        val state = State()
        states[tab] = state
        if (tapToLoad) {
            try {
                WebViewCompat.addWebMessageListener(webView, CHANNEL, setOf("*")) { _, message, _, _, proxy ->
                    onMessage(tab, message.data, proxy)
                }
            } catch (e: RuntimeException) {
                Log.w(TAG, "Pont indisponible", e)
            }
        }
        apply(app, tab, state)
    }

    /** Onglet fermé : script retiré, état oublié. Thread UI. */
    fun detach(tab: BrowserTab) {
        val state = states.remove(tab) ?: return
        try {
            state.script?.remove()
        } catch (e: RuntimeException) {
            // WebView déjà détruite.
        }
        state.script = null
    }

    /** Script (ou repli) mis en accord avec le réglage. Thread UI. */
    private fun apply(context: Context, tab: BrowserTab, state: State) {
        val webView = tab.webViewOrNull ?: return
        val on = isEnabled(context)
        try {
            if (tapToLoad) {
                if (on && state.script == null) {
                    val js = scriptJs ?: return
                    state.script = WebViewCompat.addDocumentStartJavaScript(webView, js, setOf("*"))
                } else if (!on && state.script != null) {
                    state.script?.remove()
                    state.script = null
                }
            } else {
                val off = on && pageWanted(context)
                if (off != state.imagesOff) {
                    webView.settings.loadsImagesAutomatically = !off
                    state.imagesOff = off
                }
            }
        } catch (e: RuntimeException) {
            // WebView détruite entre-temps : oubliée.
            Log.w(TAG, "Réglage non appliqué", e)
            states.remove(tab)
        }
    }

    /** Réglage changé : onglets ouverts mis à jour, sans rechargement. */
    private fun refreshAll(context: Context) {
        val app = context.applicationContext
        val wanted = isEnabled(app)
        val snapshot = synchronized(states) { states.entries.map { it.key to it.value } }
        for ((tab, state) in snapshot) {
            // Coupé : les images demandées ensuite passent aussitôt.
            if (!wanted) state.active = false
            apply(app, tab, state)
        }
    }

    /** Réglage actif et réseau concerné (facturé à l'usage si « données mobiles »). */
    private fun pageWanted(context: Context): Boolean {
        if (!isEnabled(context)) return false
        if (!mobileOnly(context)) return true
        val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return false
        return try {
            cm.isActiveNetworkMetered
        } catch (e: RuntimeException) {
            false
        }
    }

    // ── Requêtes (threads réseau) ──────────────────────────────────────────

    /**
     * Appelé par [WebViewSetup.Client.shouldInterceptRequest] pour toute
     * requête http(s) : navigation principale → page économe ou non ;
     * image d'une page économe, non touchée → réponse vide. `null` = suite
     * normale (NyxGuard). Aucune méthode de WebView ici.
     */
    fun intercept(tab: BrowserTab, request: WebResourceRequest): WebResourceResponse? {
        val state = states[tab] ?: return null
        val app = appContext ?: return null
        val scheme = request.url.scheme?.lowercase()
        if (scheme != "http" && scheme != "https") return null
        if (request.isForMainFrame) {
            state.allowed.clear()
            val wanted = pageWanted(app)
            state.active = wanted
            if (!tapToLoad) main.post { if (states[tab] === state) apply(app, tab, state) }
            return null
        }
        if (!state.active || !tapToLoad) return null
        val headers = request.requestHeaders
        val dest = headers["Sec-Fetch-Dest"] ?: headers["sec-fetch-dest"] ?: ""
        val accept = headers["Accept"] ?: headers["accept"] ?: ""
        val image = dest.equals("image", ignoreCase = true) ||
            (dest.isEmpty() && accept.startsWith("image/", ignoreCase = true))
        if (!image) return null
        if (request.url.toString() in state.allowed) return null
        return WebViewSetup.blockedResponse()
    }

    // ── Pont avec la page (thread UI) ─────────────────────────────────────

    private fun onMessage(tab: BrowserTab, data: String?, proxy: JavaScriptReplyProxy) {
        if (data == null || data.length > MAX_MESSAGE) return
        val state = states[tab] ?: return
        val msg = try {
            JSONObject(data)
        } catch (e: JSONException) {
            return
        }
        when (msg.optString("t")) {
            "hello" -> answer(proxy, JSONObject().put("t", "state").put("on", state.active).toString())
            "img" -> {
                val url = msg.optString("u")
                if (url.length > 4096 || !(url.startsWith("https://") || url.startsWith("http://"))) return
                // Toucher de l'utilisateur : n'autorise qu'un chargement que
                // la page aurait fait sans le réglage. Ensemble borné.
                if (state.allowed.size >= MAX_ALLOWED) state.allowed.clear()
                state.allowed.add(url)
                answer(proxy, JSONObject().put("t", "ok").put("id", msg.optInt("id")).toString())
            }
        }
    }

    private fun answer(proxy: JavaScriptReplyProxy, message: String) {
        try {
            proxy.postMessage(message)
        } catch (e: RuntimeException) {
            // Cadre ou WebView disparus entre-temps.
        }
    }

    // ── Réglages ─────────────────────────────────────────────────────────

    /**
     * Bloc des Réglages (section Navigation) : interrupteur, explication,
     * sous-réglage « Seulement sur données mobiles » (grisé si coupé).
     */
    fun settingsView(activity: Activity): LinearLayout {
        val pad = NyxUi.dp(activity, 16)
        val p = NyxTheme.of(activity)
        val box = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }

        fun note(text: String): TextView = TextView(activity).apply {
            this.text = text
            textSize = 13f
            setTextColor(NyxUi.color(activity, R.color.nyx_dim))
            setPadding(pad, 0, pad, pad / 2)
        }

        val mobile = SwitchCompat(activity).apply {
            text = activity.getString(R.string.datasaver_mobile_only)
            textSize = 14f
            setTextColor(NyxUi.color(activity, R.color.nyx_text))
            setPadding(pad * 2, pad / 2, pad, 0)
            isChecked = mobileOnly(activity)
            isEnabled = isEnabled(activity)
            NyxTheme.tint(this, p)
            setOnCheckedChangeListener { _, checked -> setMobileOnly(activity, checked) }
        }
        val mobileNote = note(activity.getString(R.string.datasaver_mobile_only_desc)).apply {
            setPadding(pad * 2, 0, pad, pad / 2)
        }

        box.addView(
            SwitchCompat(activity).apply {
                text = activity.getString(R.string.datasaver_setting)
                textSize = 15f
                setTextColor(NyxUi.color(activity, R.color.nyx_text))
                setPadding(pad, pad, pad, 0)
                isChecked = isEnabled(activity)
                NyxTheme.tint(this, p)
                setOnCheckedChangeListener { _, checked ->
                    setEnabled(activity, checked)
                    mobile.isEnabled = checked
                }
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        box.addView(note(activity.getString(R.string.datasaver_setting_desc)))
        if (!tapToLoad) box.addView(note(activity.getString(R.string.datasaver_fallback)))
        box.addView(mobile, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        box.addView(mobileNote)
        return box
    }
}
