package io.nyx.browser

import android.os.Handler
import android.os.Looper
import android.util.Log
import android.webkit.CookieManager
import android.webkit.WebView
import androidx.webkit.ProfileStore
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature

/**
 * « Navigation privée » : les onglets privés vivent dans un profil WebView
 * à part ([PROFILE], API multi-profil d'androidx.webkit) — cookies,
 * stockage des sites, cache HTTP, service workers et autorisations
 * séparés de ceux des onglets normaux et des applis web.
 *
 * Effacement : à la fermeture du dernier onglet privé ([wipe] : cookies et
 * stockage vidés tout de suite, puis profil supprimé du disque dès que plus
 * aucune WebView ne s'en sert) et au premier usage de chaque nouveau
 * processus ([purgeLeftovers] : restes d'une session tuée par Android).
 *
 * Sans `MULTI_PROFILE` (Android System WebView trop ancienne), pas de
 * navigation privée du tout : jamais de faux mode privé sur le magasin de
 * cookies commun. Thread UI uniquement.
 */
object PrivateMode {
    private const val TAG = "NyxPrivate"

    /** Nom du profil WebView des onglets privés. */
    const val PROFILE = "nyx-private"

    /** Suppression refusée (WebView pas encore libérée) : nouvel essai. */
    private const val DELETE_ATTEMPTS = 5
    private const val DELETE_RETRY_MS = 1000L

    private val main = Handler(Looper.getMainLooper())

    /** `MULTI_PROFILE` lu une fois par processus. */
    private var support: Boolean? = null

    /** Restes d'un processus précédent déjà supprimés (une fois par processus). */
    private var purged = false

    /** Suppression du profil programmée (annulée si un onglet privé rouvre). */
    private var pendingDelete: Runnable? = null

    /** La WebView du téléphone sait-elle séparer les profils ? */
    fun isSupported(): Boolean =
        support ?: WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE).also { support = it }

    /**
     * Range [webView] dans le profil privé ; à appeler JUSTE après sa
     * construction (avant tout réglage ou chargement). `false` : la WebView
     * n'est pas privée et ne doit pas servir d'onglet privé.
     */
    fun attach(webView: WebView): Boolean {
        if (!isSupported()) return false
        cancelDelete()
        return try {
            purgeLeftovers()
            val store = ProfileStore.getInstance()
            store.getOrCreateProfile(PROFILE)
            WebViewCompat.setProfile(webView, PROFILE)
            // NyxGuard : les service workers de ce profil sont filtrés aussi.
            NyxGuardAndroid.watchServiceWorkers(WebViewCompat.getProfile(webView).serviceWorkerController)
            NyxLog.i(NyxLog.PRIVE, "Onglet privé : profil WebView « $PROFILE » prêt")
            true
        } catch (e: IllegalStateException) {
            Log.w(TAG, "Profil privé refusé", e)
            NyxLog.w(NyxLog.PRIVE, "Profil privé refusé : ${e.javaClass.simpleName}")
            false
        } catch (e: IllegalArgumentException) {
            Log.w(TAG, "Profil privé refusé", e)
            NyxLog.w(NyxLog.PRIVE, "Profil privé refusé : ${e.javaClass.simpleName}")
            false
        }
    }

    /** Cookies du profil de [webView] (onglet privé : ceux du profil privé). */
    fun cookieManager(webView: WebView): CookieManager = WebViewCompat.getProfile(webView).cookieManager

    /**
     * Restes d'une session privée précédente (Nyx tué avec des onglets
     * privés ouverts) : supprimés une fois par processus, avant le premier
     * onglet privé ou peu après le lancement. Sans effet si rien ne traîne.
     */
    fun purgeLeftovers() {
        if (purged || !isSupported()) return
        purged = true
        tryDelete()
    }

    /**
     * Dernier onglet privé fermé (ses WebView déjà détruites) : cookies et
     * stockage vidés aussitôt, puis profil supprimé (cache compris) dès que
     * la WebView le libère.
     */
    fun wipe() {
        if (!isSupported()) return
        try {
            ProfileStore.getInstance().getProfile(PROFILE)?.let { profile ->
                profile.cookieManager.removeAllCookies(null)
                profile.webStorage.deleteAllData()
            }
        } catch (e: IllegalStateException) {
            // Profil déjà supprimé : rien à vider.
        }
        // Version ordinateur choisie pendant la session : oubliée aussi.
        DesktopMode.forgetPrivate()
        scheduleDelete(DELETE_ATTEMPTS, 0L)
    }

    private fun scheduleDelete(attempts: Int, delayMs: Long) {
        cancelDelete()
        val task = object : Runnable {
            override fun run() {
                pendingDelete = null
                if (!tryDelete() && attempts > 1) scheduleDelete(attempts - 1, DELETE_RETRY_MS)
            }
        }
        pendingDelete = task
        main.postDelayed(task, delayMs)
    }

    private fun cancelDelete() {
        pendingDelete?.let { main.removeCallbacks(it) }
        pendingDelete = null
    }

    /** `false` : profil encore utilisé par une WebView, à retenter. */
    private fun tryDelete(): Boolean = try {
        val store = ProfileStore.getInstance()
        if (PROFILE in store.allProfileNames) store.deleteProfile(PROFILE)
        true
    } catch (e: IllegalStateException) {
        Log.i(TAG, "Profil privé encore utilisé, suppression différée")
        false
    }
}
