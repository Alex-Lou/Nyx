package io.nyx.browser

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.InputFilter
import android.text.InputType
import android.util.Base64
import android.util.Log
import android.view.Gravity
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.EditText
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.ColorUtils
import androidx.core.graphics.drawable.IconCompat
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import org.json.JSONException
import org.json.JSONObject
import org.json.JSONTokener
import java.security.SecureRandom

/**
 * « Installer l'application… » : lit le manifeste DANS la page (mêmes
 * cookies, `fetch(…, {credentials:'include'})`, ≤ 64 Kio), le fait
 * analyser par Rust (`NyxCore.webAppFromManifest`), télécharge l'icône de
 * la même façon (≤ 1 Mio, type vérifié par magic bytes), puis demande
 * confirmation (icône, nom modifiable, origine) avant d'enregistrer l'appli
 * ([WebAppStore]) et d'épingler son raccourci.
 *
 * Lanceur sans raccourcis épinglés : l'appli reste installée et s'ouvre
 * depuis Réglages › Applications installées (message explicite).
 */
object WebAppInstaller {
    private const val TAG = "NyxWebAppInstall"
    private const val POLL_MS = 150L
    private const val TIMEOUT_MS = 10_000L
    private const val MAX_MANIFEST_CHARS = 65_536
    private const val MAX_ICON_BYTES = 1_048_576

    /** Taille de l'icône adaptative (108 dp à xxxhdpi). */
    private const val ADAPTIVE_PX = 432

    private val random = SecureRandom()
    private val main = Handler(Looper.getMainLooper())

    fun start(activity: AppCompatActivity, webView: WebView, pageUrl: String) {
        if (!NyxCore.safeCanInstall(pageUrl)) {
            Toast.makeText(activity, R.string.webapp_not_installable, Toast.LENGTH_SHORT).show()
            return
        }
        Toast.makeText(activity, R.string.webapp_reading, Toast.LENGTH_SHORT).show()
        runAsync(activity, webView, collectJs(MAX_MANIFEST_CHARS)) { raw ->
            val info = raw?.let { parseObject(it) }
            if (info == null) {
                Toast.makeText(activity, R.string.webapp_read_failed, Toast.LENGTH_SHORT).show()
                return@runAsync
            }
            val url = str(info, "url").ifEmpty { pageUrl }
            val json = NyxCore.webAppFromManifest(
                str(info, "manifest"),
                str(info, "href"),
                url,
                str(info, "title"),
                str(info, "icon"),
            ).orEmpty()
            val parsed = parseObject(json)
            val app = parsed?.let { WebAppStore.fromJson(it) }
            if (parsed == null || app == null) {
                Toast.makeText(activity, R.string.webapp_not_installable, Toast.LENGTH_SHORT).show()
                return@runAsync
            }
            confirm(activity, webView, app, str(parsed, "icon"))
        }
    }

    // ── Dialogue de confirmation ──────────────────────────────────────────

