package io.nyx.browser

import android.util.Log
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.util.Locale

/**
 * Pont entre la page Nouvel onglet et les raccourcis ([HomeShortcuts]).
 *
 * L'objet `nyxhome` (addWebMessageListener, jamais addJavascriptInterface)
 * n'est exposé qu'à l'origine de la page elle-même
 * (`https://appassets.androidplatform.net`), cadre principal seulement, et
 * chaque message est revérifié (page Nouvel onglet affichée, pas la page
 * d'alerte NyxGuard). La page ne reçoit QUE : la liste des raccourcis
 * (nom, adresse, couleur, icône `data:`), le mode d'affichage, deux ou
 * trois sites récents (onglet normal seulement) et, une fois, l'ambiance
 * choisie à la première ouverture. Rien d'autre du coffre.
 *
 * Messages de la page : `{t:"get"}` (page prête), `{t:"menu", i}` (appui
 * long sur un raccourci), `{t:"add"}` (« + Ajouter »). Les changements
 * (raccourcis, mode, icône) sont poussés à chaud à chaque page ouverte
 * (`window.nyxHome`).
 */
class HomeShortcutsBridge(
    private val activity: AppCompatActivity,
    /** Onglets vivants (la page Nouvel onglet est cherchée parmi eux). */
    private val tabs: () -> List<BrowserTab>,
) {
    private val supported: Boolean by lazy { WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER) }
    private val onChange: () -> Unit = { pushAll() }
    private var started = false

    /** `onCreate` : abonnement aux raccourcis et aux réglages. */
    fun start() {
        if (started) return
        started = true
        HomeShortcuts.addListener(onChange)
        ComfortPrefs.addListener(onChange)
        HomeShortcuts.load(activity)
    }

    /** `onDestroy` : plus aucun abonnement. */
    fun release() {
        started = false
        HomeShortcuts.removeListener(onChange)
        ComfortPrefs.removeListener(onChange)
    }

    /** Avant le premier chargement de la WebView de [tab]. */
    fun attach(webView: WebView, tab: BrowserTab) {
        if (!supported) return
        try {
            WebViewCompat.addWebMessageListener(webView, CHANNEL, setOf(ORIGIN)) { view, message, sourceOrigin, isMainFrame, proxy ->
                if (!isMainFrame || sourceOrigin.scheme != "https" || sourceOrigin.host != NewTabPage.HOST) return@addWebMessageListener
                if (!isHomePage(view.url)) return@addWebMessageListener
                val data = message.data ?: return@addWebMessageListener
                if (data.length > MAX_MESSAGE) return@addWebMessageListener
                val msg = try {
                    JSONObject(data)
                } catch (e: JSONException) {
                    return@addWebMessageListener
                }
                when (msg.optString("t")) {
                    "get" -> proxy.postMessage(payload(tab))
                    "menu" -> HomeShortcutDialogs.itemMenu(activity, msg.optInt("i", -1))
                    "add" -> HomeShortcutDialogs.add(activity)
                }
            }
        } catch (e: IllegalArgumentException) {
            Log.w(TAG, "Raccourcis de l'accueil indisponibles", e)
        } catch (e: IllegalStateException) {
            Log.w(TAG, "Raccourcis de l'accueil indisponibles", e)
        }
    }

    /** Pousse l'état courant à chaque page Nouvel onglet ouverte. */
    fun pushAll() {
        for (tab in tabs()) {
            val webView = tab.webViewOrNull ?: continue
            if (!isHomePage(webView.url)) continue
            val js = "(window.nyxHome?nyxHome(" + JSONObject.quote(payload(tab)) + "):0)"
            webView.evaluateJavascript(js, null)
        }
    }

    private fun isHomePage(url: String?): Boolean = NewTabPage.isNewTab(url) && !NyxGuardAndroid.isInterstitial(url)

    /** Ce que la page a le droit de voir, et rien de plus. */
    private fun payload(tab: BrowserTab): String {
        val snap = HomeShortcuts.snapshot(activity)
        val items = JSONArray()
        for (s in snap.items) {
            items.put(
                JSONObject()
                    .put("t", s.title)
                    .put("u", s.url)
                    .put("c", String.format(Locale.ROOT, "#%06x", s.color and 0xFFFFFF))
                    .put("i", HomeShortcuts.iconDataUri(snap, s)),
            )
        }
        val out = JSONObject()
            .put("t", "list")
            .put("mode", ComfortPrefs.shortcutsMode(activity))
            .put("items", items)
            .put("max", HomeShortcuts.MAX)
        if (!tab.isPrivate) {
            out.put("recent", recent(snap))
            // Ambiance choisie à la première ouverture : appliquée une fois,
            // dans le profil normal (stockage de la page).
            OnboardingState.takePendingTheme(activity)?.let { out.put("theme", it) }
        }
        return out.toString()
    }

    /** Deux ou trois sites récents (un par hôte, hors raccourcis), onglet normal seulement. */
    private fun recent(snap: HomeShortcuts.Snapshot): JSONArray {
        val out = JSONArray()
        if (!VaultRepo.isOpen) return out
        val raw = NyxVault.historyRecentJson(RECENT_SCAN) ?: return out
        val hosts = snap.items.mapNotNull { HomeShortcuts.iconKey(it.url) }.toMutableSet()
        try {
            val arr = JSONArray(raw)
            for (i in 0 until arr.length()) {
                if (out.length() >= RECENT_MAX) break
                val o = arr.optJSONObject(i) ?: continue
                val url = HomeShortcuts.cleanUrl(o.optString("url")) ?: continue
                val host = HomeShortcuts.iconKey(url) ?: continue
                if (!hosts.add(host)) continue
                val title = o.optString("title").trim().ifEmpty { host }.take(HomeShortcuts.MAX_TITLE)
                out.put(JSONObject().put("t", title).put("u", url).put("h", host))
            }
        } catch (e: JSONException) {
            Log.w(TAG, "Historique illisible", e)
        }
        return out
    }

    private companion object {
        const val TAG = "NyxHome"
        const val CHANNEL = "nyxhome"
        val ORIGIN = "https://" + NewTabPage.HOST
        const val MAX_MESSAGE = 256
        const val RECENT_SCAN = 30
        const val RECENT_MAX = 3
    }
}
