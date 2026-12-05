package io.nyx.browser

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Base64
import android.util.Log
import android.webkit.ServiceWorkerClient
import android.webkit.ServiceWorkerController
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONException
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.net.URL
import java.util.Collections
import java.util.WeakHashMap
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicLong
import javax.net.ssl.HttpsURLConnection

/**
 * NyxGuard côté Android : listes de filtrage, cosmétique/scriptlets dans les
 * pages, popups, redirections, « Autoriser ce site », compteurs. Toutes les
 * décisions sont prises en Rust (`nyx_ffi::guard_api`) ; ici, seulement la
 * plomberie WebView, le réseau et les préférences locales (jamais
 * synchronisées).
 *
 * Moteur : au démarrage, cache sérialisé (`cacheDir`) s'il correspond aux
 * listes présentes, sinon reconstruction (EasyList + EasyPrivacy intégrées +
 * listes téléchargées) sur un fil d'arrière-plan. Un échec garde toujours le
 * moteur précédent.
 *
 * Listes téléchargées : HTTPS uniquement, taille bornée, `!#include` résolus
 * (même dossier, nombre borné), une fois par semaine (réseau non facturé à
 * l'usage, ou n'importe quel réseau si aucune liste n'a encore été
 * téléchargée) et à la demande. Licences : `docs/adblock.md`.
 */
object NyxGuardAndroid {
    private const val TAG = "NyxGuard"
    private const val PREFS = "nyxguard"
    private const val KEY_LEVEL = "level"
    private const val KEY_ALLOW = "allow"
    private const val KEY_TOTAL = "total"
    private const val KEY_UPDATED = "updated_at"
    private const val KEY_ERROR = "update_error"
    private const val KEY_CACHE = "cache_key"
    private const val KEY_SECURITY_UPDATED = "security_updated_at"
    private const val KEY_TLDS = "blocked_tlds"

    const val CHANNEL = "nyxguard"
    const val LEVEL_STANDARD = "standard"
    const val LEVEL_STRICT = "strict"
    const val INTERSTITIAL_PATH = "/nyxguard/blocked.html"
    const val PROCEED_PATH = "/nyxguard/proceed"
    /** Lien « Modifier les pays bloqués » de la page d'alerte. */
    const val COUNTRIES_PATH = "/nyxguard/countries"

    private const val KEY_MISSING_TRY = "missing_try_at"
    private const val DAY_MS = 24L * 3600 * 1000
    private const val WEEK_MS = 7 * DAY_MS
    private const val MAX_LIST_BYTES = 6 * 1024 * 1024
    private const val MAX_TOTAL_BYTES = 12 * 1024 * 1024
    private const val MAX_INCLUDES = 24
    private const val MAX_MESSAGE = 64 * 1024

    private val BUNDLED = listOf("filterlists/easylist.txt.gz", "filterlists/easyprivacy.txt.gz")

    /** Nature d'une liste (cf. `guard_api::list_kind`). */
    private const val KIND_ADS = 0
    private const val KIND_MALWARE = 1
    private const val KIND_PHISHING = 2

    /**
     * Une liste téléchargée : miroirs essayés dans l'ordre. Listes de
     * sécurité (malveillance, hameçonnage) : rafraîchies chaque jour.
     */
    private class ListDef(val id: String, val urls: List<String>, val kind: Int = KIND_ADS, val strict: Boolean = false) {
        val security: Boolean get() = kind != KIND_ADS
    }

    private const val UBO = "https://ublockorigin.github.io/uAssets/filters/"
    private const val UBO_RAW = "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/"
    private fun ubo(file: String) = listOf(UBO + file, UBO_RAW + file)

