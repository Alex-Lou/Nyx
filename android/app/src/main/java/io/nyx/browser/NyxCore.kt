package io.nyx.browser

import android.util.Log

/**
 * Pont vers `nyx-core` (crate Rust `nyx-ffi`, `libnyx_ffi.so`).
 *
 * Les méthodes natives sont thread-safe côté Rust (état global `OnceLock`) :
 * [shouldBlock] est appelé depuis les threads réseau de la WebView.
 * Les façades `safe*` dégradent proprement si la bibliothèque n'a pas pu
 * être chargée (ABI absente) au lieu de faire planter l'app.
 */
object NyxCore {
    private const val TAG = "NyxCore"

    val loaded: Boolean = try {
        System.loadLibrary("nyx_ffi")
        true
    } catch (e: UnsatisfiedLinkError) {
        Log.e(TAG, "libnyx_ffi.so introuvable", e)
        false
    }

    @JvmStatic external fun initFilters(gzLists: Array<ByteArray>): Boolean
    @JvmStatic external fun filtersReady(): Boolean
    @JvmStatic external fun shouldBlock(url: String, sourceUrl: String, resourceType: String): Boolean
    @JvmStatic external fun resourceType(url: String, accept: String): String?
    @JvmStatic external fun resourceTypeFull(url: String, accept: String, secFetchDest: String): String?

    // NyxGuard (crate nyx-ffi, guard_api) — cf. [NyxGuardAndroid].
    /** `null` = laisser passer, `""` = bloquer, `data:…` = réponse neutre. */
    @JvmStatic external fun blockResponse(url: String, sourceUrl: String, resourceType: String, topUrl: String): String?
    /** `kinds[i]` : 0 pubs, 1 malveillance, 2 hameçonnage. */
    @JvmStatic external fun guardBuild(lists: Array<ByteArray>, kinds: IntArray, cachePath: String): String?
    @JvmStatic external fun guardLoadCache(path: String): Boolean
    @JvmStatic external fun guardSetAllowlist(hosts: String)
    @JvmStatic external fun guardSiteHost(url: String): String?
    @JvmStatic external fun guardIsAllowlisted(pageUrl: String): Boolean
    @JvmStatic external fun guardCheckPopup(url: String, opener: String): Boolean
    /** Nouvelle fenêtre après un geste : `true` = l'ouvrir (même site, ou lien touché vers ce site). */
    @JvmStatic external fun guardPopupAllowed(url: String, opener: String, anchor: String): Boolean
    /** `""`, `"ads"` ou `"malware"`. */
    @JvmStatic external fun guardCheckNavigation(url: String, from: String, gesture: Boolean): String?
    @JvmStatic external fun guardCheckTyped(url: String): String?
    /** Navigation qui suit de près une tentative de popup : `true` = tab-under, annuler. */
    @JvmStatic external fun guardTabUnder(url: String, from: String, anchor: String, popup: String): Boolean
    /** Dialogue JS (`alert`, `confirm`, `prompt`, `beforeunload`) : `true` = le montrer. */
    @JvmStatic external fun guardDialogAllowed(kind: String, frameUrl: String, topUrl: String, shown: Int): Boolean
    /** WebSocket ouvert par un cadre : `true` = le fermer. */
    @JvmStatic external fun guardWebSocketBlocked(url: String, frameUrl: String, topUrl: String): Boolean
    /** Requête d'un service worker : `null` = laisser passer, `""` = bloquer, `data:…` = réponse neutre. */
    @JvmStatic external fun guardWorkerResponse(url: String, referer: String, accept: String, secFetchDest: String): String?
    @JvmStatic external fun guardCosmetic(frameUrl: String, topUrl: String): String?
    @JvmStatic external fun guardScriptlets(url: String): String?
    @JvmStatic external fun guardGenericCss(frameUrl: String, topUrl: String, message: String): String?

    // Pack « sûreté & défense » (crate nyx-ffi, jni_exports/secu.rs).
    /** `"tld"` (pays bloqué), `"darkweb"` ou `""` : interdit sans recours. */
    @JvmStatic external fun guardHardBlock(url: String): String?
    /** Détails d'une alerte (JSON : host, ascii, unicode, marks, why, country…). */
    @JvmStatic external fun guardAlertJson(url: String, kind: String): String?
    /** Message d'une alerte par-dessus la page (français). */
    @JvmStatic external fun guardAlertText(url: String, kind: String): String?
    /** Paramètres de la page d'alerte pleine page (`k`, `u`, `i`). */
    @JvmStatic external fun guardInterstitialQuery(url: String, kind: String): String?
    /** `https://…` à tenter d'abord, ou `""`. */
    @JvmStatic external fun guardHttpsUpgrade(url: String): String?
    /** « Continuer en HTTP » pour cet hôte (session) ; rend `""`. */
    @JvmStatic external fun guardHttpsAllow(url: String): String?
    /** `"block"`, alerte JSON (exécutable / script) ou `""`. */
    @JvmStatic external fun guardDownloadAlert(name: String, mime: String, url: String, page: String, typed: String): String?
    /** Script anti-empreinte (graine de session, sites autorisés). */
    @JvmStatic external fun guardFpScript(): String?
    /** Pays bloqués : un domaine par ligne ; rend `""`. */
    @JvmStatic external fun guardSetBlockedTlds(text: String): String?
    @JvmStatic external fun guardDefaultBlockedTlds(): String?
    /** Coche / décoche un domaine ; rend la liste à enregistrer. */
    @JvmStatic external fun guardSetBlockedTld(tld: String, on: Boolean): String?
    /** Régions → pays → domaines cochés (JSON). */
    @JvmStatic external fun guardCountries(): String?
    /** Listes téléchargées, catalogue partagé avec Windows (JSON : id, urls, kind, strict). */
    @JvmStatic external fun guardListCatalog(): String?

