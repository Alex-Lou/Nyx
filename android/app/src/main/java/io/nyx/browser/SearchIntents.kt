package io.nyx.browser

import android.app.SearchManager
import android.content.Intent

/**
 * Recherche lancée de l'extérieur (carte WuOS, widget, autre appli) —
 * contrat `docs/wuos-contrat.md`, v1.1 (proposition) :
 *
 * * [ACTION_SEARCH] (`io.nyx.browser.action.SEARCH`), public : [EXTRA_QUERY]
 *   facultatif (texte ou adresse) ; vide → la barre d'adresse prend le
 *   focus. [EXTRA_VOICE] = vrai → saisie vocale ; [EXTRA_QR] = vrai → scan
 *   d'un QR code (widget) ;
 * * `android.intent.action.WEB_SEARCH` (`SearchManager.QUERY`), en repli.
 *
 * Le texte reçu passe TOUJOURS par la résolution de la barre d'adresse
 * puis NyxGuard, comme s'il avait été tapé : rien n'est chargé tel quel.
 */
object SearchIntents {
    const val ACTION_SEARCH = "io.nyx.browser.action.SEARCH"
    const val EXTRA_QUERY = "io.nyx.browser.extra.QUERY"
    const val EXTRA_VOICE = "io.nyx.browser.extra.VOICE"
    const val EXTRA_QR = "io.nyx.browser.extra.QR"

    /** Texte reçu borné (une adresse ou une recherche, pas un document). */
    private const val MAX_QUERY = 2048

    /** Demande reçue : texte (vide = barre d'adresse), ou voix, ou QR. */
    data class Request(val query: String, val voice: Boolean, val qr: Boolean)

    fun parse(intent: Intent?): Request? {
        val action = intent?.action ?: return null
        if (action != ACTION_SEARCH && action != Intent.ACTION_WEB_SEARCH) return null
        return try {
            val raw = intent.getStringExtra(EXTRA_QUERY) ?: intent.getStringExtra(SearchManager.QUERY)
            val voice = action == ACTION_SEARCH && intent.getBooleanExtra(EXTRA_VOICE, false)
            val qr = action == ACTION_SEARCH && intent.getBooleanExtra(EXTRA_QR, false)
            Request(raw.orEmpty().trim().take(MAX_QUERY), voice, qr)
        } catch (e: RuntimeException) {
            // Extras illisibles (Parcelable inconnu…) : comme une demande vide.
            Request("", voice = false, qr = false)
        }
    }

}