    private val LISTS = listOf(
        ListDef("ubo-filters", ubo("filters.txt")),
        ListDef("ubo-badware", ubo("badware.txt"), kind = KIND_MALWARE),
        ListDef("ubo-privacy", ubo("privacy.txt")),
        ListDef("ubo-quick-fixes", ubo("quick-fixes.txt")),
        ListDef("ubo-unbreak", ubo("unbreak.txt")),
        ListDef(
            "peter-lowe",
            listOf("https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext"),
        ),
        ListDef(
            "urlhaus",
            listOf(
                "https://malware-filter.gitlab.io/urlhaus-filter/urlhaus-filter-online.txt",
                "https://malware-filter.gitlab.io/malware-filter/urlhaus-filter-online.txt",
                "https://urlhaus-filter.pages.dev/urlhaus-filter-online.txt",
            ),
            kind = KIND_MALWARE,
        ),
        // Hameçonnage : malware-filter « phishing-filter » (OpenPhish +
        // IPThreat, deux mises à jour par jour), variante uBlock Origin.
        ListDef(
            "phishing-filter",
            listOf(
                "https://malware-filter.gitlab.io/malware-filter/phishing-filter.txt",
                "https://malware-filter.gitlab.io/phishing-filter/phishing-filter.txt",
                "https://curbengh.github.io/phishing-filter/phishing-filter.txt",
                "https://malware-filter.pages.dev/phishing-filter.txt",
                "https://phishing-filter.pages.dev/phishing-filter.txt",
            ),
            kind = KIND_PHISHING,
        ),
        // AdGuard, variante « syntaxe uBlock Origin » (moteur compatible) :
        // régies mobiles, et popups / popunders / pages de redirection.
        ListDef("adguard-mobile", listOf("https://filters.adtidy.org/extension/ublock/filters/11.txt")),
        ListDef("adguard-popups", listOf("https://filters.adtidy.org/extension/ublock/filters/19.txt")),
        ListDef(
            "fanboy-annoyance",
            listOf("https://secure.fanboy.co.nz/fanboy-annoyance.txt", "https://easylist.to/easylist/fanboy-annoyance.txt"),
            strict = true,
        ),
        ListDef("ubo-annoyances-cookies", ubo("annoyances-cookies.txt"), strict = true),
        ListDef("ubo-annoyances-others", ubo("annoyances-others.txt"), strict = true),
    )

    private lateinit var app: Context
    private val main = Handler(Looper.getMainLooper())

    /** Construction / téléchargement : un seul à la fois. */
    private val worker: ExecutorService = Executors.newSingleThreadExecutor { r ->
        Thread(r, "nyxguard-lists").apply { priority = Thread.NORM_PRIORITY - 1; isDaemon = true }
    }

    /** Réponses aux pages (cosmétique) : indépendantes des mises à jour. */
    private val pages: ExecutorService = Executors.newFixedThreadPool(2) { r ->
        Thread(r, "nyxguard-pages").apply { isDaemon = true }
    }

    private val total = AtomicLong()
    @Volatile var updating = false
        private set
    private val listeners = mutableSetOf<() -> Unit>()

    private val contentJs: String? by lazy {
        try {
            app.assets.open("nyxguard/content.js").bufferedReader(Charsets.UTF_8).use { it.readText() }
        } catch (e: IOException) {
            Log.e(TAG, "content.js introuvable", e)
            null
        }
    }