    @JvmStatic external fun resolveInput(text: String): String?
    @JvmStatic external fun isNavigable(url: String): Boolean
    @JvmStatic external fun renderPage(template: String): String?
    /** « Suivre WuOS » : couleurs dans l'ordre de [WuPalette.colors]. */
    @JvmStatic external fun renderPageWu(
        template: String,
        colors: IntArray,
        light: Boolean,
        fontText: String,
        fontDigits: String,
    ): String?
    @JvmStatic external fun sanitizeFilename(name: String): String?

    // Applis web (PWA), code source, Version ordinateur (crate nyx-ffi, webapp_api).
    @JvmStatic external fun canInstallWebApp(url: String): Boolean
    @JvmStatic external fun webAppFromManifest(
        manifest: String,
        manifestUrl: String,
        pageUrl: String,
        title: String,
        pageIcon: String,
    ): String?
    @JvmStatic external fun webAppFromPage(pageUrl: String, title: String, pageIcon: String): String?
    @JvmStatic external fun webAppInScope(scope: String, url: String): Boolean
    @JvmStatic external fun iconKind(bytes: ByteArray): String?
    @JvmStatic external fun desktopUserAgent(mobileUa: String): String?
    @JvmStatic external fun highlightHtml(source: String): IntArray?

    /** Barre d'adresse → URL ; `""` si l'entrée est refusée. */
    fun safeResolveInput(text: String): String {
        if (loaded) return resolveInput(text) ?: ""
        val t = text.trim()
        if (t.isEmpty()) return ""
        if (t.startsWith("https://") || t.startsWith("http://")) return t
        return "https://duckduckgo.com/?q=" + android.net.Uri.encode(t) + "&kak=-1&kax=-1&kaq=-1&kap=-1&kao=-1&kau=-1"
    }

    /** Décision de blocage d'une sous-ressource (jamais le document principal). */
    fun safeShouldBlock(url: String, sourceUrl: String, accept: String): Boolean {
        if (!loaded) return false
        val type = resourceType(url, accept) ?: "other"
        return shouldBlock(url, sourceUrl, type)
    }

    /**
     * Sous-ressource : `null` = laisser passer, `""` = bloquer, `data:…` =
     * réponse neutre. [topUrl] : page de premier niveau de l'onglet (source
     * des décisions tiers/premier et de « Autoriser ce site »).
     */
    fun safeBlockResponse(url: String, topUrl: String, accept: String, secFetchDest: String): String? {
        if (!loaded) return null
        val type = resourceTypeFull(url, accept, secFetchDest) ?: "other"
        return blockResponse(url, topUrl, type, topUrl)
    }

    /**
     * Nom de fichier sûr (sanitizer `download_policy` de nyx-core). Sans la
     * lib : repli minimal — dernière composante, sans contrôles ni `..`.
     */
    fun safeSanitizeFilename(name: String): String {
        if (loaded) return sanitizeFilename(name)?.takeIf { it.isNotEmpty() } ?: "download"
        val last = name.substringAfterLast('/').substringAfterLast('\\')
            .filter { !it.isISOControl() && it.code !in 0x202A..0x202E && it.code !in 0x2066..0x2069 }
            .trim().trimEnd('.', ' ')
        return if (last.isEmpty() || last == "..") "download" else last.take(200)
    }

    /** Page installable comme appli (https, ou http en réseau local) ? */
    fun safeCanInstall(url: String): Boolean = loaded && canInstallWebApp(url)

    /** Portée d'une appli installée ; sans la lib : même préfixe exact. */
    fun safeInScope(scope: String, url: String): Boolean =
        if (loaded) webAppInScope(scope, url) else url.startsWith(scope)

    /** UA « ordinateur » dérivé de l'UA mobile de la WebView. */
    fun safeDesktopUserAgent(mobileUa: String): String {
        if (loaded) desktopUserAgent(mobileUa)?.takeIf { it.isNotEmpty() }?.let { return it }
        return mobileUa.replace(Regex("\\(Linux; Android[^)]*\\)"), "(X11; Linux x86_64)").replace(" Mobile", "")
    }

    /** Spans de coloration `[début, fin, type]*` (vide sans la lib). */
    fun safeHighlight(source: String): IntArray =
        if (loaded) highlightHtml(source) ?: IntArray(0) else IntArray(0)

    /**
     * Recherche des Paramètres (`nyx_core::reglages`) : JSON des résultats.
     * [logins] : `[{id, domain, username}]` du coffre ouvert, `""` s'il est
     * verrouillé. `""` sans la bibliothèque.
     */
    @JvmStatic external fun settingsSearch(query: String, logins: String): String?

    fun safeSettingsSearch(query: String, logins: String): String =
        if (loaded) settingsSearch(query, logins).orEmpty() else ""

    fun safeRenderPage(template: String): String =
        if (loaded) renderPage(template) ?: template else template

    /** Jetons depuis la palette WuOS (`nyx_core::theme::render_tokens`). */
    fun safeRenderPageWu(template: String, palette: WuPalette, fontText: String, fontDigits: String): String {
        if (!loaded) return template
        return renderPageWu(template, palette.colors(), palette.light, fontText, fontDigits)
            ?: safeRenderPage(template)
    }
}
