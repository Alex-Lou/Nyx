package io.nyx.browser

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.webkit.WebView
import org.json.JSONObject

/**
 * Famille WuOS : « Regarder ensemble dans WuCiné » (menu ⋮ du téléphone).
 *
 * Cadre validé par Alex :
 * · seulement vers le VRAI WuCiné (`app.wucine`, certificat figé) ;
 * · toujours l'adresse de la page et son titre (l'autre téléphone ouvre la
 *   page lui-même) ;
 * · pour CE téléphone seulement, l'adresse du flux vidéo direct + User-Agent
 *   + Referer, et uniquement si la page le lit déjà sans protection : aucune
 *   vidéo de la page sous DRM (EME, `video.mediaKeys`), flux http(s) ;
 * · jamais de cookies, jamais en navigation privée, aucun contournement.
 */
object WuCine {
    private const val PACKAGE = "app.wucine"
    private const val ACTION = "app.wucine.action.WATCH_TOGETHER"
    /** Certificat de signature de WuCiné (CN=WuCine, O=CybWu). */
    private const val CERT_SHA256 = "5f25a2ea81c3501b87c4f0dc02e9ae77530fabd1b01f8cfc1540bce7d998d05c"

    private val STREAM = Regex("""\.(m3u8|mpd|mp4)$""", RegexOption.IGNORE_CASE)

    /** WuCiné installé ET signé du bon certificat ? */
    fun available(context: Context): Boolean {
        val pm = context.packageManager
        val expected = CERT_SHA256.chunked(2).map { it.toInt(16).toByte() }.toByteArray()
        return runCatching {
            pm.getPackageInfo(PACKAGE, 0)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                pm.hasSigningCertificate(PACKAGE, expected, PackageManager.CERT_INPUT_SHA256)
            } else {
                @Suppress("DEPRECATION")
                val sigs = pm.getPackageInfo(PACKAGE, PackageManager.GET_SIGNATURES).signatures.orEmpty()
                sigs.isNotEmpty() && sigs.all {
                    java.security.MessageDigest.getInstance("SHA-256").digest(it.toByteArray()).contentEquals(expected)
                }
            }
        }.getOrDefault(false)
    }

    /**
     * Fil réseau : requête de sous-ressource vue par l'onglet. Le premier
     * manifeste HLS/DASH (ou à défaut un .mp4) est retenu pour la page.
     */
    fun observe(tab: BrowserTab, uri: Uri) {
        if (tab.isPrivate) return
        val scheme = uri.scheme?.lowercase()
        if (scheme != "http" && scheme != "https") return
        val path = uri.path ?: return
        val ext = STREAM.find(path)?.groupValues?.get(1)?.lowercase() ?: return
        val current = tab.seenStream
        // Un manifeste l'emporte sur un .mp4 (souvent une pub ou un aperçu).
        if (current == null || (current.endsWith(".mp4", true) && ext != "mp4")) {
            tab.seenStream = uri.toString()
        }
    }

    /** Menu : lit la page (titre, vidéo, DRM) puis envoie à WuCiné. */
    fun send(activity: android.app.Activity, tab: BrowserTab, webView: WebView) {
        val page = tab.pageUrl
        if (tab.isPrivate || !(page.startsWith("https://") || page.startsWith("http://"))) return
        webView.evaluateJavascript(PROBE) { raw ->
            val info = runCatching {
                // evaluateJavascript rend une chaîne JSON encodée.
                JSONObject(JSONObject("{\"v\":$raw}").getString("v"))
            }.getOrNull()
            val protectedMedia = info?.optBoolean("eme", true) ?: true
            val videoSrc = info?.optString("src").orEmpty()
            val ua = webView.settings.userAgentString.orEmpty()
            val intent = Intent(ACTION)
                .setPackage(PACKAGE)
                .putExtra("page_url", page)
                .putExtra("title", tab.title.ifEmpty { info?.optString("title").orEmpty() })
            val stream = when {
                protectedMedia -> null
                videoSrc.startsWith("https://") || videoSrc.startsWith("http://") -> videoSrc
                else -> tab.seenStream
            }
            if (stream != null && info?.optBoolean("video") == true) {
                intent.putExtra("stream_url", stream)
                    .putExtra("stream_mime", mimeOf(stream))
                    .putExtra("user_agent", ua)
                    .putExtra("referer", page)
            }
            try {
                activity.startActivity(intent)
            } catch (e: Exception) {
                NyxToast.show(activity, R.string.wucine_unavailable)
            }
        }
    }

    private fun mimeOf(url: String): String {
        val path = Uri.parse(url).path.orEmpty().lowercase()
        return when {
            path.endsWith(".m3u8") -> "application/x-mpegURL"
            path.endsWith(".mpd") -> "application/dash+xml"
            else -> "video/mp4"
        }
    }

    /** Vidéos du document principal : présence, protection DRM, source directe. */
    private const val PROBE = """(function(){try{var v=[].slice.call(document.querySelectorAll('video'));
var eme=v.some(function(x){return !!x.mediaKeys});
var src='';v.forEach(function(x){var s=x.currentSrc||x.src||'';if(!src&&/^https?:/i.test(s))src=s});
return JSON.stringify({video:v.length>0,eme:eme,src:src,title:document.title||''})}catch(e){return JSON.stringify({video:false,eme:true})}})()"""
}
