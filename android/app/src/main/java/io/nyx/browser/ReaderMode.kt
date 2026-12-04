package io.nyx.browser

import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import org.json.JSONException
import org.json.JSONObject
import java.io.IOException
import java.lang.ref.WeakReference
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * « Mode lecture » (menu ⋮) : extrait l'article de l'onglet et l'ouvre
 * dans [ReaderActivity].
 *
 *  1. Scripts lus depuis l'APK (`assets/reader/`, hors du thread UI, gardés
 *     en mémoire) : Readability.js de Mozilla + `extract.js`, enveloppés
 *     dans une fonction anonyme — jamais de téléchargement.
 *  2. Exécution dans la page (`evaluateJavascript`) sur une copie du
 *     document ; résultat JSON non fiable.
 *  3. Nettoyage en Rust ([NyxReader.safePrepare], liste blanche stricte),
 *     sur un fil de travail.
 *  4. Affichage, ou toast « Pas d'article… ».
 *
 * Aucune référence forte à l'activité ni à la WebView n'est gardée pendant
 * le travail (références faibles) : rien ne fuit si l'onglet se ferme.
 */
object ReaderMode {
    private const val TAG = "NyxReader"
    private const val READABILITY = "reader/Readability.js"
    private const val EXTRACT = "reader/extract.js"

    /** Au-delà, une extraction sans réponse est considérée perdue. */
    private const val TIMEOUT_MS = 20_000L

    private val main = Handler(Looper.getMainLooper())

    /** Lecture des scripts et nettoyage Rust, l'un après l'autre. */
    private val worker: ExecutorService = Executors.newSingleThreadExecutor { r ->
        Thread(r, "nyx-reader").apply { isDaemon = true }
    }

    /** Script complet, lu une fois par processus (~90 Ko). */
    @Volatile private var script: String? = null

    /** Extraction en cours depuis (horloge `uptimeMillis`, thread UI ; 0 = aucune). */
    private var busySince = 0L

    /** Page lisible ? (http/https seulement : ni page interne, ni `data:`.) */
    fun canRead(url: String?): Boolean {
        if (url.isNullOrEmpty()) return false
        val scheme = Uri.parse(url).scheme?.lowercase()
        return scheme == "http" || scheme == "https"
    }

    /** Lance l'extraction pour [tab] (thread UI). */
    fun open(activity: AppCompatActivity, tab: BrowserTab) {
        val webView = tab.webViewOrNull ?: return
        // Adresse vue par la WebView : comparée telle quelle au retour du script.
        val url = webView.url ?: tab.pageUrl
        if (!canRead(url)) {
            NyxToast.show(activity, R.string.reader_none)
            return
        }
        val now = SystemClock.uptimeMillis()
        if (busySince != 0L && now - busySince < TIMEOUT_MS) return
        busySince = now
        val request = Request(WeakReference(activity), WeakReference(webView), url, tab.isPrivate)
        val appContext = activity.applicationContext
        worker.execute {
            val js = loadScript(appContext)
            main.post { if (js == null) finish(request, R.string.reader_failed) else inject(request, js) }
        }
    }

    /** Une demande : tout en références faibles. */
    private class Request(
        val activity: WeakReference<AppCompatActivity>,
        val webView: WeakReference<WebView>,
        val url: String,
        val isPrivate: Boolean,
    ) {
        fun liveActivity(): AppCompatActivity? =
            activity.get()?.takeIf { !it.isFinishing && !it.isDestroyed }
    }

    private fun inject(request: Request, js: String) {
        val webView = request.webView.get()
        if (webView == null || request.liveActivity() == null) {
            busySince = 0L
            return
        }
        try {
            webView.evaluateJavascript(js) { result -> onExtracted(request, result) }
        } catch (e: RuntimeException) {
            // WebView détruite entre-temps.
            finish(request, R.string.reader_failed)
        }
    }

    private fun onExtracted(request: Request, result: String?) {
        // La page a changé pendant l'extraction : le résultat ne correspond plus.
        val current = request.webView.get()?.url
        if (current != null && current != request.url) {
            busySince = 0L
            return
        }
        if (result.isNullOrEmpty() || result == "null") {
            finish(request, R.string.reader_none)
            return
        }
        worker.execute {
            val article = parse(NyxReader.safePrepare(result, request.url), request)
            main.post {
                val activity = request.liveActivity()
                if (activity == null) {
                    busySince = 0L
                } else if (article == null) {
                    finish(request, R.string.reader_none)
                } else {
                    busySince = 0L
                    ReaderActivity.open(activity, article, request.webView)
                }
            }
        }
    }

    /** Fin sans article : toast si l'écran est encore là. */
    private fun finish(request: Request, message: Int) {
        busySince = 0L
        request.liveActivity()?.let { NyxToast.show(it, message) }
    }

    /** JSON nettoyé par Rust → article, `null` si rien de lisible. */
    private fun parse(json: String, request: Request): ReaderActivity.Article? = try {
        val o = JSONObject(json)
        if (!o.optBoolean("found", false)) {
            null
        } else {
            ReaderActivity.Article(
                pageUrl = request.url,
                isPrivate = request.isPrivate,
                title = o.optString("title"),
                site = o.optString("site"),
                byline = o.optString("byline"),
                lang = o.optString("lang"),
                dir = o.optString("dir"),
                html = o.optString("html"),
                minutes = o.optInt("minutes", 1),
            )
        }
    } catch (e: JSONException) {
        null
    }

    /**
     * Readability + extracteur dans une fonction anonyme : `module` y vaut
     * `undefined`, rien n'atterrit dans les globales de la page ; la valeur
     * de l'appel est le résultat d'`evaluateJavascript`.
     */
    private fun loadScript(context: Context): String? {
        script?.let { return it }
        return try {
            val readability = context.assets.open(READABILITY).bufferedReader(Charsets.UTF_8).use { it.readText() }
            val extract = context.assets.open(EXTRACT).bufferedReader(Charsets.UTF_8).use { it.readText() }
            val built = "(function (module) {\n$readability\n;\n$extract\nreturn nyxReaderExtract();\n})(undefined);"
            script = built
            built
        } catch (e: IOException) {
            Log.e(TAG, "Scripts du mode lecture illisibles", e)
            null
        }
    }
}
