package io.nyx.browser

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.animation.DecelerateInterpolator
import android.webkit.WebResourceRequest
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.graphics.ColorUtils
import androidx.core.view.ViewCompat
import androidx.media3.common.PlaybackException
import com.google.android.material.bottomsheet.BottomSheetDialog
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.lang.ref.WeakReference

/**
 * Lecteur Nyx : les vidéos d'une page lues dans le lecteur de Nyx
 * ([LecteurActivity]), sans la pub ni les faux boutons posés dessus.
 *
 * · Détection ([observe], fils réseau) : les requêtes déjà laissées passer
 *   par NyxGuard sont regardées au passage — extension du chemin et
 *   quelques comparaisons de chaînes, aucune requête en plus, aucun appel
 *   au fil d'interface. Liste bornée par onglet ([FluxList]), remise à
 *   zéro à chaque document principal, jamais en navigation privée.
 * · Pastille ([Ui]) : « ▶ Lecteur Nyx N » en bas à droite de la page, après
 *   un court délai. Au toucher, la sonde ([PROBE]) lit les `<video>` du
 *   document : DRM (EME / `mediaKeys`) → rien. YouTube et les plateformes à
 *   DRM ([FluxRules.DRM_HOSTS]) : jamais. Glisser vers la droite : rangée
 *   pour ce site (mémorisé, liste bornée [SitesMasques]).
 * · Échec de lecture : le lecteur se ferme, bulle « Cette vidéo se lit
 *   seulement sur le site » ([NyxMessage]), détails techniques repliés.
 *
 * Jamais de cookies, rien d'enregistré sur le disque (cf. [LecteurActivity]).
 */
object LecteurNyx {
    /** Lecteur → navigateur : lecture refusée (extras ci-dessous, entiers et nom de format). */
    const val ACTION_FAILED = "io.nyx.browser.action.LECTEUR_ECHEC"
    /** Lecteur → navigateur : retour à la page (depuis la petite fenêtre). */
    const val ACTION_RETURN = "io.nyx.browser.action.LECTEUR_RETOUR"
    const val EXTRA_HTTP = "io.nyx.browser.extra.LECTEUR_HTTP"
    const val EXTRA_FORMAT = "io.nyx.browser.extra.LECTEUR_FORMAT"
    const val EXTRA_ERROR = "io.nyx.browser.extra.LECTEUR_ERREUR"
    const val EXTRA_KEY = "io.nyx.browser.extra.LECTEUR_CLE"

    private const val PREFS = "nyx_lecteur"
    private const val KEY_ON = "on"
    private const val KEY_HIDDEN = "hidden"

    /** Réglage relu une fois puis gardé (lu aussi par les fils réseau). */
    @Volatile private var on: Boolean? = null
    @Volatile private var hidden: List<String>? = null

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** « Lecteur Nyx » (Paramètres › Navigation) : actif par défaut. */
    fun enabled(context: Context): Boolean =
        on ?: prefs(context).getBoolean(KEY_ON, true).also { on = it }

    fun setEnabled(context: Context, value: Boolean) {
        on = value
        prefs(context).edit().putBoolean(KEY_ON, value).apply()
    }

    private fun hiddenSites(context: Context): List<String> =
        hidden ?: SitesMasques.decode(prefs(context).getString(KEY_HIDDEN, null)).also { hidden = it }

    private fun saveHidden(context: Context, hosts: List<String>) {
        hidden = hosts
        prefs(context).edit().putString(KEY_HIDDEN, SitesMasques.encode(hosts)).apply()
    }

    fun isHidden(context: Context, host: String): Boolean = SitesMasques.contains(hiddenSites(context), host)

    fun hide(context: Context, host: String) = saveHidden(context, SitesMasques.add(hiddenSites(context), host))

    fun unhide(context: Context, host: String) = saveHidden(context, SitesMasques.remove(hiddenSites(context), host))

    fun hiddenCount(context: Context): Int = hiddenSites(context).size

