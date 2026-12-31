package io.nyx.browser

import android.app.PictureInPictureParams
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import android.util.Rational
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.lifecycle.Lifecycle
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.ScriptHandler
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONException
import org.json.JSONObject
import java.util.WeakHashMap

/**
 * Miniature automatique des vidéos (Picture-in-Picture), comme l'app
 * YouTube : une vidéo regardée + bouton d'accueil → la vidéo continue
 * dans une miniature.
 *
 * Détection : script injecté au début de chaque document (tous cadres,
 * `addDocumentStartJavaScript`) qui écoute `play` / `pause` / `ended` /
 * `volumechange` en phase de capture et ne compte qu'une vidéo vraiment
 * regardée (en lecture, son audible, `readyState >= 2`, au moins
 * 200 × 112 px affichés). Il prévient Nyx par `addWebMessageListener`
 * (objet `nyx_pip`, aucun objet Java exposé à la page). Seul l'onglet
 * courant pilote la miniature ; l'état des autres est gardé pour quand ils
 * redeviennent courants.
 *
 * Dans la miniature, le cadre qui a signalé la vidéo la met en plein cadre
 * (`html.nyx-pip`, vidéo marquée `data-nyx-pip`) ; tout est rendu à la
 * sortie. Fermer la miniature met la vidéo en pause.
 */