    private val docStart: Boolean by lazy { WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT) }
    private val messages: Boolean by lazy { WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER) }

    private fun prefs() = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    // ── Démarrage, moteur ──────────────────────────────────────────────────

    /** [NyxApp.onCreate] : charge le moteur hors du thread UI. */
    fun init(context: Context) {
        app = context.applicationContext
        total.set(prefs().getLong(KEY_TOTAL, 0))
        if (!NyxCore.loaded) return
        pushAllowlist()
        pushBlockedTlds()
        worker.execute {
            loadEngine()
            when {
                updateDue() -> updateLists(force = false)
                securityDue() -> updateLists(force = false, securityOnly = true)
            }
        }
    }

    private fun listDir() = File(app.filesDir, "nyxguard").apply { mkdirs() }
    private fun cacheFile() = File(app.cacheDir, "nyxguard-engine.dat")

    fun level(): String = prefs().getString(KEY_LEVEL, LEVEL_STANDARD) ?: LEVEL_STANDARD

    private fun activeLists(): List<ListDef> {
        val strict = level() == LEVEL_STRICT
        return LISTS.filter { !it.strict || strict }
    }

    /** Clé du cache : niveau, version de l'app, listes présentes (taille + date). */
    private fun cacheKey(): String {
        val version = try {
            app.packageManager.getPackageInfo(app.packageName, 0).lastUpdateTime
        } catch (e: Exception) {
            0L
        }
        val files = activeLists().joinToString(",") { d ->
            val f = File(listDir(), d.id + ".txt")
            if (f.exists()) "${d.id}:${f.length()}:${f.lastModified()}" else ""
        }
        return "${level()}|$version|$files"
    }

    private fun loadEngine() {
        try {
            val key = cacheKey()
            val cache = cacheFile()
            if (prefs().getString(KEY_CACHE, "") == key && cache.exists() && NyxCore.guardLoadCache(cache.path)) {
                Log.i(TAG, "Moteur relu depuis le cache (${cache.length() / 1024} Kio)")
                NyxLog.i(NyxLog.NYXGUARD, "Moteur relu depuis le cache (${cache.length() / 1024} Kio)")
                notifyListeners()
                return
            }
            rebuild()
        } catch (t: Throwable) {
            Log.e(TAG, "Chargement du moteur impossible", t)
            NyxLog.e(NyxLog.NYXGUARD, "Chargement du moteur impossible : ${t.javaClass.simpleName}")
        }
    }

    /** Reconstruit depuis les listes intégrées + téléchargées (fil worker). */
    private fun rebuild(): Boolean {
        val bytes = mutableListOf<ByteArray>()
        val kinds = mutableListOf<Int>()
        for (path in BUNDLED) {
            try {
                bytes += app.assets.open(path).use { it.readBytes() }
                kinds += KIND_ADS
            } catch (e: IOException) {
                Log.w(TAG, "Liste intégrée illisible : $path", e)
            }
        }
        for (d in activeLists()) {
            val f = File(listDir(), d.id + ".txt")
            if (!f.exists()) continue
            try {
                bytes += f.readBytes()
                kinds += d.kind
            } catch (e: IOException) {
                Log.w(TAG, "Liste illisible : ${d.id}", e)
            }
        }
        val key = cacheKey()
        val started = SystemClock.elapsedRealtime()
        val total = bytes.sumOf { it.size.toLong() }
        val lists = bytes.size
        val stats = NyxCore.guardBuild(bytes.toTypedArray(), kinds.toIntArray(), cacheFile().path).orEmpty()
        bytes.clear()
        val ok = stats.contains("\"ok\":true")
        Log.i(TAG, "Moteur construit : $stats")
        val built = "Moteur reconstruit : $lists listes, $total octets, ${SystemClock.elapsedRealtime() - started} ms"
        if (ok) NyxLog.i(NyxLog.NYXGUARD, built) else NyxLog.e(NyxLog.NYXGUARD, "$built — échec")
        if (ok) prefs().edit().putString(KEY_CACHE, key).apply()
        notifyListeners()
        return ok
    }

    // ── Listes téléchargées ────────────────────────────────────────────────

    fun lastUpdate(): Long = prefs().getLong(KEY_UPDATED, 0)
    fun lastError(): String = prefs().getString(KEY_ERROR, "").orEmpty()

    private fun updateDue(): Boolean {
        val last = lastUpdate()
        val now = System.currentTimeMillis()
        // Liste ajoutée au catalogue (mise à jour de Nyx) : récupérée sans
        // attendre la semaine, au plus un essai par jour.
        val missing = activeLists().any { !File(listDir(), it.id + ".txt").exists() } &&
            now - prefs().getLong(KEY_MISSING_TRY, 0) >= DAY_MS
        if (now - last < WEEK_MS && !missing) return false
        val cm = app.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return false
        val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return false
        if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) return false
        // Jamais téléchargées : tout réseau ; ensuite, réseau non facturé.
        val due = last == 0L || caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
        if (due && missing) prefs().edit().putLong(KEY_MISSING_TRY, now).apply()
        return due
    }

    /**
     * Listes de sécurité (malveillance, hameçonnage) : une fois par jour sur
     * réseau non facturé à l'usage, sur tout réseau après 3 jours.
     */
    private fun securityDue(): Boolean {
        val age = System.currentTimeMillis() - prefs().getLong(KEY_SECURITY_UPDATED, 0)
        if (age in 0 until DAY_MS) return false
        val cm = app.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return false
        val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return false
        if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) return false
        return age >= 3 * DAY_MS || caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
    }

    /** Retour au premier plan : listes de sécurité vérifiées (au plus une fois par jour). */
    fun refreshSecurityLists() {
        if (!NyxCore.loaded || updating || !::app.isInitialized) return
        worker.execute { if (!updating && securityDue()) updateLists(force = false, securityOnly = true) }
    }

    /** « Mettre à jour les listes » (ou changement de niveau). */
    fun updateNow() {
        if (!NyxCore.loaded || updating) return
        updating = true
        notifyListeners()
        worker.execute { updateLists(force = true) }
    }

    /** Niveau Standard / Strict : listes de désagréments ajoutées ou retirées. */
    fun setLevel(level: String) {
        if (level == level()) return
        prefs().edit().putString(KEY_LEVEL, level).apply()
        if (!NyxCore.loaded) return
        updating = true
        notifyListeners()
        worker.execute {
            val missing = activeLists().any { !File(listDir(), it.id + ".txt").exists() }
            if (missing) updateLists(force = true) else {
                rebuild()
                updating = false
                notifyListeners()
            }
        }
    }

    private fun updateLists(force: Boolean, securityOnly: Boolean = false) {
        updating = true
        notifyListeners()
        var changed = false
        val errors = mutableListOf<String>()
        val wanted = activeLists().filter { !securityOnly || it.security }
        for (d in wanted) {
            val started = SystemClock.elapsedRealtime()
            val text = try {
                download(d)
            } catch (e: IOException) {
                errors += d.id
                Log.w(TAG, "Téléchargement impossible : ${d.id}", e)
                NyxLog.w(NyxLog.NYXGUARD, "Liste ${d.id} : téléchargement impossible (${e.javaClass.simpleName})")
                null
            } ?: continue
            val f = File(listDir(), d.id + ".txt")
            val bytes = text.toByteArray(Charsets.UTF_8)
            NyxLog.i(NyxLog.NYXGUARD, "Liste ${d.id} téléchargée : ${bytes.size} octets en ${SystemClock.elapsedRealtime() - started} ms")
            if (f.exists() && f.length() == bytes.size.toLong() && f.readBytes().contentEquals(bytes)) continue
            val tmp = File(listDir(), d.id + ".tmp")
            tmp.writeBytes(bytes)
            if (tmp.renameTo(f)) changed = true
        }
        val allFailed = errors.size == wanted.size
        if (changed || force) {
            if (!rebuild()) errors += "moteur"
        }
        val editor = prefs().edit()
        val now = System.currentTimeMillis()
        if (!allFailed && !securityOnly) editor.putLong(KEY_UPDATED, now)
        if (wanted.any { it.security && it.id !in errors }) editor.putLong(KEY_SECURITY_UPDATED, now)
        editor.putString(KEY_ERROR, if (errors.isEmpty()) "" else errors.joinToString(", "))
        editor.apply()
        updating = false
        notifyListeners()
    }

    /** Une liste + ses `!#include` (un niveau, même dossier), bornée. */
    private fun download(d: ListDef): String {
        var last: IOException? = null
        for (url in d.urls) {
            try {
                val text = fetch(url, MAX_LIST_BYTES)
                if (!looksLikeList(text)) throw IOException("contenu inattendu")
                return resolveIncludes(url, text)
            } catch (e: IOException) {
                last = e
            }
        }
        throw last ?: IOException("aucun miroir")
    }

    /** Une liste de filtres, pas une page d'erreur HTML. */
    private fun looksLikeList(text: String): Boolean {
        val head = text.trimStart().take(512).lowercase()
        return head.isNotEmpty() && !head.startsWith("<!doctype") && !head.startsWith("<html")
    }

    private val INCLUDE = Regex("^!#include ([A-Za-z0-9._-]+)\\s*$")

    private fun resolveIncludes(baseUrl: String, text: String): String {
        if (!text.contains("!#include ")) return text
        val base = baseUrl.substringBeforeLast('/') + "/"
        val out = StringBuilder(text.length * 2)
        var includes = 0
        for (line in text.lineSequence()) {
            val m = INCLUDE.matchEntire(line.trim())
            if (m != null && includes < MAX_INCLUDES && out.length < MAX_TOTAL_BYTES) {
                includes++
                try {
                    val sub = fetch(base + m.groupValues[1], MAX_LIST_BYTES)
                    if (looksLikeList(sub)) out.append(sub).append('\n')
                } catch (e: IOException) {
                    Log.w(TAG, "Inclusion ignorée : ${m.groupValues[1]}", e)
                }
                continue
            }
            out.append(line).append('\n')
        }
        if (out.length > MAX_TOTAL_BYTES) throw IOException("liste trop grande")
        return out.toString()
    }

    private fun fetch(url: String, max: Int): String {
        if (!url.startsWith("https://")) throw IOException("HTTPS exigé")
        val conn = URL(url).openConnection() as HttpsURLConnection
        try {
            conn.connectTimeout = 20_000
            conn.readTimeout = 30_000
            conn.instanceFollowRedirects = true
            conn.setRequestProperty("Accept", "text/plain,*/*;q=0.5")
            if (conn.responseCode != 200) throw IOException("HTTP ${conn.responseCode}")
            // Redirection vers un autre schéma : refusée.
            if (conn.url.protocol != "https") throw IOException("redirection non HTTPS")
            val buf = ByteArrayOutputStream()
            conn.inputStream.use { input ->
                val chunk = ByteArray(16 * 1024)
                while (true) {
                    val n = input.read(chunk)
                    if (n < 0) break
                    buf.write(chunk, 0, n)
                    if (buf.size() > max) throw IOException("liste trop grande")
                }
            }
            return buf.toString("UTF-8")
        } finally {
            conn.disconnect()
        }
    }

    // ── Écouteurs (Réglages) ───────────────────────────────────────────────

    fun addListener(l: () -> Unit) { listeners += l }
    fun removeListener(l: () -> Unit) { listeners -= l }

    private fun notifyListeners() {
        main.post { listeners.toList().forEach { it() } }
    }

    // ── Compteurs ──────────────────────────────────────────────────────────

    fun total(): Long = total.get()

    /** Un élément bloqué pour [tab] (n'importe quel fil). */
    fun count(tab: BrowserTab) {
        tab.blocked.incrementAndGet()
        val n = total.incrementAndGet()
        if (n % 25 == 0L) prefs().edit().putLong(KEY_TOTAL, n).apply()
    }

    /** Nouveau document principal : compteur de page remis à zéro. */
    fun resetPage(tab: BrowserTab) {
        tab.blocked.set(0)
        tab.unloadDialogs.set(0)
    }

    fun flush() {
        if (::app.isInitialized) prefs().edit().putLong(KEY_TOTAL, total.get()).apply()
    }

    // ── « Autoriser ce site » ──────────────────────────────────────────────

    private fun allowed(): Set<String> = prefs().getStringSet(KEY_ALLOW, emptySet()).orEmpty()

    fun allowedCount(): Int = allowed().size

    private fun pushAllowlist() {
        if (NyxCore.loaded) NyxCore.guardSetAllowlist(allowed().joinToString("\n"))
    }

    fun isAllowed(url: String): Boolean = NyxCore.loaded && NyxCore.guardIsAllowlisted(url)

    /** Bascule le site de [url] ; renvoie l'hôte concerné (`""` : impossible). */
    fun toggleAllow(url: String): String {
        if (!NyxCore.loaded) return ""
        val host = NyxCore.guardSiteHost(url).orEmpty()
        if (host.isEmpty()) return ""
        val set = allowed().toMutableSet()
        val wasAllowed = isAllowed(url)
        if (wasAllowed) set.removeAll { h -> host == h || host.endsWith(".$h") || h.endsWith(".$host") } else set += host
        prefs().edit().putStringSet(KEY_ALLOW, set).apply()
        pushAllowlist()
        refreshFp()
        return host
    }

    fun clearAllowlist() {
        prefs().edit().remove(KEY_ALLOW).apply()
        pushAllowlist()
        refreshFp()
    }

    // ── Pays bloqués (domaines nationaux) ──────────────────────────────────

    /** Préférence locale (jamais synchronisée) ; absente = présélection. */
    private fun pushBlockedTlds() {
        val text = prefs().getString(KEY_TLDS, null) ?: NyxCore.guardDefaultBlockedTlds().orEmpty()
        NyxCore.guardSetBlockedTlds(text)
    }

    /** Régions → pays → domaines cochés (JSON de `guard_api::countries_json`). */
    fun countries(): String = if (NyxCore.loaded) NyxCore.guardCountries().orEmpty() else "[]"

    /** Coche / décoche un domaine national (ASCII, ex. `ru`, `xn--p1ai`). */
    fun setBlockedTld(tld: String, on: Boolean) {
        if (!NyxCore.loaded) return
        val text = NyxCore.guardSetBlockedTld(tld, on) ?: return
        prefs().edit().putString(KEY_TLDS, text).apply()
    }

    /** Retour à la présélection. */
    fun resetBlockedTlds() {
        prefs().edit().remove(KEY_TLDS).apply()
        if (NyxCore.loaded) pushBlockedTlds()
    }

    // ── Anti-empreinte (`assets/nyxguard/fp.js`) ───────────────────────────

    /** Onglets dont la WebView porte le script (réinjecté quand la liste d'autorisation change). */
    private val fpTabs: MutableSet<BrowserTab> = Collections.newSetFromMap(WeakHashMap<BrowserTab, Boolean>())

    /** Tous les cadres, avant les scripts de la page ; coupé sur les sites autorisés. Thread UI. */
    private fun attachFp(webView: WebView, tab: BrowserTab) {
        tab.fpHandler?.remove()
        tab.fpHandler = null
        val js = NyxCore.guardFpScript().orEmpty()
        if (js.isEmpty()) return
        try {
            tab.fpHandler = WebViewCompat.addDocumentStartJavaScript(webView, js, setOf("*"))
            fpTabs += tab
        } catch (e: IllegalArgumentException) {
            Log.w(TAG, "Anti-empreinte indisponible", e)
        }
    }

    /** Liste « Autoriser ce site » changée : script réinjecté dans chaque onglet vivant. */
    private fun refreshFp() {
        if (!docStart) return
        for (tab in fpTabs.toList()) {
            val webView = tab.webViewOrNull ?: continue
            attachFp(webView, tab)
        }
    }

    // ── Pages : script de début de document + pont de messages ─────────────

    /**
     * À appeler avant le premier chargement : `content.js` dans tous les
     * cadres, et l'objet `nyxguard` (addWebMessageListener — pas
     * d'addJavascriptInterface). La réponse vise l'origine RÉELLE du cadre.
     */
    fun attach(webView: WebView, tab: BrowserTab) {
        if (!NyxCore.loaded) return
        watchServiceWorkers()
        if (docStart) attachFp(webView, tab)
        if (!messages || !docStart) return
        val js = contentJs ?: return
        val listener = WebViewCompat.WebMessageListener { _, message, sourceOrigin, isMainFrame, proxy ->
            val data = message.data ?: return@WebMessageListener
            if (data.length > MAX_MESSAGE) return@WebMessageListener
            val origin = sourceOrigin.toString()
            if (!origin.startsWith("https://") && !origin.startsWith("http://")) return@WebMessageListener
            val msg = try {
                JSONObject(data)
            } catch (e: JSONException) {
                return@WebMessageListener
            }
            val type = msg.optString("t")
            val frameUrl = "$origin/"
            // Cadre principal : sa propre origine (pageUrl n'est peut-être pas
            // encore mise à jour au début du document).
            val top = if (isMainFrame) frameUrl else tab.pageUrl
            when (type) {
                // Refusés dans la page : fenêtre d'iframe, clic synthétique,
                // sticker, piège à clic, historique bourré, ClickFix, vibration.
                "pop", "click", "sticky", "catcher", "hist", "clip", "vib" -> count(tab)
                "ws" -> {
                    val url = msg.optString("u")
                    val id = msg.optInt("id")
                    if (url.isEmpty() || url.length > 4096) return@WebMessageListener
                    pages.execute {
                        if (NyxCore.guardWebSocketBlocked(url, frameUrl, top)) {
                            count(tab)
                            val out = JSONObject().put("t", "ws").put("id", id).toString()
                            main.post { answer(proxy, out) }
                        }
                    }
                }
                "init" -> pages.execute {
                    val json = NyxCore.guardCosmetic(frameUrl, top).orEmpty()
                    if (json.isNotEmpty()) main.post { answer(proxy, json) }
                }
                "ids" -> pages.execute {
                    val css = NyxCore.guardGenericCss(frameUrl, top, data).orEmpty()
                    if (css.isNotEmpty()) {
                        val out = JSONObject().put("t", "css").put("css", css).toString()
                        main.post { answer(proxy, out) }
                    }
                }
            }
        }
        try {
            WebViewCompat.addWebMessageListener(webView, CHANNEL, setOf("*"), listener)
            WebViewCompat.addDocumentStartJavaScript(webView, js, setOf("*"))
        } catch (e: IllegalArgumentException) {
            Log.e(TAG, "Script de page NyxGuard indisponible", e)
        }
    }

    private var workersWatched = false

    /**
     * Requêtes émises par les service workers des sites : la WebView ne les
     * présente PAS à `shouldInterceptRequest` (une régie servie par un
     * worker, ou un site dont le worker relaie tout, échapperait au
     * filtrage). Un seul client pour toute l'app ; thread réseau. Le
     * `Referer` tient lieu de page source (tiers / « Autoriser ce site »).
     */
    private val workerClient = object : ServiceWorkerClient() {
        override fun shouldInterceptRequest(request: WebResourceRequest): WebResourceResponse? {
            val uri = request.url
            val scheme = uri.scheme?.lowercase()
            if (scheme != "http" && scheme != "https") return null
            val h = request.requestHeaders
            val decision = NyxCore.guardWorkerResponse(
                uri.toString(),
                h["Referer"] ?: h["referer"] ?: "",
                h["Accept"] ?: h["accept"] ?: "",
                h["Sec-Fetch-Dest"] ?: h["sec-fetch-dest"] ?: "",
            ) ?: return null
            total.incrementAndGet()
            if (decision.isEmpty()) return WebViewSetup.blockedResponse()
            return redirectResponse(decision) ?: WebViewSetup.blockedResponse()
        }
    }

    /** Profil par défaut : une fois pour toute l'app. */
    private fun watchServiceWorkers() {
        if (workersWatched) return
        workersWatched = true
        watchServiceWorkers(
            try {
                ServiceWorkerController.getInstance()
            } catch (e: RuntimeException) {
                Log.w(TAG, "Service workers non filtrés", e)
                return
            },
        )
    }

    /**
     * Service workers d'un profil WebView précis (navigation privée,
     * cf. [PrivateMode]) : chaque profil a son propre contrôleur.
     */
    fun watchServiceWorkers(controller: ServiceWorkerController) {
        if (!NyxCore.loaded) return
        try {
            controller.setServiceWorkerClient(workerClient)
        } catch (e: RuntimeException) {
            Log.w(TAG, "Service workers non filtrés", e)
        }
    }

    private fun answer(proxy: JavaScriptReplyProxy, message: String) {
        try {
            proxy.postMessage(message)
        } catch (e: RuntimeException) {
            // Cadre ou WebView disparus entre-temps.
        }
    }

    /**
     * Amorçage synchrone : scriptlets de l'hôte de [url] enregistrés en
     * début de document pour son origine, AVANT la navigation — ils
     * s'exécutent ainsi avant les scripts de la page (la réponse
     * asynchrone du pont arriverait parfois trop tard). Thread UI.
     */
    fun prime(tab: BrowserTab, url: String) {
        if (!NyxCore.loaded || !docStart) return
        val uri = Uri.parse(url)
        val scheme = uri.scheme?.lowercase()
        val host = uri.host
        if ((scheme != "https" && scheme != "http") || host.isNullOrEmpty() || host == NewTabPage.HOST) return
        val origin = "$scheme://$host" + if (uri.port != -1) ":${uri.port}" else ""
        if (tab.primedOrigin == origin) return
        unprime(tab)
        val js = NyxCore.guardScriptlets(url).orEmpty()
        if (js.isEmpty()) return
        try {
            tab.primeHandler = WebViewCompat.addDocumentStartJavaScript(tab.webView, js, setOf(origin))
            tab.primedOrigin = origin
        } catch (e: IllegalArgumentException) {
            Log.w(TAG, "Amorçage refusé pour $origin", e)
        }
    }

    fun unprime(tab: BrowserTab) {
        tab.primeHandler?.remove()
        tab.primeHandler = null
        tab.primedOrigin = null
    }

    // ── Réponses réseau ────────────────────────────────────────────────────

    /** `data:<mime>;base64,<…>` → réponse neutre ; `null` si mal formée. */
    fun redirectResponse(dataUrl: String): WebResourceResponse? {
        val comma = dataUrl.indexOf(',')
        if (!dataUrl.startsWith("data:") || comma < 0) return null
        val meta = dataUrl.substring(5, comma)
        val mime = meta.substringBefore(';').ifEmpty { "text/plain" }
        val bytes = try {
            Base64.decode(dataUrl.substring(comma + 1), Base64.DEFAULT)
        } catch (e: IllegalArgumentException) {
            return null
        }
        return WebResourceResponse(
            mime, "utf-8", 200, "OK",
            mapOf("Access-Control-Allow-Origin" to "*", "Cache-Control" to "no-store"),
            ByteArrayInputStream(bytes),
        )
    }

    // ── Page « redirection bloquée » ───────────────────────────────────────

    /** Page d'alerte pleine page pour [target] (`k`, `u`, détails `i` calculés en Rust). */
    fun interstitialUrl(target: String, kind: String): String {
        val query = if (NyxCore.loaded) NyxCore.guardInterstitialQuery(target, kind).orEmpty() else ""
        return "https://${NewTabPage.HOST}$INTERSTITIAL_PATH?" +
            query.ifEmpty { "k=${Uri.encode(kind)}&u=${Uri.encode(target)}" }
    }

    fun isInterstitial(url: String?): Boolean =
        url != null && url.startsWith("https://${NewTabPage.HOST}$INTERSTITIAL_PATH")

    fun isInterstitialRequest(uri: Uri): Boolean = NewTabPage.isAppAssets(uri) && uri.path == INTERSTITIAL_PATH

    /** Page servie par l'app (jamais par le site), CSP stricte. */
    fun interstitialResponse(): WebResourceResponse {
        val template = try {
            app.assets.open("nyxguard/blocked.html").bufferedReader(Charsets.UTF_8).use { it.readText() }
        } catch (e: IOException) {
            return NewTabPage.notFound()
        }
        val state = NyxTheme.wuState(app)
        val page = if (state == null) NyxCore.safeRenderPage(template) else NyxCore.safeRenderPageWu(template, state.palette, "", "")
        return WebResourceResponse(
            "text/html", "utf-8", 200, "OK",
            mapOf(
                "Content-Security-Policy" to "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:",
                "Cache-Control" to "no-store",
            ),
            ByteArrayInputStream(page.toByteArray(Charsets.UTF_8)),
        )
    }
}