    fun clearHidden(context: Context) = saveHidden(context, emptyList())

    /**
     * Fil réseau (`shouldInterceptRequest`), requête de sous-ressource déjà
     * autorisée par NyxGuard. `true` : la liste de l'onglet a changé.
     */
    fun observe(tab: BrowserTab, request: WebResourceRequest): Boolean {
        if (tab.isPrivate || on == false) return false
        val uri = request.url
        val scheme = uri.scheme
        if (scheme != "https" && scheme != "http") return false
        val host = uri.host?.lowercase() ?: return false
        val path = uri.path ?: return false
        if (FluxRules.isDrmRequest(host, path, request.method)) return tab.flux.markDrm()
        val type = FluxType.fromPath(path) ?: return false
        if (FluxRules.isDrmHost(host)) return false
        val page = tab.pageUrl
        if (!page.startsWith("https://") && !page.startsWith("http://")) return false
        val url = uri.toString()
        val flux = tab.flux
        if (!type.manifest) {
            // Un <video> relit le même .mp4 par plages : une vérification par fichier.
            val key = host + path
            if (flux.isRejected(key)) return false
            // .mp4 / .webm d'une régie connue de NyxGuard (site autorisé, où
            // rien n'est bloqué) : une pub, pas la vidéo de la page.
            if (!flux.known(key) && NyxCore.loaded && NyxCore.shouldBlock(url, page, "media")) {
                flux.reject(key)
                return false
            }
        }
        return flux.add(Flux(url, type, host, path, page))
    }

    /** Vidéos du document principal (sonde au toucher de la pastille). */
    class Sonde(val eme: Boolean, val videos: List<SondeVideo>, val title: String)

    /**
     * Lue au toucher seulement : présence de DRM (`mediaKeys`) et, pour
     * chaque `<video>` (8 au plus), source http(s), durée, taille, titre.
     */
    const val PROBE = """(function(){try{var v=[].slice.call(document.querySelectorAll('video'));
var eme=v.some(function(x){return !!x.mediaKeys});
var out=v.slice(0,8).map(function(x){var s=x.currentSrc||x.src||'';
return {src:/^https?:/i.test(s)?s:'',dur:isFinite(x.duration)?x.duration:-1,w:x.videoWidth||0,h:x.videoHeight||0,
t:String(x.getAttribute('title')||x.getAttribute('aria-label')||'').slice(0,120)}});
return JSON.stringify({eme:eme,videos:out,title:String(document.title||'').slice(0,200)})}catch(e){return JSON.stringify({eme:true})}})()"""

    /** Avant d'ouvrir le lecteur : toutes les vidéos et sons du document en pause. */
    const val PAUSE_JS = """(function(){try{[].forEach.call(document.querySelectorAll('video,audio'),function(m){try{m.pause()}catch(e){}})}catch(e){}})()"""

    /** Résultat de `evaluateJavascript` ; `null` (illisible) = traité comme protégé. */
    fun parseProbe(raw: String?): Sonde? {
        if (raw.isNullOrEmpty() || raw == "null") return null
        return try {
            // evaluateJavascript rend une chaîne JSON encodée.
            val o = JSONObject(JSONObject("{\"v\":$raw}").getString("v"))
            val list = o.optJSONArray("videos") ?: JSONArray()
            val videos = ArrayList<SondeVideo>(list.length())
            for (i in 0 until minOf(list.length(), FluxList.MAX)) {
                val v = list.optJSONObject(i) ?: continue
                videos.add(
                    SondeVideo(
                        src = v.optString("src").take(4096),
                        duration = v.optDouble("dur", -1.0),
                        width = v.optInt("w", 0).coerceIn(0, 16384),
                        height = v.optInt("h", 0).coerceIn(0, 16384),
                        title = v.optString("t").take(120),
                    ),
                )
            }
            Sonde(o.optBoolean("eme", true), videos, o.optString("title").take(200))
        } catch (e: JSONException) {
            null
        }
    }