class VideoPip(
    private val activity: ComponentActivity,
    /** Onglet courant (null : aucun). */
    private val current: () -> BrowserTab?,
    /** Vidéo en plein écran (vue personnalisée) : pas de miniature auto. */
    private val customFullscreen: () -> Boolean,
) {
    private class Report(val playing: Boolean, val w: Int, val h: Int, val proxy: JavaScriptReplyProxy?)

    private val scripts = WeakHashMap<WebView, ScriptHandler>()
    private val reports = WeakHashMap<WebView, Report>()

    /** Cadre qui a mis sa vidéo en plein cadre (à rétablir en sortie). */
    private var shown: JavaScriptReplyProxy? = null
    var inPip = false
        private set

    private val supported: Boolean =
        activity.packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE) &&
            WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT) &&
            WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)

    /** À appeler avant le premier chargement de la WebView. */
    fun attach(webView: WebView) {
        if (!supported) return
        try {
            WebViewCompat.addWebMessageListener(webView, CHANNEL, setOf("*")) { view, message, _, _, proxy ->
                onMessage(view, message.data, proxy)
            }
            scripts[webView] = WebViewCompat.addDocumentStartJavaScript(webView, SCRIPT, setOf("*"))
        } catch (e: RuntimeException) {
            // IllegalArgument (règle refusée), WebView trop ancienne…
            Log.w(TAG, "Miniature vidéo indisponible", e)
            detach(webView)
        }
    }

    /** Onglet fermé : script et écouteur retirés (aucune référence gardée). */
    fun detach(webView: WebView) {
        reports.remove(webView)?.proxy?.let { if (it === shown) shown = null }
        scripts.remove(webView)?.remove()
        if (supported) {
            try {
                WebViewCompat.removeWebMessageListener(webView, CHANNEL)
            } catch (e: RuntimeException) {
                Log.w(TAG, "Écouteur de miniature déjà retiré", e)
            }
        }
        update()
    }

    /** Nouveau document principal : plus aucune vidéo connue dans cet onglet. */
    fun reset(webView: WebView) {
        if (reports.remove(webView) != null && webView === current()?.webView) update()
    }

    private fun onMessage(view: WebView, data: String?, proxy: JavaScriptReplyProxy) {
        if (data == null || data.length > 200) return
        val report = try {
            val o = JSONObject(data)
            Report(
                o.optBoolean("playing", false),
                o.optInt("w", 0).coerceIn(0, 16384),
                o.optInt("h", 0).coerceIn(0, 16384),
                proxy,
            )
        } catch (e: JSONException) {
            return
        }
        // Un cadre qui s'arrête n'efface pas la vidéo d'un autre cadre.
        val previous = reports[view]
        if (!report.playing && previous != null && previous.playing && previous.proxy !== proxy) return
        reports[view] = report
        if (view === current()?.webView) update()
    }

    /** Vidéo éligible dans l'onglet courant (réglage, page, plein écran). */
    private fun eligible(): Report? {
        if (!supported || !enabled(activity) || customFullscreen()) return null
        val tab = current() ?: return null
        if (NewTabPage.isNewTab(tab.pageUrl) || tab.pageUrl.isEmpty()) return null
        return reports[tab.webView]?.takeIf { it.playing }
    }

    private fun params(report: Report?): PictureInPictureParams {
        val builder = PictureInPictureParams.Builder()
        if (report != null) aspect(report.w, report.h)?.let { builder.setAspectRatio(it) }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) builder.setAutoEnterEnabled(report != null)
        return builder.build()
    }

    /**
     * Android 12+ : entrée automatique armée seulement quand une vidéo
     * joue (onglet changé, réglage, message de la page). Paramètres remis à
     * zéro sinon.
     */
    fun update() {
        if (!supported || Build.VERSION.SDK_INT < Build.VERSION_CODES.S || inPip) return
        try {
            activity.setPictureInPictureParams(params(eligible()))
        } catch (e: IllegalStateException) {
            Log.w(TAG, "Paramètres de miniature refusés", e)
        } catch (e: IllegalArgumentException) {
            Log.w(TAG, "Paramètres de miniature refusés", e)
        }
    }

    /** Avant Android 12 : `onUserLeaveHint` → miniature si une vidéo joue. */
    fun onUserLeaveHint() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) return
        val report = eligible() ?: return
        try {
            activity.enterPictureInPictureMode(params(report))
        } catch (e: IllegalStateException) {
            Log.w(TAG, "Miniature refusée", e)
        } catch (e: IllegalArgumentException) {
            Log.w(TAG, "Miniature refusée", e)
        }
    }

    /**
     * Entrée : la vidéo passe en plein cadre. Sortie : tout est rendu ; si
     * l'activité n'est plus visible, la miniature a été fermée → pause.
     */
    fun onPipModeChanged(inPictureInPicture: Boolean) {
        inPip = inPictureInPicture
        if (inPictureInPicture) {
            val tab = current()
            val proxy = tab?.let { reports[it.webView] }?.takeIf { it.playing }?.proxy
            shown = proxy
            post(proxy, "enter")
        } else {
            post(shown, "exit")
            if (!activity.lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) onClosed()
            shown = null
            update()
        }
    }

    /**
     * Lecteur Nyx : la vidéo regardée dans l'onglet [tab] (quel que soit son
     * cadre, iframe comprise) se met en pause.
     */
    fun pauseVideo(tab: BrowserTab) {
        val webView = tab.webViewOrNull ?: return
        post(reports[webView]?.proxy, "pause")
    }

    /** Miniature fermée (glissée hors de l'écran) : la vidéo s'arrête. */
    fun onClosed() {
        val tab = current() ?: return
        post(reports[tab.webView]?.proxy ?: shown, "pause")
    }

    private fun post(proxy: JavaScriptReplyProxy?, command: String) {
        try {
            proxy?.postMessage(command)
        } catch (e: RuntimeException) {
            // Cadre détruit entre-temps.
            Log.w(TAG, "Cadre vidéo disparu", e)
        }
    }

    companion object {
        private const val TAG = "NyxPip"
        private const val CHANNEL = "nyx_pip"
        private const val PREFS = "nyx_pip"
        private const val KEY_AUTO = "auto"
        /** Bornes d'Android pour une miniature : 1:2.39 à 2.39:1. */
        private const val MAX_RATIO = 2.39f

        fun enabled(context: Context): Boolean =
            context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY_AUTO, true)

        fun setEnabled(context: Context, on: Boolean) {
            context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .edit().putBoolean(KEY_AUTO, on).apply()
        }

        /** Format de la vidéo, ramené dans les bornes d'Android ; null si inconnu. */
        fun aspect(w: Int, h: Int): Rational? {
            if (w <= 0 || h <= 0) return null
            val ratio = w.toFloat() / h
            return when {
                ratio > MAX_RATIO -> Rational(239, 100)
                ratio < 1f / MAX_RATIO -> Rational(100, 239)
                else -> Rational(w, h)
            }
        }

        /**
         * Injecté au début de chaque document, dans tous les cadres. `nyx_pip`
         * n'existe que dans les WebView de Nyx ; rien n'est exposé d'autre.
         */
        private val SCRIPT = """
            (function () {
              if (window.__nyxPip || !window.nyx_pip) return;
              window.__nyxPip = true;
              var ch = window.nyx_pip, MARK = 'data-nyx-pip', cur = null, last = '', timer = 0, styled = false;
              function watched(v) {
                if (v.paused || v.ended || v.muted || !(v.volume > 0) || v.readyState < 2) return false;
                var r = v.getBoundingClientRect();
                return r.width >= 200 && r.height >= 112;
              }
              function pick() {
                var best = null, area = 0, list = document.getElementsByTagName('video');
                for (var i = 0; i < list.length; i++) {
                  if (!watched(list[i])) continue;
                  var r = list[i].getBoundingClientRect(), a = r.width * r.height;
                  if (a > area) { area = a; best = list[i]; }
                }
                return best;
              }
              function report() {
                timer = 0;
                var v = pick(), root = document.documentElement;
                if (root && root.classList.contains('nyx-pip')) return;
                if (cur && cur !== v) cur.removeAttribute(MARK);
                cur = v;
                var msg = '{"playing":false,"w":0,"h":0}';
                if (v) {
                  v.setAttribute(MARK, '');
                  var r = v.getBoundingClientRect();
                  msg = JSON.stringify({ playing: true, w: v.videoWidth || Math.round(r.width), h: v.videoHeight || Math.round(r.height) });
                }
                if (msg !== last) { last = msg; ch.postMessage(msg); }
              }
              function schedule() { if (!timer) timer = setTimeout(report, 300); }
              ['play', 'playing', 'pause', 'ended', 'volumechange', 'emptied'].forEach(function (e) {
                document.addEventListener(e, schedule, true);
              });
              function style() {
                if (styled) return;
                styled = true;
                var s = document.createElement('style');
                s.textContent =
                  'html.nyx-pip,html.nyx-pip body{overflow:hidden!important;background:#000!important}' +
                  'html.nyx-pip body::before{content:"";position:fixed;inset:0;background:#000;z-index:2147483646}' +
                  'html.nyx-pip [data-nyx-pip]{position:fixed!important;inset:0!important;width:100vw!important;' +
                  'height:100vh!important;max-width:none!important;max-height:none!important;margin:0!important;' +
                  'object-fit:contain!important;background:#000!important;transform:none!important;' +
                  'z-index:2147483647!important}';
                (document.head || document.documentElement).appendChild(s);
              }
              ch.onmessage = function (e) {
                var root = document.documentElement;
                if (e.data === 'enter' && cur && root) { style(); root.classList.add('nyx-pip'); }
                else if (e.data === 'exit' && root) { root.classList.remove('nyx-pip'); last = ''; schedule(); }
                else if (e.data === 'pause' && cur) { cur.pause(); }
              };
            })();
        """.trimIndent()
    }
}
