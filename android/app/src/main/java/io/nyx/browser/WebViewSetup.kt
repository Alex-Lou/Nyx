package io.nyx.browser

import android.Manifest
import android.app.Activity
import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Typeface
import android.net.http.SslError
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.Message
import android.os.SystemClock
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.BackgroundColorSpan
import android.text.style.StyleSpan
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inputmethod.InputMethodManager
import android.webkit.ConsoleMessage
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.JsPromptResult
import android.webkit.JsResult
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.SslErrorHandler
import android.webkit.URLUtil
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import androidx.activity.result.ActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewAssetLoader
import androidx.webkit.WebViewFeature
import org.json.JSONException
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.net.URISyntaxException

/**
 * Mise en place commune des WebView de Nyx, partagée par les onglets
 * ([MainActivity]) et les applis web installées ([WebAppActivity]) :
 * réglages de sécurité, Version ordinateur, blocage NyxGuard,
 * téléchargements, envoi de fichiers, plein écran, permissions de site,
 * liens externes, console.
 *
 * Une instance par activité, créée en initialiseur de propriété (les
 * `registerForActivityResult` doivent précéder `onStart`). [isAlive] dit si
 * un onglet est toujours ouvert (dialogue de permission répondu trop tard).
 */
class WebViewSetup(
    private val activity: AppCompatActivity,
    private val isAlive: (BrowserTab) -> Boolean,
) {
    /** Conteneur plein écran des vidéos, à fournir après `setContentView`. */
    lateinit var fullscreen: FrameLayout

    /** Suite d'une demande de permissions Android en cours (une seule à la fois). */
    private var pendingPermissions: (() -> Unit)? = null
    private val permissionLauncher =
        activity.registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            // Résultat relu via checkSelfPermission : seule source de vérité.
            val next = pendingPermissions
            pendingPermissions = null
            next?.invoke()
        }

    /** Fichiers fabriqués dans la page (`blob:`/`data:`) : cf. [PageDownloads]. */
    private val pageDownloads = PageDownloads(activity) { onGranted ->
        withPermissions(arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE)) { granted ->
            if (Manifest.permission.WRITE_EXTERNAL_STORAGE in granted) onGranted() else NyxToast.show(activity, R.string.download_no_storage)
        }
    }

    /** Origines autorisées à lire du contenu protégé (DRM), pour la session. */
    private val drmOrigins = mutableSetOf<String>()

    /** Vidéo plein écran : vue fournie par la WebView de [customViewTab]. */
    private var customView: View? = null
    private var customViewCallback: WebChromeClient.CustomViewCallback? = null
    private var customViewTab: BrowserTab? = null

    /** Envoi de fichiers (`<input type=file>`) : un seul sélecteur ouvert à la fois. */
    private var fileCallback: ValueCallback<Array<Uri>>? = null
    private var fileCallbackTab: BrowserTab? = null
    private val fileChooser =
        activity.registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            deliverFiles(result)
        }

    /** Entrée / sortie du plein écran vidéo (miniature automatique suspendue). */
    var onFullscreenChanged: (() -> Unit)? = null

    val fullscreenTab: BrowserTab? get() = customViewTab
    val isFullscreen: Boolean get() = customView != null

    // ── Réglages ──────────────────────────────────────────────────────────

    /** Réglages de sécurité, UA (mobile / ordinateur), téléchargements. */
    fun configure(tab: BrowserTab, initialUrl: String?) {
        val webView = tab.webView
        webView.setBackgroundColor(NyxTheme.color(activity, R.color.nyx_void))
        val s = webView.settings
        s.javaScriptEnabled = true
        s.domStorageEnabled = true
        s.allowFileAccess = false
        s.allowContentAccess = false
        s.mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        // Fenêtres multiples ACTIVÉES : sans elles, window.open naviguait
        // l'onglet courant (popunder). Chaque nouvelle fenêtre passe par
        // onCreateWindow (geste exigé, cible vérifiée par NyxGuard) ; sans
        // geste, Chromium la refuse d'office (ouverture auto désactivée).
        s.setSupportMultipleWindows(true)
        s.javaScriptCanOpenWindowsAutomatically = false
        s.mediaPlaybackRequiresUserGesture = true
        s.setSupportZoom(true)
        s.builtInZoomControls = true
        s.displayZoomControls = false
        // Se présenter comme un vrai navigateur (sans « ; wv » ni « Version/4.0 ») :
        // Google & co servent leur site complet et n'interdisent pas la connexion.
        tab.desktop = DesktopMode.forUrl(activity, initialUrl.orEmpty(), tab.isPrivate)
        DesktopMode.apply(activity, webView, tab.desktop)
        // Safe Browsing : laissé à sa valeur par défaut (activé).
        if (WebViewFeature.isFeatureSupported(WebViewFeature.ALGORITHMIC_DARKENING)) {
            // « Sites en sombre » : réglage, palette et exceptions par site (cf. SiteDarkening).
            SiteDarkening.attach(activity, webView, initialUrl.orEmpty(), tab.isPrivate)
        }
        // Même magasin de cookies pour toutes les WebView de l'app : une appli
        // installée reste connectée comme dans le navigateur. Onglet privé :
        // celui de son profil (cf. PrivateMode), jamais le magasin commun.
        val cookies = cookiesFor(tab, webView)
        cookies.setAcceptCookie(true)
        cookies.setAcceptThirdPartyCookies(webView, false)
        pageDownloads.attach(webView)
        webView.setDownloadListener { link, userAgent, contentDisposition, mimeType, _ ->
            confirmDownload(tab, link, userAgent, contentDisposition, mimeType, cookiesFor(tab, webView))
        }
        // NyxGuard : cosmétique + scriptlets dans tous les cadres.
        NyxGuardAndroid.attach(webView, tab)
        // Économie de données : images au toucher (cf. DataSaver).
        DataSaver.attach(activity, tab)
    }

    /** Magasin de cookies de [webView] : celui du profil privé pour un onglet privé. */
    private fun cookiesFor(tab: BrowserTab, webView: WebView): CookieManager =
        if (tab.isPrivate) PrivateMode.cookieManager(webView) else CookieManager.getInstance()

    /** Bascule Version ordinateur de l'onglet ; recharge si l'UA change. */
    fun setDesktop(tab: BrowserTab, desktop: Boolean, reload: Boolean) {
        tab.desktop = desktop
        if (DesktopMode.apply(activity, tab.webView, desktop) && reload) tab.webView.reload()
    }

    /**
     * Navigation principale vers [url] : si le mode voulu pour ce site
     * diffère de l'UA courant, l'UA est changé et la navigation relancée
     * (GET seulement). `true` = navigation reprise ici.
     */
    fun followSiteMode(tab: BrowserTab, view: WebView, request: WebResourceRequest): Boolean {
        val url = request.url.toString()
        val wanted = DesktopMode.forUrl(activity, url, tab.isPrivate)
        if (wanted == tab.desktop || !request.method.equals("GET", ignoreCase = true)) return false
        tab.desktop = wanted
        if (!DesktopMode.apply(activity, view, wanted)) return false
        view.loadUrl(url)
        return true
    }

    // ── NyxGuard : popups et navigations ──────────────────────────────────

    /**
     * Nouvelle fenêtre autorisée (geste + cible propre) : l'activité l'ouvre
     * en onglet d'arrière-plan. `null` (applis web) : ouverte dans le
     * navigateur, jamais dans la fenêtre de l'appli.
     */
    var onPopup: ((BrowserTab, String) -> Unit)? = null

    /** Téléchargement lancé depuis [BrowserTab] : adresse du fichier. */
    var onDownloadUrl: ((BrowserTab, String) -> Unit)? = null

    private val mainHandler = Handler(Looper.getMainLooper())

    /**
     * `window.open` / `target=_blank`. Sans geste : refusé. Avec geste :
     * une WebView temporaire (JS coupé, rien chargé) reçoit la fenêtre le
     * temps de lire l'URL visée, puis est détruite ; la cible est vérifiée
     * comme popup (`$popup`, domaines publicitaires, malveillance).
     */
    private fun onCreateWindow(tab: BrowserTab, isUserGesture: Boolean, resultMsg: Message): Boolean {
        if (!isUserGesture) {
            NyxGuardAndroid.count(tab)
            return false
        }
        val transport = resultMsg.obj as? WebView.WebViewTransport ?: return false
        // Fenêtre « tab-under » ouverte (cf. guardNavigation) ; sa cible est
        // lue ci-dessous, une navigation de l'onglet attend jusque-là.
        tab.lastPopupAt = SystemClock.uptimeMillis()
        tab.lastPopupTarget = ""
        tab.popupPending = true
        // Lien réellement touché (vide si le doigt n'était pas sur un lien :
        // clic détourné par un script de pub → pop-under).
        val hit = tab.webView.hitTestResult
        val anchor = if (hit.type == WebView.HitTestResult.SRC_ANCHOR_TYPE) hit.extra.orEmpty() else ""
        val temp = WebView(activity)
        // Onglet privé : la fenêtre reste dans son profil (jamais dans le commun).
        if (tab.isPrivate && !PrivateMode.attach(temp)) {
            temp.destroy()
            tab.popupPending = false
            return false
        }
        temp.settings.javaScriptEnabled = false
        var done = false
        val finish: (String?) -> Unit = finish@{ target ->
            if (done) return@finish
            done = true
            // Jamais détruite depuis l'un de ses propres rappels.
            mainHandler.post { destroyWebView(temp) }
            tab.popupPending = false
            if (target != null && isAlive(tab)) onPopupTarget(tab, target, anchor)
            releaseHeldNav(tab, target)
        }
        temp.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                finish(request.url.toString())
                return true
            }

            override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
                if (url != null && url != "about:blank") {
                    view.stopLoading()
                    finish(url)
                }
            }

            /** Thread réseau : rien n'est chargé, l'URL est relayée au thread UI. */
            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse {
                if (request.isForMainFrame) {
                    val url = request.url.toString()
                    mainHandler.post { finish(url) }
                }
                return blockedResponse()
            }
        }
        transport.webView = temp
        resultMsg.sendToTarget()
        // Fenêtre jamais naviguée (window.open() vide puis abandonnée).
        mainHandler.postDelayed({ finish(null) }, POPUP_RESOLVE_MS)
        return true
    }

    /**
     * Cible d'une nouvelle fenêtre. Jamais hors du web (`intent:`, `market:`…),
     * jamais vers une pub : seulement le même site, ou le site d'un lien
     * réellement touché ; tout le reste est supprimé sans rien ouvrir.
     */
    private fun onPopupTarget(tab: BrowserTab, target: String, anchor: String) {
        val scheme = Uri.parse(target).scheme?.lowercase()
        if (scheme != "http" && scheme != "https") {
            NyxGuardAndroid.count(tab)
            return
        }
        tab.lastPopupTarget = target
        if (NyxCore.loaded && !NyxCore.guardPopupAllowed(target, tab.pageUrl, anchor)) {
            NyxGuardAndroid.count(tab)
            return
        }
        val open = onPopup
        if (open != null) {
            open(tab, target)
            return
        }
        try {
            activity.startActivity(
                Intent(Intent.ACTION_VIEW, Uri.parse(target))
                    .setClass(activity, MainActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        } catch (e: ActivityNotFoundException) {
            Log.w(TAG, "Popup non ouvert", e)
        }
    }

    /**
     * Navigation principale décidée par la page. `true` = prise en charge
     * (bloquée, alerte par-dessus la page, HTTPS tenté d'abord, ou
     * « Continuer quand même » depuis la page d'alerte).
     */
    fun guardNavigation(tab: BrowserTab, view: WebView, request: WebResourceRequest): Boolean {
        val uri = request.url
        val url = uri.toString()
        if (NewTabPage.isAppAssets(uri)) {
            val fromAlert = request.hasGesture() && NyxGuardAndroid.isInterstitial(tab.pageUrl)
            when (uri.path) {
                NyxGuardAndroid.PROCEED_PATH -> if (fromAlert) proceed(tab, view, uri)
                // « Modifier les pays bloqués » : Réglages › Pays bloqués.
                NyxGuardAndroid.COUNTRIES_PATH -> if (fromAlert) openCountries()
                else -> return false
            }
            return true
        }
        if (!NyxCore.loaded) return false
        val raw = NyxCore.guardCheckNavigation(url, tab.pageUrl, request.hasGesture()).orEmpty()
        // « Continuer quand même » vaut pour cet hôte, jamais pour un pays
        // bloqué ni le dark web.
        val bypass = uri.host != null && uri.host == tab.guardBypassHost && raw != "tld" && raw != "darkweb"
        val verdict = if (bypass) "" else raw
        if (verdict.isEmpty() && !bypass && isTabUnder(tab, url)) {
            if (tab.heldNav == null) NyxGuardAndroid.count(tab)
            return true
        }
        if (verdict.isEmpty()) {
            if (!bypass) tab.guardBypassHost = null
            if (request.method.equals("GET", ignoreCase = true) && upgradeHttp(tab, view, url)) return true
            NyxGuardAndroid.prime(tab, url)
            return false
        }
        // Navigation annulée : la page en cours (et sa vidéo) reste là,
        // rien n'est chargé à sa place, l'historique ne bouge pas.
        NyxGuardAndroid.count(tab)
        when (verdict) {
            "malware", "phishing", "lookalike", "ip" -> confirmDangerous(tab, view, url, verdict)
            "tld", "darkweb" -> NyxToast.show(activity, NyxCore.guardAlertText(url, verdict).orEmpty(), long = true)
        }
        return true
    }

    /** « Continuer quand même » / « Continuer en HTTP » depuis la page d'alerte. */
    private fun proceed(tab: BrowserTab, view: WebView, uri: Uri) {
        val target = uri.getQueryParameter("u").orEmpty()
        val scheme = Uri.parse(target).scheme?.lowercase()
        if (scheme != "https" && scheme != "http") return
        // Jamais de recours pour un pays bloqué ou le dark web.
        if (NyxCore.guardHardBlock(target).orEmpty().isNotEmpty()) return
        if (uri.getQueryParameter("k") == "http") NyxCore.guardHttpsAllow(target)
        tab.guardBypassHost = Uri.parse(target).host
        tab.httpsTarget = null
        NyxGuardAndroid.prime(tab, target)
        prepareLoad(tab, target)
        view.loadUrl(target)
    }

    private fun openCountries() {
        try {
            activity.startActivity(Intent(activity, BlockedCountriesActivity::class.java))
        } catch (e: ActivityNotFoundException) {
            Log.w(TAG, "Pays bloqués indisponibles", e)
        }
    }

    /**
     * HTTPS d'abord pour une navigation `http://` décidée par la page :
     * `true` = la version `https://` est chargée à la place. Le site
     * renvoie vers http juste après (pas de version chiffrée) : alerte
     * « Ce site ne propose pas de connexion chiffrée ».
     */
    private fun upgradeHttp(tab: BrowserTab, view: WebView, url: String): Boolean {
        val upgraded = NyxCore.guardHttpsUpgrade(url).orEmpty()
        if (upgraded.isEmpty()) return false
        val pending = tab.httpsTarget
        if (pending != null && Uri.parse(pending).host == Uri.parse(url).host) {
            tab.httpsTarget = null
            view.loadUrl(NyxGuardAndroid.interstitialUrl(url, "http"))
            return true
        }
        tab.httpsTarget = upgraded
        tab.httpsFallback = url
        NyxGuardAndroid.prime(tab, upgraded)
        prepareLoad(tab, upgraded)
        view.loadUrl(upgraded)
        return true
    }

    /**
     * Échec de la tentative `https://` du cadre principal (connexion,
     * certificat, délai) : page « Ce site ne propose pas de connexion
     * chiffrée » avec « Continuer en HTTP » / « Retour ». `true` = pris en
     * charge.
     */
    fun onHttpsFailed(tab: BrowserTab, view: WebView, failedUrl: String): Boolean {
        val pending = tab.httpsTarget ?: return false
        val fallback = tab.httpsFallback ?: return false
        if (Uri.parse(pending).host != Uri.parse(failedUrl).host || !failedUrl.startsWith("https://")) return false
        tab.httpsTarget = null
        view.stopLoading()
        view.loadUrl(NyxGuardAndroid.interstitialUrl(fallback, "http"))
        return true
    }

    /** Page chargée : la tentative https a réussi. */
    fun onPageLoaded(tab: BrowserTab, url: String?) {
        val pending = tab.httpsTarget ?: return
        if (url != null && url.startsWith("https://") && Uri.parse(url).host == Uri.parse(pending).host) tab.httpsTarget = null
    }

    /**
     * « Tab-under » : juste après une tentative de popup (geste détourné,
     * popunder), la page emmène l'onglet vers un autre site que le lien
     * touché — la pub prendrait la place de la page. Annulé sur place.
     */
    private fun isTabUnder(tab: BrowserTab, url: String): Boolean {
        if (SystemClock.uptimeMillis() - tab.lastPopupAt > TAB_UNDER_MS) return false
        val hit = tab.webView.hitTestResult
        val anchor = if (hit.type == WebView.HitTestResult.SRC_ANCHOR_TYPE) hit.extra.orEmpty() else ""
        if (!tab.popupPending) return NyxCore.guardTabUnder(url, tab.pageUrl, anchor, tab.lastPopupTarget)
        // Cible de la fenêtre pas encore lue (quelques millisecondes) : si
        // ce serait un tab-under pour une fenêtre de ce site-ci, la
        // navigation est retenue puis décidée à la lecture (releaseHeldNav).
        if (!NyxCore.guardTabUnder(url, tab.pageUrl, anchor, tab.pageUrl)) return false
        tab.heldNav = url
        tab.heldAnchor = anchor
        return true
    }

    /** Fenêtre lue (`target`, `null` = jamais naviguée) : navigation retenue rejouée ou annulée. */
    private fun releaseHeldNav(tab: BrowserTab, target: String?) {
        val nav = tab.heldNav ?: return
        tab.heldNav = null
        if (!isAlive(tab)) return
        if (target != null && NyxCore.guardTabUnder(nav, tab.pageUrl, tab.heldAnchor, target)) {
            NyxGuardAndroid.count(tab)
            return
        }
        NyxGuardAndroid.prime(tab, nav)
        prepareLoad(tab, nav)
        tab.webView.loadUrl(nav)
    }

    /**
     * Dialogues JS (`alert`, `confirm`, `prompt`, « Quitter la page ? ») :
     * NyxGuard décide (cadre d'un autre site, boucles, pièges au départ).
     * `false` = dialogue habituel de la WebView ; sinon tu en silence
     * (alerte acquittée, confirmation / saisie annulées, départ accepté).
     */
    fun onJsDialog(tab: BrowserTab, kind: String, url: String?, result: JsResult): Boolean {
        if (!NyxCore.loaded) return false
        val now = SystemClock.uptimeMillis()
        val times = tab.dialogTimes
        while (times.isNotEmpty() && now - times.first() > DIALOG_WINDOW_MS) times.removeFirst()
        val shown = if (kind == DIALOG_UNLOAD) tab.unloadDialogs.get() else times.size
        if (NyxCore.guardDialogAllowed(kind, url.orEmpty(), tab.pageUrl, shown)) {
            if (kind == DIALOG_UNLOAD) {
                tab.unloadDialogs.incrementAndGet()
            } else {
                if (times.size >= MAX_DIALOG_TIMES) times.removeFirst()
                times.addLast(now)
            }
            return false
        }
        NyxGuardAndroid.count(tab)
        if (kind == DIALOG_ALERT || kind == DIALOG_UNLOAD) result.confirm() else result.cancel()
        return true
    }

    private var dangerDialog: androidx.appcompat.app.AlertDialog? = null

    /**
     * Site dangereux visé par la page (malveillance, hameçonnage, sosie, IP
     * brute) : fenêtre par-dessus la page (jamais de page de remplacement).
     * « Rester ici » par défaut ; « Continuer quand même » charge le site
     * pour cet hôte seulement. Une seule à la fois.
     */
    private fun confirmDangerous(tab: BrowserTab, view: WebView, url: String, kind: String) {
        if (dangerDialog?.isShowing == true || activity.isFinishing || activity.isDestroyed) return
        val host = Uri.parse(url).host.orEmpty()
        val title = when (kind) {
            "phishing" -> R.string.guard_phishing_title
            "lookalike" -> R.string.guard_lookalike_title
            "ip" -> R.string.guard_ip_title
            else -> R.string.guard_danger_title
        }
        val message: CharSequence = when (kind) {
            "phishing" -> activity.getString(R.string.guard_phishing_message, host)
            "lookalike" -> lookalikeMessage(url, host)
            "ip" -> activity.getString(R.string.guard_ip_message, host)
            else -> activity.getString(R.string.guard_danger_message, host)
        }
        dangerDialog = NyxTheme.dialog(activity)
            .setTitle(title)
            .setMessage(message)
            .setPositiveButton(R.string.guard_danger_stay, null)
            .setNegativeButton(R.string.guard_danger_go) { _, _ ->
                if (!isAlive(tab)) return@setNegativeButton
                tab.guardBypassHost = host
                NyxGuardAndroid.prime(tab, url)
                prepareLoad(tab, url)
                view.loadUrl(url)
            }
            .setOnDismissListener { dangerDialog = null }
            .show()
    }

    /**
     * Sosie : ce que l'œil voit (caractères trompeurs surlignés), l'adresse
     * réelle (ASCII / punycode) et la raison, calculés en Rust.
     */
    private fun lookalikeMessage(url: String, host: String): CharSequence {
        val info = try {
            JSONObject(NyxCore.guardAlertJson(url, "lookalike").orEmpty())
        } catch (e: JSONException) {
            JSONObject()
        }
        val shown = info.optString("unicode", host)
        val marks = info.optJSONArray("marks")
        val marked = (0 until (marks?.length() ?: 0)).map { marks!!.optInt(it, -1) }.toSet()
        val out = SpannableStringBuilder(activity.getString(R.string.guard_lookalike_lead))
        val warn = NyxTheme.color(activity, R.color.nyx_error)
        var i = 0
        var index = 0
        while (i < shown.length) {
            val cp = shown.codePointAt(i)
            val len = Character.charCount(cp)
            val start = out.length
            out.append(shown, i, i + len)
            if (index in marked) {
                out.setSpan(BackgroundColorSpan(warn), start, out.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                out.setSpan(StyleSpan(Typeface.BOLD), start, out.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            i += len
            index++
        }
        out.append("\n\n")
        out.append(activity.getString(R.string.guard_lookalike_real, info.optString("ascii", host)))
        out.append("\n\n")
        out.append(activity.getString(R.string.guard_lookalike_why, info.optString("why")))
        return out
    }

    /**
     * Chargement décidé par l'utilisateur (barre d'adresse, favori, lien
     * venu d'une autre appli) : HTTPS tenté d'abord ; page d'alerte pleine
     * page pour un pays bloqué, le dark web (sans recours), un site
     * malveillant ou d'hameçonnage, un sosie, une IP brute (« Continuer
     * quand même »). Renvoie l'URL à charger. Amorce aussi les scriptlets.
     */
    fun guardLoad(tab: BrowserTab, url: String): String {
        if (!url.startsWith("http://") && !url.startsWith("https://")) return url
        if (!NyxCore.loaded) return url
        var target = url
        val upgraded = NyxCore.guardHttpsUpgrade(url).orEmpty()
        if (upgraded.isNotEmpty()) {
            tab.httpsTarget = upgraded
            tab.httpsFallback = url
            target = upgraded
        } else {
            tab.httpsTarget = null
        }
        val kind = NyxCore.guardCheckTyped(target).orEmpty()
        val hard = kind == "tld" || kind == "darkweb"
        if (kind.isNotEmpty() && (hard || Uri.parse(target).host != tab.guardBypassHost)) {
            tab.httpsTarget = null
            return NyxGuardAndroid.interstitialUrl(target, kind)
        }
        NyxGuardAndroid.prime(tab, target)
        return target
    }

    /** Avant un `loadUrl` décidé par l'app (barre d'adresse, favori…). */
    fun prepareLoad(tab: BrowserTab, url: String) {
        if (!url.startsWith("http://") && !url.startsWith("https://")) return
        val wanted = DesktopMode.forUrl(activity, url, tab.isPrivate)
        if (wanted != tab.desktop) setDesktop(tab, wanted, reload = false)
    }

    /** Rend la main à la page : aucun callback WebView ne survit à l'onglet. */
    fun releaseTab(tab: BrowserTab) {
        if (fileCallbackTab === tab) cancelFileChooser()
        if (customViewTab === tab) exitFullscreen(notifyPage = true)
        settlePagePermissions(tab)
        DataSaver.detach(tab)
    }

    /** Aucune fuite : détachée du parent, chargement arrêté, puis détruite. */
    fun destroyWebView(webView: WebView) {
        (webView.parent as? ViewGroup)?.removeView(webView)
        webView.stopLoading()
        webView.setDownloadListener(null)
        pageDownloads.detach(webView)
        webView.setFindListener(null)
        webView.webChromeClient = null
        webView.destroy()
    }

    private fun hideKeyboard() {
        val imm = activity.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        imm.hideSoftInputFromWindow(activity.window.decorView.windowToken, 0)
    }

    // ── Permissions Android ────────────────────────────────────────────────

    private fun isGranted(permission: String): Boolean =
        ContextCompat.checkSelfPermission(activity, permission) == PackageManager.PERMISSION_GRANTED

    /**
     * Demande les permissions manquantes puis rend celles accordées. Une
     * seule demande à la fois : une seconde, concurrente, reçoit l'état actuel.
     */
    private fun withPermissions(permissions: Array<String>, onResult: (Set<String>) -> Unit) {
        val missing = permissions.filterNot { isGranted(it) }
        if (missing.isEmpty() || pendingPermissions != null) {
            onResult(permissions.filter { isGranted(it) }.toSet())
            return
        }
        pendingPermissions = { onResult(permissions.filter { isGranted(it) }.toSet()) }
        permissionLauncher.launch(missing.toTypedArray())
    }

    // ── Téléchargements ────────────────────────────────────────────────────

    /**
     * Avant un téléchargement : pays bloqué / dark web → refusé en silence
     * (compté) ; exécutable ou script (`.apk`, `.exe`, `.bat`, `.js`…) →
     * alerte qui nomme le site, « Télécharger quand même » / « Annuler »
     * (formulation forte si le site n'a été ni tapé ni mis en favori, ou si
     * extension et type se contredisent). Décisions : `download_policy`.
     */
    private fun confirmDownload(
        tab: BrowserTab,
        url: String?,
        userAgent: String?,
        contentDisposition: String?,
        mimeType: String?,
        cookies: CookieManager,
    ) {
        if (url == null || !NyxCore.loaded) {
            startDownload(tab, url, userAgent, contentDisposition, mimeType, cookies)
            return
        }
        val name = NyxCore.safeSanitizeFilename(URLUtil.guessFileName(url, contentDisposition, mimeType))
        val verdict = NyxCore.guardDownloadAlert(name, mimeType.orEmpty(), url, tab.pageUrl, tab.typedUrl).orEmpty()
        if (verdict == "block") {
            NyxGuardAndroid.count(tab)
            return
        }
        if (verdict.isEmpty()) {
            startDownload(tab, url, userAgent, contentDisposition, mimeType, cookies)
            return
        }
        val alert = try {
            JSONObject(verdict)
        } catch (e: JSONException) {
            startDownload(tab, url, userAgent, contentDisposition, mimeType, cookies)
            return
        }
        if (activity.isFinishing || activity.isDestroyed) return
        val danger = alert.optString("level") == "danger"
        val site = alert.optString("site").ifEmpty { Uri.parse(url).host.orEmpty() }
        val from = alert.optString("from")
        val reasons = alert.optJSONArray("reasons")
        val text = StringBuilder(activity.getString(R.string.download_alert_message, alert.optString("name", name), site))
        if (from.isNotEmpty()) text.append("\n").append(activity.getString(R.string.download_alert_from, from))
        for (i in 0 until (reasons?.length() ?: 0)) text.append("\n\n• ").append(reasons!!.optString(i))
        NyxTheme.dialog(activity)
            .setTitle(if (danger) R.string.download_alert_title_danger else R.string.download_alert_title)
            .setMessage(text)
            .setPositiveButton(R.string.download_alert_cancel, null)
            .setNegativeButton(R.string.download_alert_go) { _, _ ->
                if (isAlive(tab)) startDownload(tab, url, userAgent, contentDisposition, mimeType, cookies)
            }
            .show()
    }

    /**
     * Confie un téléchargement http(s) au DownloadManager (dossier
     * Téléchargements, notification à la fin), avec les cookies et l'UA de la
     * page pour les liens authentifiés. Nom assaini par nyx-core.
     */
    private fun startDownload(
        tab: BrowserTab,
        url: String?,
        userAgent: String?,
        contentDisposition: String?,
        mimeType: String?,
        cookies: CookieManager,
    ) {
        val scheme = url?.let { Uri.parse(it).scheme?.lowercase() }
        if (url != null && (scheme == "blob" || scheme == "data") && isAlive(tab)) {
            // Fichier fabriqué dans la page : relu depuis la page elle-même.
            pageDownloads.start(tab.webView, url, contentDisposition, mimeType)
            return
        }
        if (url == null || (scheme != "http" && scheme != "https")) {
            NyxToast.show(activity, R.string.download_unsupported)
            return
        }
        val name = NyxCore.safeSanitizeFilename(URLUtil.guessFileName(url, contentDisposition, mimeType))
        val request = DownloadManager.Request(Uri.parse(url))
            .setTitle(name)
            .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
        if (!mimeType.isNullOrBlank()) request.setMimeType(mimeType)
        cookies.getCookie(url)?.let { request.addRequestHeader("Cookie", it) }
        if (!userAgent.isNullOrBlank()) request.addRequestHeader("User-Agent", userAgent)

        // API 29+ : écrire dans Téléchargements via DownloadManager ne demande rien.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            enqueueDownload(tab, request, name, url, mimeType)
            return
        }
        withPermissions(arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE)) { granted ->
            if (Manifest.permission.WRITE_EXTERNAL_STORAGE in granted) {
                enqueueDownload(tab, request, name, url, mimeType)
            } else {
                NyxToast.show(activity, R.string.download_no_storage)
            }
        }
    }

    private fun enqueueDownload(tab: BrowserTab, request: DownloadManager.Request, name: String, url: String, mimeType: String?) {
        try {
            request.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name)
            val dm = activity.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
            val id = dm.enqueue(request)
            // Journal : type et extension seulement, jamais le nom du fichier.
            val ext = name.substringAfterLast('.', "").take(8)
            NyxLog.i(NyxLog.TELECHARGEMENTS, "Téléchargement lancé (${mimeType ?: "type inconnu"}, .$ext) depuis ${NyxLog.host(url, tab.isPrivate)}")
            // Écran « Téléchargements » : onglets normaux seulement (cf. DownloadIndex).
            if (!tab.isPrivate) DownloadIndex.record(activity, id, name, mimeType, tab.pageUrl, url)
            // Pastille Nyx : progression, puis « Terminé · Ouvrir ».
            DownloadPill.track(activity, id, name)
            // Adresse du fichier visible (et copiable) dans la barre d'adresse.
            onDownloadUrl?.invoke(tab, url)
        } catch (e: RuntimeException) {
            // IllegalState (stockage indisponible), Security, IllegalArgument…
            Log.w(TAG, "Téléchargement refusé", e)
            NyxLog.w(NyxLog.TELECHARGEMENTS, "Téléchargement refusé : ${e.javaClass.simpleName}")
            NyxToast.show(activity, R.string.download_failed)
        }
    }

    // ── Permissions demandées par les pages ────────────────────────────────

    /**
     * Hôte d'une origine éligible aux permissions : https uniquement, jamais
     * la page Nouvel onglet interne. `null` = refus d'office.
     */
    private fun permissionHost(origin: Uri?): String? {
        if (origin == null || origin.scheme?.lowercase() != "https") return null
        val host = origin.host?.lowercase()
        return if (host.isNullOrEmpty() || host == NewTabPage.HOST) null else host
    }

    /** Ressource WebView → permission Android requise (`""` : aucune, `null` : refusée). */
    private fun androidPermissionFor(resource: String): String? = when (resource) {
        PermissionRequest.RESOURCE_VIDEO_CAPTURE -> Manifest.permission.CAMERA
        PermissionRequest.RESOURCE_AUDIO_CAPTURE -> Manifest.permission.RECORD_AUDIO
        PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID -> ""
        else -> null
    }

    private fun resourceLabel(resource: String): String = when (resource) {
        PermissionRequest.RESOURCE_VIDEO_CAPTURE -> activity.getString(R.string.perm_camera)
        PermissionRequest.RESOURCE_AUDIO_CAPTURE -> activity.getString(R.string.perm_microphone)
        else -> activity.getString(R.string.perm_drm)
    }

    private fun onPagePermissionRequest(tab: BrowserTab, request: PermissionRequest) {
        val host = permissionHost(request.origin)
        // Ressources inconnues (MIDI SysEx…) : jamais accordées.
        val wanted = request.resources.filter { androidPermissionFor(it) != null }
        if (host == null || wanted.isEmpty() || tab.permissionRequest != null || tab.prompt != null) {
            request.deny()
            return
        }
        val origin = request.origin.toString()
        if (wanted.all { it == PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID } && origin in drmOrigins) {
            request.grant(wanted.toTypedArray())
            return
        }
        tab.permissionRequest = request
        val what = joinLabels(wanted.map { resourceLabel(it) })
        askUser(
            tab,
            activity.getString(R.string.perm_message, host, what),
            onAllow = {
                val needed = wanted.mapNotNull { androidPermissionFor(it) }.filter { it.isNotEmpty() }
                withPermissions(needed.toTypedArray()) { granted ->
                    finishPermissionRequest(tab, request, origin, wanted, granted)
                }
            },
            onDeny = {
                if (tab.permissionRequest === request) {
                    tab.permissionRequest = null
                    request.deny()
                }
            },
        )
    }

    private fun finishPermissionRequest(
        tab: BrowserTab,
        request: PermissionRequest,
        origin: String,
        wanted: List<String>,
        granted: Set<String>,
    ) {
        // Onglet fermé ou demande annulée entre-temps : déjà soldée.
        if (tab.permissionRequest !== request) return
        tab.permissionRequest = null
        val allowed = wanted.filter {
            val permission = androidPermissionFor(it)
            permission != null && (permission.isEmpty() || permission in granted)
        }
        if (PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID in allowed) drmOrigins.add(origin)
        if (allowed.isEmpty()) {
            request.deny()
        } else {
            request.grant(allowed.toTypedArray())
        }
        if (allowed.size < wanted.size) {
            NyxToast.show(activity, R.string.perm_system_denied)
        }
    }

    private fun cancelPagePermission(tab: BrowserTab, request: PermissionRequest) {
        if (tab.permissionRequest !== request) return
        tab.permissionRequest = null
        dismissPrompt(tab)
    }

    private fun onGeolocationPrompt(tab: BrowserTab, origin: String, callback: GeolocationPermissions.Callback) {
        val host = permissionHost(Uri.parse(origin))
        if (host == null || tab.geoCallback != null || tab.prompt != null) {
            callback.invoke(origin, false, false)
            return
        }
        tab.geoCallback = callback
        tab.geoOrigin = origin
        askUser(
            tab,
            activity.getString(R.string.perm_message, host, activity.getString(R.string.perm_location)),
            onAllow = {
                val location = arrayOf(
                    Manifest.permission.ACCESS_FINE_LOCATION,
                    Manifest.permission.ACCESS_COARSE_LOCATION,
                )
                withPermissions(location) { granted ->
                    finishGeolocation(tab, callback, granted.isNotEmpty())
                    if (granted.isEmpty()) {
                        NyxToast.show(activity, R.string.perm_system_denied)
                    }
                }
            },
            onDeny = { finishGeolocation(tab, callback, false) },
        )
    }

    /** `retain = false` : la décision ne vaut que pour cette demande. */
    private fun finishGeolocation(tab: BrowserTab, callback: GeolocationPermissions.Callback, allowed: Boolean) {
        if (tab.geoCallback !== callback) return
        val origin = tab.geoOrigin
        tab.geoCallback = null
        tab.geoOrigin = null
        if (origin != null) callback.invoke(origin, allowed, false)
    }

    private fun onGeolocationHidden(tab: BrowserTab) {
        val callback = tab.geoCallback ?: return
        finishGeolocation(tab, callback, false)
        dismissPrompt(tab)
    }

    /** Dialogue « <hôte> veut utiliser … » ; fermé sans choix = refus. */
    private fun askUser(tab: BrowserTab, message: String, onAllow: () -> Unit, onDeny: () -> Unit) {
        var allowed = false
        val dialog = NyxTheme.dialog(activity)
            .setTitle(R.string.perm_title)
            .setMessage(message)
            .setPositiveButton(R.string.perm_allow) { _, _ -> allowed = true }
            .setNegativeButton(R.string.perm_deny, null)
            .create()
        dialog.setOnDismissListener {
            if (tab.prompt === dialog) tab.prompt = null
            if (allowed && isAlive(tab)) onAllow() else onDeny()
        }
        tab.prompt = dialog
        dialog.show()
    }

    private fun dismissPrompt(tab: BrowserTab) {
        val dialog = tab.prompt ?: return
        tab.prompt = null
        dialog.dismiss()
    }

    /** Fermeture d'onglet : tout ce qui est en attente est refusé. */
    private fun settlePagePermissions(tab: BrowserTab) {
        tab.permissionRequest?.let {
            tab.permissionRequest = null
            it.deny()
        }
        tab.geoCallback?.let { finishGeolocation(tab, it, false) }
        dismissPrompt(tab)
    }

    private fun joinLabels(labels: List<String>): String = when (labels.size) {
        0 -> ""
        1 -> labels[0]
        else -> labels.dropLast(1).joinToString(", ") + activity.getString(R.string.perm_and) + labels.last()
    }

    // ── Plein écran ────────────────────────────────────────────────────────

    private fun enterFullscreen(tab: BrowserTab, view: View, callback: WebChromeClient.CustomViewCallback) {
        if (customView != null) {
            // Déjà en plein écran : on refuse la seconde vue.
            callback.onCustomViewHidden()
            return
        }
        hideKeyboard()
        customView = view
        customViewCallback = callback
        customViewTab = tab
        fullscreen.addView(
            view,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
        )
        fullscreen.visibility = View.VISIBLE
        WindowCompat.getInsetsController(activity.window, activity.window.decorView).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }
        activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_FULL_SENSOR
        onFullscreenChanged?.invoke()
    }

    /**
     * Quitte le plein écran. `notifyPage` : sortie décidée par l'app (retour,
     * onglet fermé) — la page doit en être informée ; inutile quand c'est elle
     * qui l'a demandée (`onHideCustomView`).
     */
    fun exitFullscreen(notifyPage: Boolean) {
        val view = customView ?: return
        val callback = customViewCallback
        customView = null
        customViewCallback = null
        customViewTab = null
        fullscreen.removeView(view)
        fullscreen.visibility = View.GONE
        WindowCompat.getInsetsController(activity.window, activity.window.decorView)
            .show(WindowInsetsCompat.Type.systemBars())
        activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        if (notifyPage) callback?.onCustomViewHidden()
        onFullscreenChanged?.invoke()
    }

    // ── Envoi de fichiers ──────────────────────────────────────────────────

    private fun showFileChooser(
        tab: BrowserTab,
        callback: ValueCallback<Array<Uri>>,
        params: WebChromeClient.FileChooserParams,
    ): Boolean {
        cancelFileChooser()
        val intent = try {
            params.createIntent()
        } catch (e: RuntimeException) {
            callback.onReceiveValue(null)
            return true
        }
        if (params.mode == WebChromeClient.FileChooserParams.MODE_OPEN_MULTIPLE) {
            intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
        }
        fileCallback = callback
        fileCallbackTab = tab
        try {
            fileChooser.launch(intent)
        } catch (e: ActivityNotFoundException) {
            cancelFileChooser()
            NyxToast.show(activity, R.string.no_file_picker)
        }
        return true
    }

    private fun deliverFiles(result: ActivityResult) {
        val callback = fileCallback ?: return
        fileCallback = null
        fileCallbackTab = null
        val data = result.data
        val clip = data?.clipData
        val uris: Array<Uri>? = if (result.resultCode == Activity.RESULT_OK && clip != null && clip.itemCount > 0) {
            // Sélection multiple : ClipData (parseResult ne lit que `data`).
            (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }.toTypedArray()
        } else {
            WebChromeClient.FileChooserParams.parseResult(result.resultCode, data)
        }
        callback.onReceiveValue(uris)
    }

    /** La page attend toujours une réponse : `null` = annulé. */
    private fun cancelFileChooser() {
        val callback = fileCallback ?: return
        fileCallback = null
        fileCallbackTab = null
        callback.onReceiveValue(null)
    }

    // ── Navigation externe ─────────────────────────────────────────────────

    /**
     * `intent:`, `market:`, `tel:`, `mailto:` demandés par une page.
     *
     * Nyx ne cède JAMAIS la main à un autre navigateur : un intent qui mène
     * au web (données http(s), paquet d'un navigateur, `browser_fallback_url`)
     * est ouvert ici même, après NyxGuard. Sans geste de l'utilisateur
     * (redirection de pub vers le Play Store, une appli…) : supprimé.
     * L'intent restant est assaini (BROWSABLE, ni composant ni sélecteur)
     * et ne peut viser qu'une appli non-navigateur.
     */
    fun launchExternal(tab: BrowserTab, view: WebView, url: String, gesture: Boolean) {
        if (!gesture) {
            NyxGuardAndroid.count(tab)
            return
        }
        val intent = try {
            if (url.startsWith("intent:", ignoreCase = true)) {
                Intent.parseUri(url, Intent.URI_INTENT_SCHEME)
            } else {
                Intent(Intent.ACTION_VIEW, Uri.parse(url))
            }
        } catch (e: URISyntaxException) {
            return
        }
        intent.addCategory(Intent.CATEGORY_BROWSABLE)
        intent.component = null
        intent.selector = null

        val web = webTarget(intent)
        val pm = activity.packageManager
        val handler = try {
            pm.resolveActivity(intent, PackageManager.MATCH_DEFAULT_ONLY)?.activityInfo?.packageName
        } catch (e: RuntimeException) {
            null
        }
        val toBrowser = web != null || (intent.`package` ?: handler)?.let { isBrowser(it) } == true
        if (toBrowser) {
            if (web != null) openWebHere(tab, view, web) else NyxGuardAndroid.count(tab)
            return
        }
        try {
            activity.startActivity(intent)
        } catch (e: ActivityNotFoundException) {
            val fallback = intent.getStringExtra(EXTRA_FALLBACK)
            if (fallback != null && isHttp(fallback)) openWebHere(tab, view, fallback) else NyxToast.show(activity, R.string.no_app)
        } catch (e: SecurityException) {
            Log.w(TAG, "Intent refusé", e)
        }
    }

    /** URL web portée par l'intent (données http(s), sinon repli `browser_fallback_url`). */
    private fun webTarget(intent: Intent): String? {
        val data = intent.dataString
        if (data != null && isHttp(data)) return data
        val fallback = intent.getStringExtra(EXTRA_FALLBACK)
        // Repli seulement si l'intent vise un navigateur (sinon : l'appli d'abord).
        val pkg = intent.`package`
        return if (fallback != null && isHttp(fallback) && (pkg == null || isBrowser(pkg))) fallback else null
    }

    private fun isHttp(url: String): Boolean =
        url.startsWith("https://", ignoreCase = true) || url.startsWith("http://", ignoreCase = true)

    /** Paquets des navigateurs installés (Nyx exclu), lus une fois. */
    private val browsers: Set<String> by lazy {
        val probe = Intent(Intent.ACTION_VIEW, Uri.parse("https://example.com")).addCategory(Intent.CATEGORY_BROWSABLE)
        try {
            activity.packageManager.queryIntentActivities(probe, PackageManager.MATCH_ALL)
                .mapNotNull { it.activityInfo?.packageName }
                .filter { it != activity.packageName }
                .toSet()
        } catch (e: RuntimeException) {
            emptySet()
        }
    }

    private fun isBrowser(pkg: String): Boolean = pkg in browsers

    /** Page web demandée via un intent : chargée dans l'onglet, après NyxGuard. */
    private fun openWebHere(tab: BrowserTab, view: WebView, url: String) {
        if (NyxCore.loaded && NyxCore.guardCheckNavigation(url, tab.pageUrl, true).orEmpty().isNotEmpty()) {
            NyxGuardAndroid.count(tab)
            return
        }
        NyxGuardAndroid.prime(tab, url)
        prepareLoad(tab, url)
        view.loadUrl(url)
    }

    // ── Clients WebView de base ────────────────────────────────────────────

    /**
     * Politique de navigation commune : schemes, NyxGuard, pages internes,
     * Version ordinateur par site. Les sous-classes réagissent aux
     * événements de page (barre, historique, capture).
     */
    open class Client(
        protected val setup: WebViewSetup,
        protected val tab: BrowserTab,
        private val assetLoader: WebViewAssetLoader?,
    ) : WebViewClient() {

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val uri = request.url
            return when (uri.scheme?.lowercase()) {
                "http", "https" -> request.isForMainFrame &&
                    (setup.guardNavigation(tab, view, request) || onMainFrameNavigation(view, request))
                "intent", "market", "tel", "mailto" -> {
                    // Sous-cadres (iframes de pub) : jamais.
                    if (request.isForMainFrame || request.hasGesture()) {
                        setup.launchExternal(tab, view, uri.toString(), request.hasGesture())
                    } else {
                        NyxGuardAndroid.count(tab)
                    }
                    true
                }
                // Jamais depuis une page : système de fichiers, content providers, JS.
                "file", "content", "javascript" -> true
                // about:blank, blob:, data: dans les iframes — laissés au moteur.
                else -> request.isForMainFrame
            }
        }

        /** Navigation principale http(s) ; `true` = prise en charge ici. */
        protected open fun onMainFrameNavigation(view: WebView, request: WebResourceRequest): Boolean =
            setup.followSiteMode(tab, view, request)

        /** Lecteur Nyx : relever les flux vidéo de cet onglet (onglets du navigateur). */
        protected open val watchStreams: Boolean get() = false

        /**
         * Lecteur Nyx : la liste de flux de l'onglet a changé. Appelé sur un
         * fil RÉSEAU : rien d'autre à faire ici que poster au thread UI.
         */
        protected open fun onStreamsChanged() = Unit

        /** Thread réseau : aucun appel aux méthodes de WebView ici. */
        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
            val uri = request.url
            // Page NyxGuard « redirection bloquée » : servie par l'app.
            if (NyxGuardAndroid.isInterstitialRequest(uri)) {
                return if (request.isForMainFrame) NyxGuardAndroid.interstitialResponse() else NewTabPage.notFound()
            }
            // Polices WuOS : la page Nouvel onglet seulement (aucun site ne
            // peut sonder leur présence).
            if (NewTabPage.isFont(uri) && !NewTabPage.isNewTab(tab.pageUrl)) return NewTabPage.notFound()
            if (assetLoader != null && NewTabPage.isAppAssets(uri)) {
                return assetLoader.shouldInterceptRequest(uri) ?: NewTabPage.notFound()
            }
            // Économie de données : images refusées tant qu'elles ne sont pas touchées.
            DataSaver.intercept(tab, request)?.let { return it }
            if (request.isForMainFrame) {
                NyxGuardAndroid.resetPage(tab)
                tab.seenStream = null
                tab.flux.reset()
                // Pays bloqué / dark web : jamais, même par l'historique ou
                // une session restaurée (aucune entrée, aucune sortie).
                if (NyxCore.loaded && NyxCore.guardHardBlock(uri.toString()).orEmpty().isNotEmpty()) {
                    NyxGuardAndroid.count(tab)
                    return blockedResponse()
                }
                return null
            }
            val scheme = uri.scheme?.lowercase()
            if (scheme != "http" && scheme != "https") return null
            val headers = request.requestHeaders
            val accept = headers["Accept"] ?: headers["accept"] ?: ""
            val dest = headers["Sec-Fetch-Dest"] ?: headers["sec-fetch-dest"] ?: ""
            // Source = page de premier niveau de l'onglet (tiers / premier,
            // « Autoriser ce site ») : la WebView ne donne pas le cadre.
            val decision = NyxCore.safeBlockResponse(uri.toString(), tab.pageUrl, accept, dest) ?: run {
                // Requête gardée : peut-être le flux vidéo de la page (WuCiné,
                // Lecteur Nyx). Comparaisons de chaînes seulement, ici.
                WuCine.observe(tab, uri)
                if (watchStreams && LecteurNyx.observe(tab, request)) onStreamsChanged()
                return null
            }
            NyxGuardAndroid.count(tab)
            return if (decision.isEmpty()) blockedResponse() else NyxGuardAndroid.redirectResponse(decision) ?: blockedResponse()
        }

        /** Page affichée : une tentative https en cours a réussi. */
        override fun onPageCommitVisible(view: WebView, url: String?) {
            setup.onPageLoaded(tab, url)
        }

        /** HTTPS d'abord : échec de connexion / délai sur la tentative https. */
        override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
            if (request.isForMainFrame) {
                NyxLog.i(NyxLog.RESEAU, "Échec de navigation (code ${error.errorCode}) vers ${NyxLog.host(request.url.toString(), tab.isPrivate)}")
            }
            if (request.isForMainFrame && error.errorCode in HTTPS_FAILURES) {
                if (setup.onHttpsFailed(tab, view, request.url.toString())) return
            }
            super.onReceivedError(view, request, error)
        }

        /** Certificat invalide : toujours refusé ; sur une tentative https, repli proposé. */
        override fun onReceivedSslError(view: WebView, handler: SslErrorHandler, error: SslError) {
            handler.cancel()
            NyxLog.w(NyxLog.RESEAU, "Certificat refusé (erreur ${error.primaryError}) pour ${NyxLog.host(error.url, tab.isPrivate)}")
            setup.onHttpsFailed(tab, view, error.url.orEmpty())
        }

        /** Le renderer est mort : la WebView est inutilisable. */
        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            val why = if (detail.didCrash()) "plantage" else "arrêté par Android (mémoire)"
            val kind = if (tab.isPrivate) " (onglet privé)" else ""
            NyxLog.e(NyxLog.WEBVIEW, "Processus de rendu disparu : $why, priorité ${detail.rendererPriorityAtExit()}$kind")
            view.post { onRendererGone() }
            return true
        }

        protected open fun onRendererGone() = Unit
    }

    /** Plein écran, permissions, fichiers, console : communs à toutes les WebView. */
    open class Chrome(
        protected val setup: WebViewSetup,
        protected val tab: BrowserTab,
    ) : WebChromeClient() {

        override fun onCreateWindow(
            view: WebView,
            isDialog: Boolean,
            isUserGesture: Boolean,
            resultMsg: Message,
        ): Boolean = setup.onCreateWindow(tab, isUserGesture, resultMsg)

        override fun onJsAlert(view: WebView, url: String?, message: String?, result: JsResult): Boolean =
            setup.onJsDialog(tab, DIALOG_ALERT, url, result)

        override fun onJsConfirm(view: WebView, url: String?, message: String?, result: JsResult): Boolean =
            setup.onJsDialog(tab, DIALOG_CONFIRM, url, result)

        override fun onJsPrompt(
            view: WebView,
            url: String?,
            message: String?,
            defaultValue: String?,
            result: JsPromptResult,
        ): Boolean = setup.onJsDialog(tab, DIALOG_PROMPT, url, result)

        override fun onJsBeforeUnload(view: WebView, url: String?, message: String?, result: JsResult): Boolean =
            setup.onJsDialog(tab, DIALOG_UNLOAD, url, result)

        override fun onShowCustomView(view: View, callback: WebChromeClient.CustomViewCallback) {
            setup.enterFullscreen(tab, view, callback)
        }

        override fun onHideCustomView() {
            if (setup.customViewTab === tab) setup.exitFullscreen(notifyPage = false)
        }

        override fun onPermissionRequest(request: PermissionRequest) {
            setup.onPagePermissionRequest(tab, request)
        }

        override fun onPermissionRequestCanceled(request: PermissionRequest) {
            setup.cancelPagePermission(tab, request)
        }

        override fun onGeolocationPermissionsShowPrompt(
            origin: String?,
            callback: GeolocationPermissions.Callback?,
        ) {
            if (origin == null || callback == null) return
            setup.onGeolocationPrompt(tab, origin, callback)
        }

        override fun onGeolocationPermissionsHidePrompt() {
            setup.onGeolocationHidden(tab)
        }

        override fun onShowFileChooser(
            webView: WebView,
            filePathCallback: ValueCallback<Array<Uri>>,
            fileChooserParams: WebChromeClient.FileChooserParams,
        ): Boolean = setup.showFileChooser(tab, filePathCallback, fileChooserParams)

        /** Gardé pour « Console (lecture seule) » ; rien dans logcat. */
        override fun onConsoleMessage(consoleMessage: ConsoleMessage): Boolean {
            tab.console.add(consoleMessage)
            return true
        }
    }

    companion object {
        private const val TAG = "NyxWebView"

        /** Délai maximal pour lire l'URL d'une nouvelle fenêtre. */
        private const val POPUP_RESOLVE_MS = 4000L

        /** Fenêtre « tab-under » après une tentative de popup. */
        private const val TAB_UNDER_MS = 1500L

        /** Dialogues comptés sur cette fenêtre glissante (boucles). */
        private const val DIALOG_WINDOW_MS = 10_000L
        private const val MAX_DIALOG_TIMES = 8

        private const val DIALOG_ALERT = "alert"
        private const val DIALOG_CONFIRM = "confirm"
        private const val DIALOG_PROMPT = "prompt"
        private const val DIALOG_UNLOAD = "beforeunload"
        private const val EXTRA_FALLBACK = "browser_fallback_url"

        /** Erreurs d'une tentative https qui justifient le repli http proposé. */
        private val HTTPS_FAILURES = setOf(
            WebViewClient.ERROR_CONNECT,
            WebViewClient.ERROR_TIMEOUT,
            WebViewClient.ERROR_FAILED_SSL_HANDSHAKE,
            WebViewClient.ERROR_IO,
            WebViewClient.ERROR_UNKNOWN,
        )

        fun blockedResponse(): WebResourceResponse =
            WebResourceResponse(
                "text/plain", "utf-8", 403, "Blocked by NyxGuard",
                emptyMap(), ByteArrayInputStream(ByteArray(0)),
            )
    }
}