    /**
     * Pastille et feuille de choix d'un écran de navigation. Fil
     * d'interface ; [release] en `onDestroy` (minuteries, vues, feuille).
     */
    class Ui(
        private val activity: AppCompatActivity,
        private val container: FrameLayout,
        private val host: Host,
    ) {
        interface Host {
            /** Onglet affiché. */
            fun current(): BrowserTab?

            /** Plein écran vidéo, miniature… : pas de pastille. */
            fun busy(): Boolean

            /** Vidéos de la page en pause (le lecteur s'ouvre). */
            fun pauseSite(tab: BrowserTab)
        }

        private val handler = Handler(Looper.getMainLooper())
        private val appear = Runnable { appearNow() }
        private var pill: Pill? = null
        private var sheet: BottomSheetDialog? = null
        /** Sonde en cours depuis (`uptimeMillis`, 0 : aucune) : pas de double toucher. */
        private var probingSince = 0L
        private var released = false

        /** Dernière vidéo envoyée au lecteur (onglet, clé du flux). */
        private var launchedTab: WeakReference<BrowserTab>? = null
        private var launchedKey: String = ""
        private var launchedUrl: String = ""

        /**
         * Relit l'onglet courant : pastille montrée (après [APPEAR_MS]),
         * mise à jour ou retirée. Peu coûteux, appelé à chaque changement.
         */
        fun refresh() {
            if (released) return
            val count = eligibleCount()
            val shown = pill
            if (count <= 0) {
                handler.removeCallbacks(appear)
                shown?.leave()
                return
            }
            if (shown != null && shown.isShown()) {
                shown.setCount(count)
                if (container.getChildAt(container.childCount - 1) !== shown.view) shown.bringToFront()
                return
            }
            handler.removeCallbacks(appear)
            handler.postDelayed(appear, APPEAR_MS)
        }

        private fun appearNow() {
            if (released) return
            val count = eligibleCount()
            if (count <= 0) return
            val p = pill ?: Pill().also { pill = it }
            p.enter(count)
        }

        /** Nombre de vidéos à proposer pour l'onglet courant (0 : pas de pastille). */
        private fun eligibleCount(): Int {
            val tab = host.current() ?: return 0
            if (tab.isPrivate || host.busy() || !enabled(activity)) return 0
            val page = tab.pageUrl
            if (!page.startsWith("https://") && !page.startsWith("http://")) return 0
            val pageHost = Uri.parse(page).host ?: return 0
            if (FluxRules.isDrmHost(pageHost) || isHidden(activity, pageHost)) return 0
            val flux = tab.flux
            if (flux.drm) return 0
            val items = flux.snapshot()
            if (items.isEmpty()) return 0
            val choices = FluxRules.select(items, emptyList(), flux.failedKeys(), nowS())
            return if (choices.any { it.playable }) choices.size else 0
        }

        /** Toucher : sonde des `<video>`, puis lecteur direct ou feuille de choix. */
        private fun onTap() {
            val tab = host.current() ?: return
            val webView = tab.webViewOrNull ?: return
            // Réponse jamais venue (WebView détruite) : un nouveau toucher repasse.
            val now = SystemClock.uptimeMillis()
            if (probingSince != 0L && now - probingSince < PROBE_GUARD_MS) return
            probingSince = now
            val pageAtTap = tab.pageUrl
            webView.evaluateJavascript(PROBE) { raw ->
                probingSince = 0L
                if (released || host.current() !== tab || tab.pageUrl != pageAtTap) return@evaluateJavascript
                val sonde = parseProbe(raw)
                if (sonde == null || sonde.eme) {
                    // Vidéo protégée : ni pastille ni lecture pour cette page.
                    tab.flux.markDrm()
                    refresh()
                    NyxToast.show(activity, R.string.lecteur_protected)
                    return@evaluateJavascript
                }
                val choices = FluxRules.select(tab.flux.snapshot(), sonde.videos, tab.flux.failedKeys(), nowS())
                when {
                    choices.isEmpty() -> {
                        refresh()
                        NyxToast.show(activity, R.string.lecteur_none)
                    }
                    choices.size == 1 -> choose(tab, choices[0], 0, sonde.title)
                    else -> showSheet(tab, choices, sonde.title)
                }
            }
        }

        private fun choose(tab: BrowserTab, choice: FluxChoix, index: Int, pageTitle: String) {
            if (!choice.playable) {
                val expired = FluxRules.isExpired(choice.flux.url, nowS())
                showFailure(0, choice.flux.type, 0, expired = expired, refused = !expired)
                return
            }
            launch(tab, choice, titleOf(tab, choice, index, pageTitle))
        }

        private fun titleOf(tab: BrowserTab, choice: FluxChoix, index: Int, pageTitle: String): String =
            choice.title ?: if (index == 0) {
                tab.title.ifBlank { pageTitle }.ifBlank { Uri.parse(tab.pageUrl).host.orEmpty() }
            } else {
                activity.getString(R.string.lecteur_video_n, index + 1)
            }

        private fun launch(tab: BrowserTab, choice: FluxChoix, title: String) {
            val webView = tab.webViewOrNull ?: return
            host.pauseSite(tab)
            launchedTab = WeakReference(tab)
            launchedKey = choice.flux.key
            launchedUrl = choice.flux.url
            val ua = webView.settings.userAgentString.orEmpty()
            try {
                activity.startActivity(LecteurActivity.intent(activity, choice.flux, title, ua))
            } catch (e: ActivityNotFoundException) {
                NyxToast.show(activity, R.string.lecteur_unavailable)
            }
        }

        // ── Feuille de choix ────────────────────────────────────────────

        private fun showSheet(tab: BrowserTab, choices: List<FluxChoix>, pageTitle: String) {
            sheet?.dismiss()
            val p = NyxTheme.of(activity)
            val column = LinearLayout(activity).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(16), dp(6), dp(16), dp(18))
            }
            column.addView(
                TextView(activity).apply {
                    text = activity.resources.getQuantityString(R.plurals.lecteur_sheet_title, choices.size, choices.size)
                    textSize = 17f
                    setTextColor(p.text)
                    NyxTheme.font(this, p, bold = true)
                },
                wrap(),
            )
            column.addView(
                TextView(activity).apply {
                    setText(R.string.lecteur_sheet_text)
                    textSize = 13f
                    setTextColor(p.text2)
                    NyxTheme.font(this, p)
                },
                wrap().apply { topMargin = dp(2); bottomMargin = dp(8) },
            )
            var chosen: (() -> Unit)? = null
            for ((i, choice) in choices.withIndex()) {
                column.addView(
                    row(choice, titleOf(tab, choice, i, pageTitle), i, p) {
                        chosen = { choose(tab, choice, i, pageTitle) }
                        sheet?.dismiss()
                    },
                    wrap().apply { topMargin = dp(8) },
                )
            }
            sheet = NyxSheet.show(activity, column) {
                sheet = null
                // Action lancée une fois la feuille fermée (rien de retenu).
                val action = chosen
                chosen = null
                if (!released && host.current() === tab) action?.invoke()
            }
        }

        private fun row(choice: FluxChoix, title: String, index: Int, p: NyxPalette, onClick: () -> Unit): View {
            val row = LinearLayout(activity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(8), dp(8), dp(10), dp(8))
                background = NyxTheme.rounded(activity, p.raised, p.line, 14f)
                isClickable = true
                isFocusable = true
                minimumHeight = dp(56)
                setOnClickListener { onClick() }
            }
            row.addView(
                View(activity).apply {
                    val colors = if (index % 2 == 0) {
                        intArrayOf(ColorUtils.blendARGB(p.accent2, Color.BLACK, 0.55f), ColorUtils.blendARGB(p.accent, Color.BLACK, 0.7f))
                    } else {
                        intArrayOf(ColorUtils.blendARGB(p.danger, Color.BLACK, 0.7f), ColorUtils.blendARGB(p.accent2, Color.BLACK, 0.7f))
                    }
                    background = GradientDrawable(GradientDrawable.Orientation.TL_BR, colors).apply { cornerRadius = dp(8).toFloat() }
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                },
                LinearLayout.LayoutParams(dp(72), dp(45)).apply { marginEnd = dp(10) },
            )
            val text = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
            text.addView(
                TextView(activity).apply {
                    this.text = title
                    textSize = 14f
                    maxLines = 2
                    ellipsize = android.text.TextUtils.TruncateAt.END
                    setTextColor(p.text)
                    NyxTheme.font(this, p)
                },
            )
            text.addView(
                TextView(activity).apply {
                    this.text = details(choice)
                    textSize = 12f
                    maxLines = 1
                    ellipsize = android.text.TextUtils.TruncateAt.END
                    setTextColor(p.text2)
                    NyxTheme.digits(this, p)
                },
            )
            row.addView(text, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            val warn = ContextCompat.getColor(activity, R.color.nyx_lecteur_warn)
            val tagColor = if (choice.playable) p.accent else warn
            row.addView(
                TextView(activity).apply {
                    setText(if (choice.playable) R.string.lecteur_tag_ok else R.string.lecteur_tag_site)
                    textSize = 12f
                    maxLines = 1
                    setTextColor(tagColor)
                    setPadding(dp(8), dp(2), dp(8), dp(2))
                    background = NyxTheme.rounded(activity, Color.TRANSPARENT, ColorUtils.setAlphaComponent(tagColor, 0x55), 10f)
                    NyxTheme.font(this, p)
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = dp(8) },
            )
            return row
        }

        /** « 1 h 52 · jusqu'à 1080p », sinon le type (« HLS · qualité adaptative »). */
        private fun details(choice: FluxChoix): String {
            val parts = ArrayList<String>(2)
            choice.duration?.let { parts.add(FluxRules.formatDuration(it)) }
            choice.height?.let {
                val q = FluxRules.formatQuality(it)
                parts.add(if (choice.flux.type.manifest) activity.getString(R.string.lecteur_upto, q) else q)
            }
            if (parts.isEmpty()) {
                parts.add(choice.flux.type.label)
                if (choice.flux.type.manifest) parts.add(activity.getString(R.string.lecteur_adaptive))
            }
            return parts.joinToString(" · ")
        }

        // ── Retour du lecteur ───────────────────────────────────────────

        /**
         * `onNewIntent` / `onCreate` du navigateur : retour du lecteur. `true`
         * si l'intent le concernait. Extras entiers seulement (nom de format
         * vérifié) : un autre programme ne peut rien afficher d'arbitraire.
         */
        fun handleIntent(intent: Intent?): Boolean {
            when (intent?.action) {
                ACTION_RETURN -> return true
                ACTION_FAILED -> Unit
                else -> return false
            }
            val http = intent.getIntExtra(EXTRA_HTTP, 0).coerceIn(0, 999)
            val format = FluxType.byName(intent.getStringExtra(EXTRA_FORMAT))
            val error = intent.getIntExtra(EXTRA_ERROR, 0)
            val key = intent.getStringExtra(EXTRA_KEY).orEmpty()
            val tab = launchedTab?.get()
            val ours = key.isNotEmpty() && key == launchedKey
            if (tab != null && ours) tab.flux.markFailed(key)
            // Jeton expiré pendant la lecture ou avant : dit dans les détails.
            val expired = ours && FluxRules.isExpired(launchedUrl, nowS())
            // Après la reprise de l'écran (bulle posée sur une fenêtre active).
            handler.post {
                if (released) return@post
                refresh()
                showFailure(http, format, error, expired = expired, refused = false)
            }
            return true
        }

        /** Bulle « Cette vidéo se lit seulement sur le site », détails repliés. */
        @androidx.annotation.OptIn(markerClass = [androidx.media3.common.util.UnstableApi::class])
        private fun showFailure(http: Int, format: FluxType?, error: Int, expired: Boolean, refused: Boolean) {
            val lines = ArrayList<String>(5)
            if (http > 0) lines.add(activity.getString(R.string.lecteur_fail_http, http))
            when (http) {
                401, 403 -> lines.add(activity.getString(R.string.lecteur_fail_session))
                404, 410 -> lines.add(activity.getString(R.string.lecteur_fail_gone))
            }
            if (expired) lines.add(activity.getString(R.string.lecteur_fail_expired))
            if (refused) lines.add(activity.getString(R.string.lecteur_fail_refused))
            if (format != null) lines.add(activity.getString(R.string.lecteur_fail_format, format.label))
            if (error != 0) lines.add(activity.getString(R.string.lecteur_fail_error, PlaybackException.getErrorCodeName(error), error))
            NyxMessage.show(
                activity,
                title = activity.getString(R.string.lecteur_fail_title),
                text = activity.getString(R.string.lecteur_fail_text),
                primary = activity.getString(R.string.lecteur_fail_ok),
                details = lines.joinToString("\n").ifEmpty { null },
            )
        }

        /** Écran détruit : minuteries, feuille et pastille retirées, rien de retenu. */
        fun release() {
            released = true
            handler.removeCallbacksAndMessages(null)
            sheet?.dismiss()
            sheet = null
            pill?.destroy()
            pill = null
            launchedTab = null
        }

        /** Glissé vers la droite : rangée pour ce site, « Annuler » proposé. */
        private fun hideForSite() {
            val tab = host.current() ?: return
            val siteHost = Uri.parse(tab.pageUrl).host ?: return
            hide(activity, siteHost)
            pill?.leave()
            NyxSnackbar.show(activity, activity.getString(R.string.lecteur_hidden), activity.getString(R.string.lecteur_hidden_undo)) {
                unhide(activity, siteHost)
                refresh()
            }
        }

        private fun dp(v: Int): Int = (v * activity.resources.displayMetrics.density + 0.5f).toInt()

        private fun wrap() = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)

        private fun nowS(): Long = System.currentTimeMillis() / 1000

        // ── Pastille ────────────────────────────────────────────────────

        /** « ▶ Lecteur Nyx N », posée sur la page, en bas à droite. */
        private inner class Pill {
            val view = LinearLayout(activity)
            private val count = TextView(activity)
            private var downX = 0f
            private var dragging = false
            /** Fondu de sortie en cours (la vue est encore VISIBLE). */
            private var leaving = false
            private val slop = ViewConfiguration.get(activity).scaledTouchSlop

            init {
                val p = NyxTheme.of(activity)
                view.orientation = LinearLayout.HORIZONTAL
                view.gravity = Gravity.CENTER_VERTICAL
                view.setPadding(dp(10), 0, dp(16), 0)
                view.background = NyxTheme.rounded(
                    activity,
                    ColorUtils.setAlphaComponent(p.surface, 0xF0),
                    ColorUtils.setAlphaComponent(p.accent, 0x59),
                    22f,
                )
                view.elevation = dp(6).toFloat()
                view.isClickable = true
                view.isFocusable = true
                view.visibility = View.GONE
                val icon = ImageView(activity).apply {
                    setImageResource(R.drawable.ic_lecteur_play)
                    imageTintList = ColorStateList.valueOf(ContextCompat.getColor(activity, R.color.nyx_void))
                    setPadding(dp(5), dp(5), dp(4), dp(5))
                    background = GradientDrawable(GradientDrawable.Orientation.TL_BR, intArrayOf(p.accent2, p.accent)).apply {
                        shape = GradientDrawable.OVAL
                    }
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                }
                view.addView(icon, LinearLayout.LayoutParams(dp(22), dp(22)).apply { marginEnd = dp(8) })
                view.addView(
                    TextView(activity).apply {
                        setText(R.string.lecteur_pill)
                        textSize = 14f
                        setTextColor(p.text)
                        NyxTheme.font(this, p)
                        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                    },
                )
                count.apply {
                    textSize = 14f
                    setTextColor(p.accent)
                    typeface = Typeface.DEFAULT_BOLD
                    NyxTheme.digits(this, p, bold = true)
                    setPadding(dp(6), 0, 0, 0)
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                }
                view.addView(count)
                view.setOnClickListener { onTap() }
                bindSwipe()
                // Le glissé n'est pas accessible : action « Masquer sur ce site ».
                ViewCompat.addAccessibilityAction(view, activity.getString(R.string.lecteur_pill_hide_action)) { _, _ ->
                    hideForSite()
                    true
                }
                container.addView(
                    view,
                    FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                        dp(44),
                        Gravity.BOTTOM or Gravity.END,
                    ).apply {
                        marginEnd = dp(12)
                        bottomMargin = dp(18)
                    },
                )
            }

            fun isShown(): Boolean = view.visibility == View.VISIBLE && !leaving

            fun setCount(n: Int) {
                count.text = n.toString()
                view.contentDescription = activity.resources.getQuantityString(R.plurals.lecteur_pill_cd, n, n)
            }

            fun enter(n: Int) {
                setCount(n)
                view.bringToFront()
                if (isShown()) return
                // Un fondu de sortie annulé ne lance pas sa fin (withEndAction).
                view.animate().cancel()
                leaving = false
                view.translationX = 0f
                view.translationY = dp(10).toFloat()
                view.alpha = 0f
                view.visibility = View.VISIBLE
                view.animate().alpha(1f).translationY(0f).setDuration(ANIM_MS).setInterpolator(DecelerateInterpolator()).start()
            }

            fun leave() {
                if (!isShown()) return
                leaving = true
                view.animate().cancel()
                view.animate().alpha(0f).setDuration(ANIM_MS).withEndAction {
                    leaving = false
                    view.visibility = View.GONE
                    view.translationX = 0f
                }.start()
            }

            fun bringToFront() = view.bringToFront()

            fun destroy() {
                view.animate().cancel()
                view.setOnTouchListener(null)
                view.setOnClickListener(null)
                container.removeView(view)
            }

            @SuppressLint("ClickableViewAccessibility")
            private fun bindSwipe() {
                view.setOnTouchListener { v, e ->
                    when (e.actionMasked) {
                        MotionEvent.ACTION_DOWN -> {
                            downX = e.rawX
                            dragging = false
                            false
                        }
                        MotionEvent.ACTION_MOVE -> {
                            val dx = e.rawX - downX
                            if (!dragging && dx > slop) {
                                dragging = true
                                v.isPressed = false
                                v.parent?.requestDisallowInterceptTouchEvent(true)
                            }
                            if (dragging) {
                                v.translationX = dx.coerceAtLeast(0f)
                                v.alpha = (1f - v.translationX / (v.width * 1.4f).coerceAtLeast(1f)).coerceIn(0.2f, 1f)
                            }
                            dragging
                        }
                        MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                            if (!dragging) return@setOnTouchListener false
                            dragging = false
                            v.isPressed = false
                            if (e.actionMasked == MotionEvent.ACTION_UP && v.translationX > v.width * 0.35f) {
                                hideForSite()
                            } else {
                                v.animate().translationX(0f).alpha(1f).setDuration(ANIM_MS).start()
                            }
                            true
                        }
                        else -> dragging
                    }
                }
            }
        }

        private companion object {
            /** La pastille attend un peu : pas de clignotement pendant le chargement. */
            const val APPEAR_MS = 1200L
            const val PROBE_GUARD_MS = 2000L
            const val ANIM_MS = 220L
        }
    }
}
