package io.nyx.browser

import android.content.Context
import java.util.concurrent.CopyOnWriteArraySet

/**
 * Réglages de confort à une main (préférences locales, jamais
 * synchronisées) : position de la barre d'adresse, barre repliée en
 * lisant, gestes, affichage des raccourcis sur la page Nouvel onglet.
 *
 * Défauts : barre en haut (comme avant), repli en lisant et gestes actifs,
 * raccourcis en bande discrète sous la recherche, panneau complet quand la
 * recherche a le focus (le fond animé reste dégagé).
 *
 * Les écrans s'abonnent ([addListener] / [removeListener], thread UI) et
 * se remettent en forme à chaque changement.
 */
object ComfortPrefs {
    private const val PREFS = "nyx_confort"
    private const val KEY_BOTTOM_BAR = "bottom_bar"
    private const val KEY_HIDE_ON_SCROLL = "hide_on_scroll"
    private const val KEY_PULL_REFRESH = "pull_refresh"
    private const val KEY_SWIPE_TABS = "swipe_tabs"
    private const val KEY_SHORTCUTS_MODE = "shortcuts_mode"

    /** Raccourcis de l'accueil : masqués. */
    const val MODE_OFF = "off"

    /** Panneau de verre seulement, quand la recherche a le focus ou est touchée. */
    const val MODE_FOCUS = "focus"

    /**
     * Défaut : bande de verre discrète sous la recherche (s'efface quand on
     * touche l'animation) + panneau complet quand la recherche a le focus.
     */
    const val MODE_DISCRET = "discret"

    private val MODES = setOf(MODE_OFF, MODE_FOCUS, MODE_DISCRET)

    private val listeners = CopyOnWriteArraySet<() -> Unit>()

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun addListener(l: () -> Unit) { listeners.add(l) }

    fun removeListener(l: () -> Unit) { listeners.remove(l) }

    private fun set(context: Context, key: String, on: Boolean) {
        val p = prefs(context)
        if (p.contains(key) && p.getBoolean(key, !on) == on) return
        p.edit().putBoolean(key, on).apply()
        for (l in listeners) l()
    }

    /** « Barre d'adresse en bas » : coupé par défaut. */
    fun bottomBar(context: Context): Boolean = prefs(context).getBoolean(KEY_BOTTOM_BAR, false)

    fun setBottomBar(context: Context, on: Boolean) = set(context, KEY_BOTTOM_BAR, on)

    /** « Masquer la barre en lisant » : actif par défaut. */
    fun hideOnScroll(context: Context): Boolean = prefs(context).getBoolean(KEY_HIDE_ON_SCROLL, true)

    fun setHideOnScroll(context: Context, on: Boolean) = set(context, KEY_HIDE_ON_SCROLL, on)

    /** Gestes › « Tirer pour actualiser » : actif par défaut. */
    fun pullToRefresh(context: Context): Boolean = prefs(context).getBoolean(KEY_PULL_REFRESH, true)

    fun setPullToRefresh(context: Context, on: Boolean) = set(context, KEY_PULL_REFRESH, on)

    /** Gestes › « Glisser sur la barre pour changer d'onglet » : actif par défaut. */
    fun swipeTabs(context: Context): Boolean = prefs(context).getBoolean(KEY_SWIPE_TABS, true)

    fun setSwipeTabs(context: Context, on: Boolean) = set(context, KEY_SWIPE_TABS, on)

    /** Tous les gestes d'un coup (accueil de première ouverture). */
    fun setGestures(context: Context, on: Boolean) {
        setPullToRefresh(context, on)
        setSwipeTabs(context, on)
    }

    /** Affichage des raccourcis sur la page Nouvel onglet ([MODE_DISCRET] par défaut). */
    fun shortcutsMode(context: Context): String =
        prefs(context).getString(KEY_SHORTCUTS_MODE, MODE_DISCRET)?.takeIf { it in MODES } ?: MODE_DISCRET

    fun setShortcutsMode(context: Context, mode: String) {
        if (mode !in MODES || mode == shortcutsMode(context)) return
        prefs(context).edit().putString(KEY_SHORTCUTS_MODE, mode).apply()
        for (l in listeners) l()
    }
}
