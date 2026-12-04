package io.nyx.browser

/**
 * Onglets normaux fermés récemment (« Fermé récemment », ⋮ › « Rouvrir
 * l'onglet fermé ») : [MAX] au plus, le plus récent d'abord, enregistrés
 * avec la session d'onglets ([TabSession], chiffrée). Jamais un onglet
 * privé, jamais une page Nouvel onglet ou une page d'alerte NyxGuard.
 * Thread UI.
 */
class ClosedTabs {

    private val entries = ArrayDeque<TabSession.Saved>()

    val isEmpty: Boolean get() = entries.isEmpty()

    /** Le plus récent d'abord. */
    fun list(): List<TabSession.Saved> = entries.toList()

    fun latest(): TabSession.Saved? = entries.firstOrNull()

    /** Onglet fermé : retenu s'il montrait une vraie page (même adresse : remontée en tête). */
    fun push(tab: BrowserTab) {
        if (tab.isPrivate) return
        val saved = TabSession.entry(tab.pageUrl, tab.title, false)?.takeIf { it.url.isNotEmpty() } ?: return
        entries.removeAll { it.url == saved.url }
        entries.addFirst(saved)
        while (entries.size > MAX) entries.removeLast()
    }

    /** Retire [entry] (rouvert). */
    fun remove(entry: TabSession.Saved) {
        entries.remove(entry)
    }

    /** Relu depuis la session (le plus récent d'abord), après ceux fermés entre-temps. */
    fun restore(saved: List<TabSession.Saved>) {
        val fresh = entries.toList()
        entries.clear()
        for (s in fresh + saved) {
            if (entries.size >= MAX) break
            if (entries.none { it.url == s.url }) entries.addLast(s)
        }
    }

    companion object {
        const val MAX = 10
    }
}
