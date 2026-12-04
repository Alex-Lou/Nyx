package io.nyx.browser

import android.content.Context
import java.io.File

/**
 * Accueil de première ouverture : décide s'il faut le montrer, et garde
 * l'ambiance choisie jusqu'à ce que la page Nouvel onglet la prenne.
 *
 * Jamais pour un utilisateur existant : il suffit d'un coffre, d'une clé
 * de coffre, d'une session d'onglets ou d'un réglage Nyx déjà présents
 * pour que l'accueil soit considéré comme fait. Marqué « vu » dès qu'il
 * s'ouvre : un arrêt en cours de route ne le fait pas revenir (le coffre
 * propose alors sa bienvenue habituelle).
 */
object OnboardingState {
    private const val PREFS = "nyx_onboarding"
    private const val KEY_SEEN = "seen"
    private const val KEY_THEME = "pending_theme"

    /** Ambiances proposées (ids de `assets/newtab/core.js`), Méduses d'abord. */
    val THEMES = listOf("meduses", "nebula", "aurora", "solaire", "rose", "vortex")
    const val DEFAULT_THEME = "meduses"

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /**
     * Vrai seulement pour une installation neuve. À appeler dans `onCreate`,
     * avant l'ouverture du coffre (qui crée ses fichiers).
     */
    fun isFirstRun(context: Context): Boolean {
        val app = context.applicationContext
        if (prefs(app).getBoolean(KEY_SEEN, false)) return false
        val files = app.filesDir
        val traces = listOf("vault.db", "vault.key.enc", "session.enc", "shortcuts.enc")
        if (traces.any { File(files, it).exists() }) {
            markSeen(app)
            return false
        }
        // Réglages écrits par un choix de l'utilisateur dans une version
        // précédente (jamais au démarrage, contrairement à WuOS ou NyxGuard).
        val shared = File(app.applicationInfo.dataDir, "shared_prefs")
        val known = listOf("nyx_prefs.xml", "nyx_confort.xml", "nyx_pip.xml", "nyx_webapps.xml")
        if (known.any { File(shared, it).exists() }) {
            markSeen(app)
            return false
        }
        return true
    }

    fun markSeen(context: Context) {
        prefs(context).edit().putBoolean(KEY_SEEN, true).apply()
    }

    /** Ambiance choisie, à poser dans la page Nouvel onglet à sa prochaine ouverture. */
    fun setPendingTheme(context: Context, id: String) {
        if (id !in THEMES) return
        prefs(context).edit().putString(KEY_THEME, id).apply()
    }

    /** Ambiance en attente (une seule fois), ou `null`. */
    fun takePendingTheme(context: Context): String? {
        val p = prefs(context)
        val id = p.getString(KEY_THEME, null)?.takeIf { it in THEMES } ?: return null
        p.edit().remove(KEY_THEME).apply()
        return id
    }
}
