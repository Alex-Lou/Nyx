package io.nyx.browser

import android.app.Activity
import android.content.Context
import android.content.SharedPreferences
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.widget.SwitchCompat
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewFeature
import java.util.WeakHashMap

/**
 * « Sites en sombre » : assombrissement algorithmique des pages qui n'ont
 * pas de thème sombre (`WebSettingsCompat.setAlgorithmicDarkeningAllowed`,
 * fonction `ALGORITHMIC_DARKENING` d'androidx.webkit ; effectif avec
 * targetSdk ≥ 33 quand le thème de l'appli est sombre — les pages qui
 * déclarent leur propre thème sombre ne sont jamais retouchées).
 *
 * Coupé par défaut (réglage « Assombrir les sites sans thème sombre ») ;
 * actif seulement quand la palette Nyx est sombre ; jamais sur un site
 * exclu (menu ⋮ « Ne pas assombrir ce site » : hôte sans `www.`,
 * [MAX_SITES] au plus, préférences locales jamais synchronisées). Onglet
 * privé : l'exception vaut pour cet onglet seulement, en mémoire.
 *
 * Les WebView configurées sont suivies par référence faible : réglage,
 * exception ou palette changés → appliqué aux onglets ouverts, sans
 * rechargement ; puis à chaque navigation ([follow]). Thread UI.
 */
object SiteDarkening {
    private const val PREFS = "nyx_darkening"
    private const val KEY_ON = "enabled"
    private const val KEY_SITES = "skipped_sites"
    const val MAX_SITES = 500

    /** État d'une WebView suivie. */
    private class Entry(val isPrivate: Boolean) {
        /** Dernière valeur appliquée (`null` : jamais). */
        var applied: Boolean? = null
        /** Exceptions de cet onglet privé (jamais écrites). */
        val privateSkipped = HashSet<String>()
    }

    private val views = WeakHashMap<WebView, Entry>()
    private val main = Handler(Looper.getMainLooper())
    private var appContext: Context? = null
    private var listening = false

    /** Palette changée (WuOS, réglage) : claire → jamais d'assombrissement. */
    private val paletteListener: () -> Unit = { main.post { refreshAll() } }

    /** La WebView du téléphone sait-elle assombrir les pages ? */
    fun isSupported(): Boolean = WebViewFeature.isFeatureSupported(WebViewFeature.ALGORITHMIC_DARKENING)

