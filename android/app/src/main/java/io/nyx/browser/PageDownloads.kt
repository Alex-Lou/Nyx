package io.nyx.browser

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.util.Base64
import android.webkit.JavascriptInterface
import android.webkit.URLUtil
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.FileProvider
import org.json.JSONObject
import java.io.File
import java.util.UUID

/**
 * Fichiers fabriqués DANS la page (`blob:` et `data:`), que le gestionnaire
 * de téléchargements d'Android ne sait pas aller chercher : export des mots
 * de passe de Google, factures générées, exports CSV…
 *
 * · `data:` : décodé directement ici.
 * · `blob:` : la page relit son propre fichier (fetch + FileReader) et le
 *   remet à Nyx par le pont [BRIDGE], qui n'accepte QUE le jeton aléatoire
 *   de la demande en cours (une page ne peut rien y déposer d'elle-même).
 *
 * Ensuite : fichier CSV (souvent des mots de passe) → « Partager » (WuOS,
 * Nyx…) ou « Enregistrer » ; autre fichier → Téléchargements. La copie
 * temporaire de partage est effacée peu après, et au lancement suivant :
 * rien ne reste en clair dans le cache de Nyx.
 */
class PageDownloads(
    private val activity: AppCompatActivity,
    /** Permission de stockage (Android 9 et moins), comme les téléchargements http. */
    private val askStorage: (onGranted: () -> Unit) -> Unit,
) {
    private val main = Handler(Looper.getMainLooper())
    private val pending = HashMap<String, Pending>()

    private data class Pending(val name: String, val mime: String)

    /** Pont posé sur chaque WebView (avant son premier chargement). */
    fun attach(webView: WebView) {
        webView.addJavascriptInterface(Bridge(), BRIDGE)
    }

    fun detach(webView: WebView) {
        webView.removeJavascriptInterface(BRIDGE)
    }

    /** Téléchargement `blob:`/`data:` demandé par la page de [webView]. */
    fun start(webView: WebView, url: String, contentDisposition: String?, mimeType: String?) {
        val mime = mimeType?.takeIf { it.isNotBlank() } ?: "application/octet-stream"
        val name = NyxCore.safeSanitizeFilename(URLUtil.guessFileName(url, contentDisposition, mime))
        if (url.startsWith("data:", ignoreCase = true)) {
            val bytes = decodeDataUrl(url)
            if (bytes == null) NyxToast.show(activity, R.string.download_unsupported) else deliver(bytes, name, mime)
            return
        }
        val token = UUID.randomUUID().toString()
        pending[token] = Pending(name, mime)
        // Oubli si la page ne répond jamais (blob déjà révoqué…).
        main.postDelayed({ if (pending.remove(token) != null) NyxToast.show(activity, R.string.page_file_lost) }, TIMEOUT_MS)
        val script = """
            (function(){var T=${JSONObject.quote(token)},U=${JSONObject.quote(url)},P=window.$BRIDGE;
            if(!P)return;
            fetch(U).then(function(r){return r.blob()}).then(function(b){
              if(b.size>$MAX_BYTES){P.deliver(T,'',"size");return}
              var f=new FileReader();
              f.onload=function(){var s=String(f.result);P.deliver(T,s.substring(s.indexOf(',')+1),'')};
              f.onerror=function(){P.deliver(T,'','read')};
              f.readAsDataURL(b)
            }).catch(function(){P.deliver(T,'','fetch')})})()
        """.trimIndent()
        webView.evaluateJavascript(script, null)
    }

    private inner class Bridge {
        @JavascriptInterface
        fun deliver(token: String?, base64: String?, error: String?) {
            // Fil du pont : tout se décide sur le fil principal.
            main.post { onDelivered(token.orEmpty(), base64.orEmpty(), error.orEmpty()) }
        }
    }

    private fun onDelivered(token: String, base64: String, error: String) {
        val request = pending.remove(token) ?: return
        if (activity.isFinishing || activity.isDestroyed) return
        if (error.isNotEmpty()) {
            NyxToast.show(activity, if (error == "size") R.string.page_file_too_big else R.string.page_file_lost)
            return
        }
        val bytes = try {
            Base64.decode(base64, Base64.DEFAULT)
        } catch (e: IllegalArgumentException) {
            NyxToast.show(activity, R.string.page_file_lost)
            return
        }
        deliver(bytes, request.name, request.mime)
    }

    private fun deliver(bytes: ByteArray, name: String, mime: String) {
        val csv = name.endsWith(".csv", ignoreCase = true) || mime.contains("csv", ignoreCase = true)
        if (!csv) {
            save(bytes, name, mime)
            return
        }
        // CSV : souvent des mots de passe (export Google…). Partager d'abord.
        val csvMime = if (mime.contains("csv", ignoreCase = true)) mime else "text/csv"
        NyxMessage.show(
            activity,
            title = activity.getString(R.string.page_file_ready, name),
            text = activity.getString(R.string.page_file_ready_text),
            primary = activity.getString(R.string.page_file_share),
            onPrimary = { share(bytes, name, csvMime) },
            secondary = activity.getString(R.string.page_file_save),
            onSecondary = { save(bytes, name, csvMime) },
        )
    }

    /** Partage par une copie temporaire (effacée peu après, et au lancement suivant). */
    private fun share(bytes: ByteArray, name: String, mime: String) {
        val dir = File(activity.cacheDir, SHARE_DIR)
        val file = File(dir, name)
        try {
            dir.mkdirs()
            file.writeBytes(bytes)
        } catch (e: Exception) {
            file.delete()
            NyxToast.show(activity, R.string.page_file_lost)
            return
        }
        val uri = FileProvider.getUriForFile(activity, AUTHORITY, file)
        val send = Intent(Intent.ACTION_SEND).apply {
            type = mime
            putExtra(Intent.EXTRA_STREAM, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        try {
            activity.startActivity(Intent.createChooser(send, activity.getString(R.string.page_file_share)))
        } catch (e: Exception) {
            file.delete()
            NyxToast.show(activity, R.string.page_file_lost)
            return
        }
        main.postDelayed({ file.delete() }, SHARE_KEEP_MS)
    }

    /** Fichier dans Téléchargements (MediaStore sur Android 10+). */
    private fun save(bytes: ByteArray, name: String, mime: String) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val ok = runCatching {
                val values = ContentValues().apply {
                    put(MediaStore.Downloads.DISPLAY_NAME, name)
                    put(MediaStore.Downloads.MIME_TYPE, mime)
                    put(MediaStore.Downloads.IS_PENDING, 1)
                }
                val resolver = activity.contentResolver
                val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                    ?: error("insertion refusée")
                resolver.openOutputStream(uri)?.use { it.write(bytes) } ?: error("écriture refusée")
                values.clear()
                values.put(MediaStore.Downloads.IS_PENDING, 0)
                resolver.update(uri, values, null, null)
            }.isSuccess
            NyxToast.show(activity, if (ok) activity.getString(R.string.page_file_saved, name) else activity.getString(R.string.page_file_save_failed))
            return
        }
        askStorage {
            val ok = runCatching {
                @Suppress("DEPRECATION")
                val dir = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
                dir.mkdirs()
                File(dir, name).writeBytes(bytes)
            }.isSuccess
            NyxToast.show(activity, if (ok) activity.getString(R.string.page_file_saved, name) else activity.getString(R.string.page_file_save_failed))
        }
    }

    companion object {
        private const val BRIDGE = "NyxPageFile"
        private const val AUTHORITY = "io.nyx.browser.journal"
        /** Sous-dossier du cache partagé (`res/xml/nyx_log_paths.xml`). */
        private const val SHARE_DIR = "partage"
        private const val MAX_BYTES = 30 * 1024 * 1024
        private const val TIMEOUT_MS = 20_000L
        /** Le temps pour l'appli choisie de lire le fichier. */
        private const val SHARE_KEEP_MS = 120_000L

        /** Au lancement : copies de partage d'une session précédente effacées. */
        fun purge(context: Context) {
            File(context.cacheDir, SHARE_DIR).listFiles()?.forEach { it.delete() }
        }

        /** `data:[mime][;base64],contenu` → octets, `null` si illisible. */
        fun decodeDataUrl(url: String): ByteArray? {
            val comma = url.indexOf(',')
            if (comma < 0) return null
            val meta = url.substring(5, comma)
            val payload = url.substring(comma + 1)
            return try {
                if (meta.endsWith(";base64", ignoreCase = true)) {
                    Base64.decode(payload, Base64.DEFAULT)
                } else {
                    java.net.URLDecoder.decode(payload.replace("+", "%2B"), "UTF-8").toByteArray(Charsets.UTF_8)
                }
            } catch (e: IllegalArgumentException) {
                null
            }
        }
    }
}