    private fun confirm(activity: AppCompatActivity, webView: WebView, app: InstalledApp, iconUrl: String) {
        val pad = NyxUi.dp(activity, 20)
        val bg = backgroundOf(activity, app)
        var icon: Bitmap? = null

        val preview = ImageView(activity).apply {
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(bg)
            }
            clipToOutline = true
            scaleType = ImageView.ScaleType.FIT_CENTER
            setImageBitmap(maskPreview(adaptiveIcon(null, bg, app.label)))
            contentDescription = activity.getString(R.string.webapp_icon)
        }
        val name = EditText(activity).apply {
            setText(app.label)
            setSelection(text.length)
            setSingleLine(true)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
            filters = arrayOf<InputFilter>(InputFilter.LengthFilter(40))
            hint = activity.getString(R.string.webapp_name_hint)
            setTextColor(NyxUi.color(activity, R.color.nyx_text))
            setHintTextColor(NyxUi.color(activity, R.color.nyx_dim))
        }
        val origin = TextView(activity).apply {
            text = app.origin
            textSize = 13f
            setTextColor(NyxUi.color(activity, R.color.nyx_dim))
        }
        val note = TextView(activity).apply {
            text = activity.getString(R.string.webapp_install_note)
            textSize = 12f
            setTextColor(NyxUi.color(activity, R.color.nyx_dim))
            setPadding(0, NyxUi.dp(activity, 12), 0, 0)
        }
        val head = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            val size = NyxUi.dp(activity, 64)
            addView(preview, LinearLayout.LayoutParams(size, size).apply { marginEnd = NyxUi.dp(activity, 16) })
            addView(
                LinearLayout(activity).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(name, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
                    addView(origin)
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
        }
        val box = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, NyxUi.dp(activity, 8), pad, 0)
            addView(head)
            addView(note)
        }

        var open = true
        val dialog = MaterialAlertDialogBuilder(activity)
            .setTitle(R.string.webapp_install_title)
            .setView(box)
            .setPositiveButton(R.string.webapp_install) { _, _ ->
                val label = cleanLabel(name.text.toString()).ifEmpty { app.label }
                install(activity, app.copy(label = label), icon)
            }
            .setNegativeButton(R.string.cancel, null)
            .create()
        dialog.setOnDismissListener { open = false }
        dialog.show()

        // L'icône arrive pendant que le dialogue est affiché (repli : initiale).
        if (iconUrl.isNotEmpty()) {
            fetchIcon(activity, webView, iconUrl) { bitmap ->
                if (bitmap == null || !open) return@fetchIcon
                icon = bitmap
                preview.setImageBitmap(maskPreview(adaptiveIcon(bitmap, bg, app.label)))
            }
        }
    }

    private fun cleanLabel(s: String): String =
        s.filter { !it.isISOControl() && it.code !in 0x202A..0x202E && it.code !in 0x2066..0x2069 }.trim().take(40)

    // ── Installation ──────────────────────────────────────────────────────

    private fun install(activity: AppCompatActivity, app: InstalledApp, source: Bitmap?) {
        val adaptive = adaptiveIcon(source, backgroundOf(activity, app), app.label)
        WebAppStore.put(activity, app)
        WebAppStore.saveIcon(activity, app.id, adaptive)
        WebAppStore.reenableShortcut(activity, app.id)

        val pinned = try {
            ShortcutManagerCompat.isRequestPinShortcutSupported(activity) &&
                ShortcutManagerCompat.requestPinShortcut(activity, shortcut(activity, app, adaptive), null)
        } catch (e: RuntimeException) {
            // IllegalState (app pas au premier plan), IllegalArgument (icône)…
            Log.w(TAG, "Épinglage refusé", e)
            false
        }
        if (pinned) {
            // L'appli s'ouvre dès que l'icône est posée : soit au retour de la
            // fenêtre de confirmation du lanceur (onHostResumed), soit tout de
            // suite si le lanceur l'ajoute sans demander.
            pendingLaunch = app.id
            sawPause = false
            Handler(Looper.getMainLooper()).postDelayed({
                if (!sawPause && pendingLaunch == app.id) launchIfPinned(activity)
            }, AUTO_ADD_CHECK_MS)
            return
        }
        // Lanceur sans raccourcis épinglés : installée quand même (Réglages),
        // et ouverte directement.
        Toast.makeText(activity, activity.getString(R.string.webapp_no_pin, app.label), Toast.LENGTH_LONG).show()
        activity.startActivity(WebAppStore.launchIntent(activity, app.id))
    }

    // ── Ouverture après ajout de l'icône ──────────────────────────────────

    private const val AUTO_ADD_CHECK_MS = 1500L
    private var pendingLaunch: String? = null
    private var sawPause = false

    /** À appeler depuis onPause de l'activité qui a lancé l'installation. */
    fun onHostPaused() {
        if (pendingLaunch != null) sawPause = true
    }

    /** À appeler depuis onResume : la confirmation du lanceur vient de se fermer. */
    fun onHostResumed(activity: AppCompatActivity) {
        if (pendingLaunch != null && sawPause) launchIfPinned(activity)
    }

    /** Ouvre l'appli si l'utilisateur a bien ajouté l'icône (sinon : rien, il a annulé). */
    private fun launchIfPinned(activity: AppCompatActivity) {
        val id = pendingLaunch ?: return
        pendingLaunch = null
        val pinned = try {
            ShortcutManagerCompat.getShortcuts(activity, ShortcutManagerCompat.FLAG_MATCH_PINNED)
                .any { it.id == WebAppStore.SHORTCUT_PREFIX + id }
        } catch (e: RuntimeException) {
            Log.w(TAG, "Lecture des raccourcis épinglés impossible", e)
            false
        }
        if (pinned && !activity.isFinishing) {
            activity.startActivity(WebAppStore.launchIntent(activity, id))
        }
    }

    fun shortcut(activity: AppCompatActivity, app: InstalledApp, adaptive: Bitmap): ShortcutInfoCompat =
        ShortcutInfoCompat.Builder(activity, WebAppStore.SHORTCUT_PREFIX + app.id)
            .setShortLabel(app.label)
            .setLongLabel(app.name.ifEmpty { app.label })
            .setIcon(IconCompat.createWithAdaptiveBitmap(adaptive))
            .setIntent(WebAppStore.launchIntent(activity, app.id))
            .build()

    private fun backgroundOf(activity: AppCompatActivity, app: InstalledApp): Int =
        app.backgroundColor ?: app.themeColor ?: ContextCompat.getColor(activity, R.color.nyx_surface)

    /**
     * Icône adaptative 108 dp : fond uni (couleur de l'appli), icône du site
     * centrée dans la zone sûre (66 dp), ou l'initiale du nom à défaut.
     */
    fun adaptiveIcon(source: Bitmap?, background: Int, label: String): Bitmap {
        val size = ADAPTIVE_PX
        val out = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(out)
        canvas.drawColor(background or 0xFF000000.toInt())
        if (source != null && source.width > 0 && source.height > 0) {
            val inner = size * 0.56f
            val scale = inner / maxOf(source.width, source.height)
            val w = source.width * scale
            val h = source.height * scale
            val left = (size - w) / 2f
            val top = (size - h) / 2f
            canvas.drawBitmap(source, null, RectF(left, top, left + w, top + h), Paint(Paint.FILTER_BITMAP_FLAG))
        } else {
            val letter = label.trim().firstOrNull()?.uppercaseChar()?.toString() ?: "?"
            val light = ColorUtils.calculateLuminance(background or 0xFF000000.toInt()) > 0.5
            val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                color = if (light) Color.BLACK else Color.WHITE
                textSize = size * 0.32f
                textAlign = Paint.Align.CENTER
                isFakeBoldText = true
            }
            val y = size / 2f - (paint.descent() + paint.ascent()) / 2f
            canvas.drawText(letter, size / 2f, y, paint)
        }
        return out
    }

    /** Aperçu : la partie visible après masque du lanceur (72 dp sur 108). */
    private fun maskPreview(adaptive: Bitmap): Bitmap {
        val inset = adaptive.width / 6
        return Bitmap.createBitmap(adaptive, inset, inset, adaptive.width - 2 * inset, adaptive.height - 2 * inset)
    }

    // ── Icône : téléchargée par la page, vérifiée par Rust ─────────────────

    private fun fetchIcon(activity: AppCompatActivity, webView: WebView, url: String, done: (Bitmap?) -> Unit) {
        runAsync(activity, webView, iconJs(url, MAX_ICON_BYTES)) { raw ->
            val data = raw?.let { parseObject(it) }?.let { str(it, "data") }.orEmpty()
            done(decodeIcon(data))
        }
    }

    private fun decodeIcon(dataUrl: String): Bitmap? {
        val comma = dataUrl.indexOf(',')
        if (!dataUrl.startsWith("data:") || comma < 0) return null
        val bytes = try {
            Base64.decode(dataUrl.substring(comma + 1), Base64.DEFAULT)
        } catch (e: IllegalArgumentException) {
            return null
        }
        if (bytes.size > MAX_ICON_BYTES || NyxCore.iconKind(bytes).isNullOrEmpty()) return null
        // Bornes de décodage : une image géante ne doit pas saturer la mémoire.
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        var sample = 1
        while (maxOf(bounds.outWidth, bounds.outHeight) / sample > 1024) sample *= 2
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
    }

    // ── JS asynchrone : résultat déposé dans une variable, relevé par sondage ─

    /**
     * Exécute [script] (qui appelle `done(objet)`) et rend la chaîne JSON
     * déposée, ou `null` après [TIMEOUT_MS] (page partie, réseau lent).
     */
    private fun runAsync(activity: AppCompatActivity, webView: WebView, script: (String) -> String, done: (String?) -> Unit) {
        val key = "__nyx_" + nonce()
        val deadline = SystemClock.uptimeMillis() + TIMEOUT_MS
        try {
            webView.evaluateJavascript(script(key), null)
        } catch (e: RuntimeException) {
            done(null)
            return
        }
        val read = "(function(){var v=window['$key'];if(v===undefined||v===null)return null;" +
            "try{delete window['$key'];}catch(e){}return v;})()"
        fun poll() {
            if (activity.isFinishing || activity.isDestroyed) return
            try {
                webView.evaluateJavascript(read) { result ->
                    val value = decodeJsString(result)
                    when {
                        value != null -> done(value)
                        SystemClock.uptimeMillis() > deadline -> done(null)
                        else -> main.postDelayed({ poll() }, POLL_MS)
                    }
                }
            } catch (e: RuntimeException) {
                done(null) // WebView détruite (onglet fermé)
            }
        }
        main.postDelayed({ poll() }, POLL_MS)
    }

    /** Résultat d'`evaluateJavascript` (JSON) → chaîne, `null` sinon. */
    fun decodeJsString(result: String?): String? {
        if (result == null || result == "null" || !result.startsWith("\"")) return null
        return try {
            JSONTokener(result).nextValue() as? String
        } catch (e: JSONException) {
            null
        }
    }

    /** `optString` rend « null » pour un JSON null : chaîne vide à la place. */
    private fun str(o: JSONObject, key: String): String = if (o.isNull(key)) "" else o.optString(key)

    private fun parseObject(json: String): JSONObject? = try {
        if (json.isEmpty()) null else JSONObject(json)
    } catch (e: JSONException) {
        null
    }

    private fun nonce(): String {
        val b = ByteArray(8)
        random.nextBytes(b)
        return b.joinToString("") { "%02x".format(it) }
    }

    /** Lien du manifeste, titre, meilleure icône déclarée, manifeste lu (même session). */
    private fun collectJs(maxChars: Int): (String) -> String = { key ->
        """
        (function(){
          var K='$key';
          function done(o){ window[K]=JSON.stringify(o); }
          try {
            var m=document.querySelector('link[rel~="manifest"]');
            var out={href:m?m.href:'',title:document.title||'',icon:'',url:location.href,manifest:''};
            var best=-1;
            var links=document.querySelectorAll('link[rel~="icon"],link[rel~="apple-touch-icon"]');
            for(var i=0;i<links.length;i++){
              var l=links[i], s=0, sz=(l.getAttribute('sizes')||'').split(/\s+/);
              for(var j=0;j<sz.length;j++){ var n=parseInt(sz[j],10); if(n>s) s=n; }
              if(/apple-touch-icon/i.test(l.rel)) s=Math.max(s,180);
              if(s>best){ best=s; out.icon=l.href; }
            }
            if(!out.href){ done(out); return; }
            fetch(out.href,{credentials:'include'}).then(function(r){
              if(!r.ok) throw new Error('http');
              var len=parseInt(r.headers.get('content-length')||'0',10);
              if(len>$maxChars) throw new Error('size');
              return r.text();
            }).then(function(t){
              if(t.length<=$maxChars) out.manifest=t;
              done(out);
            }).catch(function(){ done(out); });
          } catch(e) { done({error:true}); }
        })();
        """.trimIndent()
    }

    /** Icône lue par la page (cookies, cache), renvoyée en data: URL bornée. */
    private fun iconJs(url: String, maxBytes: Int): (String) -> String = { key ->
        val quoted = JSONObject.quote(url)
        """
        (function(){
          var K='$key';
          function done(o){ window[K]=JSON.stringify(o); }
          try {
            fetch($quoted,{credentials:'include'}).then(function(r){
              if(!r.ok) throw new Error('http');
              return r.blob();
            }).then(function(b){
              if(b.size>$maxBytes) throw new Error('size');
              var fr=new FileReader();
              fr.onload=function(){ done({data:String(fr.result||'')}); };
              fr.onerror=function(){ done({}); };
              fr.readAsDataURL(b);
            }).catch(function(){ done({}); });
          } catch(e) { done({}); }
        })();
        """.trimIndent()
    }
}