    private fun prefs(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun isEnabled(context: Context): Boolean = prefs(context).getBoolean(KEY_ON, false)

    fun setEnabled(context: Context, on: Boolean) {
        prefs(context).edit().putBoolean(KEY_ON, on).apply()
        refreshAll()
    }

    /** Hôte retenu (sans `www.`) ; `null` hors http(s). */
    private fun hostOf(url: String?): String? {
        if (url.isNullOrEmpty()) return null
        val uri = Uri.parse(url)
        val scheme = uri.scheme?.lowercase()
        if (scheme != "http" && scheme != "https") return null
        return uri.host?.lowercase()?.removePrefix("www.")?.takeIf { it.isNotEmpty() }
    }

    private fun skippedSites(context: Context): Set<String> =
        prefs(context).getStringSet(KEY_SITES, null).orEmpty()

    fun skippedCount(context: Context): Int = skippedSites(context).size

    fun forgetAll(context: Context) {
        prefs(context).edit().remove(KEY_SITES).apply()
        refreshAll()
    }

    // ── WebView ──────────────────────────────────────────────────────────

    /**
     * À appeler à la configuration d'une WebView (onglet, appli web) :
     * suivie, puis réglée pour [url] (page qu'elle va charger).
     */
    fun attach(context: Context, webView: WebView, url: String, isPrivate: Boolean) {
        val app = context.applicationContext
        appContext = app
        if (!listening) {
            listening = true
            NyxTheme.addListener(paletteListener)
        }
        views[webView] = Entry(isPrivate)
        apply(app, webView, url)
    }

    /** Navigation principale vers [url] : réglage du site visé. */
    fun follow(webView: WebView, url: String?) {
        val app = appContext ?: return
        apply(app, webView, url)
    }

    private fun wanted(context: Context, entry: Entry, url: String?): Boolean {
        if (!isEnabled(context) || NyxTheme.of(context).light) return false
        val host = hostOf(url) ?: return true
        return host !in skippedSites(context) && host !in entry.privateSkipped
    }

    private fun apply(context: Context, webView: WebView, url: String?) {
        if (!isSupported()) return
        val entry = views[webView] ?: return
        val want = wanted(context, entry, url)
        if (entry.applied == want) return
        try {
            WebSettingsCompat.setAlgorithmicDarkeningAllowed(webView.settings, want)
            entry.applied = want
        } catch (e: RuntimeException) {
            // WebView détruite : oubliée.
            views.remove(webView)
        }
    }

    private fun refreshAll() {
        val app = appContext ?: return
        for (webView in views.keys.toList()) apply(app, webView, webView.url)
    }

    // ── Menu ⋮ « Ne pas assombrir ce site » ───────────────────────────────

    /** L'entrée du menu a-t-elle un sens (réglage actif, page web, palette sombre) ? */
    fun menuVisible(context: Context, url: String?): Boolean =
        isSupported() && isEnabled(context) && !NyxTheme.of(context).light && hostOf(url) != null

    /** Site de [url] exclu (pour l'onglet de [webView]) ? */
    fun isSkipped(context: Context, webView: WebView?, url: String?): Boolean {
        val host = hostOf(url) ?: return false
        if (host in skippedSites(context)) return true
        return webView != null && views[webView]?.privateSkipped?.contains(host) == true
    }

    /** Bascule l'exception du site affiché, appliquée sur place, sans recharger. */
    fun toggleSite(activity: Activity, webView: WebView, url: String, isPrivate: Boolean) {
        val host = hostOf(url) ?: return
        val skip = !isSkipped(activity, webView, url)
        if (isPrivate) {
            val entry = views[webView] ?: return
            if (skip) entry.privateSkipped.add(host) else entry.privateSkipped.remove(host)
            // Exception déjà enregistrée hors navigation privée : retirée aussi.
            if (!skip) removeStored(activity, host)
        } else if (skip) {
            val sites = LinkedHashSet(skippedSites(activity))
            sites.add(host)
            // Au-delà de la limite : les plus anciens connus d'abord (ordre du Set non garanti).
            while (sites.size > MAX_SITES) sites.remove(sites.first())
            prefs(activity).edit().putStringSet(KEY_SITES, sites).apply()
        } else {
            removeStored(activity, host)
        }
        refreshAll()
        NyxToast.show(
            activity,
            activity.getString(if (skip) R.string.darken_site_skipped else R.string.darken_site_restored, host),
        )
    }

    private fun removeStored(context: Context, host: String) {
        val sites = HashSet(skippedSites(context))
        if (sites.remove(host)) prefs(context).edit().putStringSet(KEY_SITES, sites).apply()
    }

    // ── Réglages ─────────────────────────────────────────────────────────

    /**
     * Bloc des Réglages (section Apparence) : interrupteur, explication,
     * « Oublier les exceptions ». Grisé et expliqué si la WebView ne sait
     * pas assombrir.
     */
    fun settingsView(activity: Activity): View {
        val pad = NyxUi.dp(activity, 16)
        val supported = isSupported()
        val box = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        val details = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }

        fun note(text: String): TextView = TextView(activity).apply {
            this.text = text
            textSize = 13f
            setTextColor(NyxUi.color(activity, R.color.nyx_dim))
            setPadding(pad, 0, pad, pad / 2)
        }

        fun renderDetails() {
            details.removeAllViews()
            if (!supported) {
                details.addView(note(activity.getString(R.string.darken_unsupported)))
                return
            }
            details.addView(note(activity.getString(R.string.darken_setting_desc)))
            if (SiteDarkening.isEnabled(activity) && NyxTheme.of(activity).light) {
                details.addView(note(activity.getString(R.string.darken_setting_light)))
            }
            val count = skippedCount(activity)
            if (count > 0) {
                details.addView(
                    NyxUi.textButton(
                        activity,
                        activity.resources.getQuantityString(R.plurals.darken_forget, count, count),
                    ) {
                        forgetAll(activity)
                        renderDetails()
                    }.apply { gravity = Gravity.START },
                )
            }
        }

        box.addView(
            SwitchCompat(activity).apply {
                text = activity.getString(R.string.darken_setting)
                textSize = 15f
                setTextColor(NyxUi.color(activity, R.color.nyx_text))
                setPadding(pad, pad / 2, pad, 0)
                isEnabled = supported
                isChecked = supported && SiteDarkening.isEnabled(activity)
                NyxTheme.tint(this, NyxTheme.of(activity))
                setOnCheckedChangeListener { _, checked ->
                    if (supported) {
                        SiteDarkening.setEnabled(activity, checked)
                        renderDetails()
                    }
                }
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        box.addView(details)
        renderDetails()
        return box
    }
}
