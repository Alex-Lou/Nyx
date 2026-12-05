package io.nyx.browser

import android.content.Context

/**
 * Animation d'ouverture choisie (préférence locale de l'appareil, jamais
 * synchronisée ; lue avant l'ouverture du coffre). Identifiants et durées
 * de `nyx_core::splash` (vérifiés par un test Rust) : Constellation par
 * défaut, « aucune » = démarrage instantané.
 */
object SplashPrefs {
    /** Fichier partagé avec [ReglagesAccordion] (catégorie ouverte). */
    const val PREFS = "nyx_reglages"
    private const val KEY_SPLASH = "splash"

    const val ECLIPSE = "eclipse"
    const val CONSTELLATION = "constellation"
    const val MAREE = "maree"
    const val AUCUNE = "aucune"

    /** Ordre du sélecteur. */
    val ALL = listOf(ECLIPSE, CONSTELLATION, MAREE, AUCUNE)
    const val DEFAULT = CONSTELLATION

    /** Animation (= `splash::DURATION_MS`) puis fondu (= `splash::FADE_MS`). */
    const val DURATION_MS = 1800L
    const val FADE_MS = 300L

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun choice(context: Context): String =
        prefs(context).getString(KEY_SPLASH, null)?.takeIf { it in ALL } ?: DEFAULT

    fun setChoice(context: Context, id: String) {
        if (id !in ALL) return
        prefs(context).edit().putString(KEY_SPLASH, id).apply()
    }

    /** Nom affiché (« Éclipse »…). */
    fun label(context: Context, id: String): String = context.getString(
        when (id) {
            ECLIPSE -> R.string.splash_eclipse
            MAREE -> R.string.splash_maree
            AUCUNE -> R.string.splash_aucune
            else -> R.string.splash_constellation
        },
    )

    fun description(context: Context, id: String): String = context.getString(
        when (id) {
            ECLIPSE -> R.string.splash_eclipse_desc
            MAREE -> R.string.splash_maree_desc
            AUCUNE -> R.string.splash_aucune_desc
            else -> R.string.splash_constellation_desc
        },
    )
}
