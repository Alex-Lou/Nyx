package io.nyx.browser

import android.app.Dialog
import android.webkit.ConsoleMessage
import android.webkit.GeolocationPermissions
import android.webkit.PermissionRequest
import android.webkit.WebView
import androidx.webkit.ScriptHandler
import java.util.concurrent.atomic.AtomicInteger

/**
 * Un onglet = une WebView + l'état affiché dans la barre et le sélecteur.
 *
 * Onglet restauré ([TabSession]) : « en sommeil », sans WebView, jusqu'à
 * son premier affichage ([wake]) — seuls [pageUrl], [title] et [desktop]
 * sont connus. Hors [MainActivity], un onglet a toujours sa WebView.
 *
 * [isPrivate] : onglet de navigation privée ([PrivateMode]) — profil WebView
 * à part, ni historique ni mots de passe, jamais enregistré ni restauré.
 */
class BrowserTab(webView: WebView? = null, val isPrivate: Boolean = false) {

    /** WebView de l'onglet, `null` tant qu'il est en sommeil. */
    var webViewOrNull: WebView? = webView
        private set

    /** WebView de l'onglet ; à n'appeler que sur un onglet réveillé. */
    val webView: WebView
        get() = checkNotNull(webViewOrNull) { "Onglet en sommeil" }

    val isDormant: Boolean get() = webViewOrNull == null

    /** Premier affichage d'un onglet en sommeil : sa WebView, une seule fois. */
    fun wake(view: WebView) {
        check(webViewOrNull == null) { "Onglet déjà réveillé" }
        webViewOrNull = view
    }

    /**
     * URL du document principal, lue depuis les threads réseau
     * (`shouldInterceptRequest`) — les méthodes de WebView, elles, ne sont
     * appelables que sur le thread UI.
     */
    @Volatile var pageUrl: String = ""

    /**
     * Adresse d'un fichier dont le téléchargement vient d'être lancé
     * depuis cet onglet : montrée dans la barre d'adresse (copiable,
     * modifiable) jusqu'à la prochaine navigation.
     */
    var addressOverride: String? = null

    /** Onglet d'où ce lien a été ouvert : Retour y ramène quand celui-ci se ferme. */
    var opener: java.lang.ref.WeakReference<BrowserTab>? = null

    /** Flux vidéo vu par la page (manifeste HLS/DASH ou .mp4), cf. [WuCine]. */
    @Volatile var seenStream: String? = null

    /**
     * Lecteur Nyx : flux vidéo vus depuis le dernier document principal
     * (8 au plus, fils réseau + thread UI, cf. [FluxList]). Toujours vide
     * dans un onglet privé.
     */
    val flux = FluxList()
    var title: String = ""
    var progress: Int = 100

    /** Ouvert par un lien d'une autre appli : le retour, à sa première page, y ramène. */
    var fromApp: Boolean = false

    /** Dernière URL inscrite à l'historique par cet onglet (pas de doublon consécutif). */
    var lastRecorded: String = ""

    /** UA « ordinateur » actuellement appliqué à la WebView (cf. [DesktopMode]). */
    var desktop: Boolean = false

    /** Console de la page (lecture seule, cf. [ConsoleLog]). */
    val console = ConsoleLog()

    /** NyxGuard : éléments bloqués sur la page courante (threads réseau). */
    val blocked = AtomicInteger()

    /**
     * NyxGuard : instants (`SystemClock.uptimeMillis`) des derniers dialogues
     * JS montrés (alertes / confirmations / saisies), au plus 8, thread UI —
     * une boucle de dialogues est tarie, une confirmation de temps en temps
     * jamais. « Quitter la page ? » : compté par document principal.
     */
    val dialogTimes = ArrayDeque<Long>()
    val unloadDialogs = AtomicInteger()

    /**
     * NyxGuard : dernière fenêtre ouverte sur un geste (horloge
     * `SystemClock.uptimeMillis`, thread UI). Fenêtre vers ce site-ci et
     * onglet qui part ailleurs juste après = « tab-under ».
     */
    var lastPopupAt: Long = 0L

    /** Cible de cette fenêtre, une fois lue (`""` sinon). */
    var lastPopupTarget: String = ""

    /** Cible encore en cours de lecture (WebView temporaire). */
    var popupPending: Boolean = false

    /**
     * Navigation retenue le temps de lire cette cible : rejouée, ou
     * annulée si c'est un tab-under. Avec le lien touché à cet instant.
     */
    var heldNav: String? = null
    var heldAnchor: String = ""

    /** NyxGuard : hôte accepté via « Continuer quand même » (thread UI). */
    var guardBypassHost: String? = null

    /** NyxGuard : scriptlets amorcés en début de document pour cette origine. */
    var primeHandler: ScriptHandler? = null
    var primedOrigin: String? = null

    /** Anti-empreinte (`fp.js`) enregistré sur cette WebView. */
    var fpHandler: ScriptHandler? = null

    /**
     * Dernière adresse tapée ou ouverte depuis les favoris / l'historique
     * dans cet onglet (`""` sinon) : un téléchargement de ce site est « de
     * confiance » (alerte simple au lieu de l'alerte forte).
     */
    var typedUrl: String = ""

    /**
     * HTTPS d'abord : tentative `https://` en cours ([httpsTarget]) à la
     * place de [httpsFallback] (`http://`). Échec (connexion, certificat,
     * délai) → page « Ce site ne propose pas de connexion chiffrée ».
     */
    var httpsTarget: String? = null
    var httpsFallback: String? = null

    /**
     * Demandes de la page en attente de réponse (dialogue ou permission
     * Android). Toujours soldées — accord ou refus — puis oubliées, au plus
     * tard à la fermeture de l'onglet.
     */
    var permissionRequest: PermissionRequest? = null
    var geoCallback: GeolocationPermissions.Callback? = null
    var geoOrigin: String? = null
    var prompt: Dialog? = null
}

/**
 * Messages de console d'un onglet (`WebChromeClient.onConsoleMessage`) :
 * anneau de [CAPACITY] entrées, messages tronqués à [MAX_MESSAGE]
 * caractères. Lecture seule — aucune évaluation de code. Thread UI.
 */
class ConsoleLog {
    enum class Level { ERROR, WARNING, INFO, DEBUG }

    data class Entry(val level: Level, val message: String, val source: String, val time: Long)

    private val entries = ArrayDeque<Entry>()

    fun add(message: ConsoleMessage) {
        val level = when (message.messageLevel()) {
            ConsoleMessage.MessageLevel.ERROR -> Level.ERROR
            ConsoleMessage.MessageLevel.WARNING -> Level.WARNING
            ConsoleMessage.MessageLevel.DEBUG -> Level.DEBUG
            else -> Level.INFO // LOG, TIP
        }
        val text = message.message().orEmpty()
        val sourceId = message.sourceId().orEmpty().let { if (it.length > 300) it.take(300) + "…" else it }
        add(
            Entry(
                level,
                if (text.length > MAX_MESSAGE) text.take(MAX_MESSAGE) + "…" else text,
                if (sourceId.isEmpty()) "" else "$sourceId:${message.lineNumber()}",
                System.currentTimeMillis(),
            ),
        )
    }

    fun add(entry: Entry) {
        while (entries.size >= CAPACITY) entries.removeFirst()
        entries.addLast(entry)
    }

    fun snapshot(): List<Entry> = entries.toList()

    fun clear() = entries.clear()

    companion object {
        const val CAPACITY = 500
        const val MAX_MESSAGE = 4096
    }
}
