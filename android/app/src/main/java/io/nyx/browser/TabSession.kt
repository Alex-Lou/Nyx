package io.nyx.browser

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.security.GeneralSecurityException
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * « Retrouver ses onglets » : les onglets normaux (jamais les privés)
 * survivent à un arrêt de Nyx par Android ou à une mise à jour intégrée.
 *
 * Contenu : pour chaque onglet, dans l'ordre, l'URL, le titre et la
 * Version ordinateur, plus l'onglet actif. Les URL sont sensibles : le
 * fichier app-privé `filesDir/[FILE]` est chiffré par la clé du Keystore
 * déjà utilisée pour le coffre ([KeyStoreWrap], AES-256-GCM). Keystore
 * indisponible : rien n'est écrit (jamais en clair).
 *
 * Écritures : regroupées ([DEBOUNCE_MS]) sur les changements qui comptent
 * (ouverture, fermeture, bascule, page chargée), immédiates en `onPause` /
 * `onStop` ; instantané pris sur le thread UI, chiffrement et écriture sur
 * un fil dédié, de façon atomique (fichier temporaire puis renommage).
 * Rien n'est réécrit si rien n'a changé.
 *
 * Restauration : lecture hors du thread UI, résultat rendu au thread UI ;
 * c'est [MainActivity] qui recrée des onglets « en sommeil » (WebView créée
 * au premier affichage seulement).
 */
class TabSession(context: Context, private val snapshot: () -> Snapshot) {

    /** Onglet enregistré ; [url] vide = page Nouvel onglet. */
    data class Saved(val url: String, val title: String, val desktop: Boolean)

    /**
     * Onglets dans l'ordre, index de l'onglet actif et onglets normaux
     * fermés récemment ([ClosedTabs], le plus récent d'abord).
     */
    data class Snapshot(val tabs: List<Saved>, val active: Int, val closed: List<Saved> = emptyList())

    private val app = context.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private val flushNow = Runnable { flush() }

    /** Faux tant que la restauration n'est pas terminée : rien n'est écrit. */
    private var ready = false

    /** Dernier contenu confié au fil d'écriture (pas de réécriture identique). */
    private var lastWritten: String? = null

    /** Écriture déjà programmée (les changements suivants la rejoignent). */
    private var pending = false

    /**
     * Changement notable : écriture au plus tard dans [DEBOUNCE_MS], tous
     * les changements de l'intervalle regroupés (une page qui change de
     * titre sans cesse n'écrit pas plus d'une fois par intervalle).
     */
    fun scheduleSave() {
        if (!ready || pending) return
        pending = true
        main.postDelayed(flushNow, DEBOUNCE_MS)
    }

    /** Écrit tout de suite (fin de premier plan). Thread UI. */
    fun flush() {
        main.removeCallbacks(flushNow)
        pending = false
        if (!ready) return
        if (!enabled(app)) {
            // Réglage coupé : réactivé plus tard, la session sera réécrite.
            lastWritten = null
            return
        }
        val json = encode(snapshot())
        if (json == lastWritten) return
        lastWritten = json
        val target = file(app)
        io.execute {
            // Dernier onglet normal annoncé à WuOS (ShortcutsProvider).
            if (write(target, json)) notifyLastTab(app)
        }
    }

    /**
     * Lit la session enregistrée (fil dédié) puis rend la main au thread
     * UI : `null` si rien, réglage coupé ou fichier illisible. Les
     * écritures ne reprennent qu'après [done].
     */
    fun restore(done: (Snapshot?) -> Unit) {
        val target = file(app)
        val on = enabled(app)
        io.execute {
            // Jamais d'exception hors de ce bloc : le splash attend la réponse.
            val result = try {
                if (on) read(target) else null
            } catch (e: RuntimeException) {
                Log.w(TAG, "Session illisible", e)
                null
            }
            NyxLog.i(
                NyxLog.SESSION,
                when {
                    !on -> "Session au démarrage : restauration désactivée"
                    result != null -> "Session au démarrage : ${result.tabs.size} onglet(s) relus"
                    target.exists() -> "Session au démarrage : fichier illisible, ignoré"
                    else -> "Session au démarrage : aucune session enregistrée"
                },
            )
            main.post {
                ready = true
                done(result)
            }
        }
    }

    /** Réglage coupé au lancement : rien à relire, les écritures peuvent suivre. */
    fun skipRestore() {
        ready = true
    }

    /** Écran détruit : plus aucune écriture différée en attente. */
    fun release() {
        main.removeCallbacks(flushNow)
        pending = false
    }

    companion object {
        private const val TAG = "NyxSession"
        private const val FILE = "session.enc"
        private const val PREFS = "nyx_prefs"
        private const val KEY_RESTORE = "restore_tabs"
        private const val VERSION = 1

        /** Regroupement des écritures. */
        private const val DEBOUNCE_MS = 1500L

        /** Garde-fous : nombre d'onglets et longueur d'URL enregistrés. */
        private const val MAX_TABS = 200
        private const val MAX_URL = 8192
        private const val MAX_TITLE = 300

        /** Un seul fil, partagé : écritures et lectures jamais simultanées. */
        private val io: ExecutorService = Executors.newSingleThreadExecutor { r ->
            Thread(r, "nyx-session").apply { priority = Thread.MIN_PRIORITY }
        }

        private fun file(context: Context): File = File(context.filesDir, FILE)

        private fun prefs(context: Context) =
            context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

        /** « Rouvrir les onglets au démarrage » : activé par défaut. */
        fun enabled(context: Context): Boolean = prefs(context).getBoolean(KEY_RESTORE, true)

        /** Réglage coupé : la session enregistrée est effacée aussitôt. */
        fun setEnabled(context: Context, on: Boolean) {
            prefs(context).edit().putBoolean(KEY_RESTORE, on).apply()
            if (!on) discard(context)
        }

        /** Supprime la session enregistrée (fil dédié, après toute écriture en cours). */
        fun discard(context: Context) {
            val target = file(context.applicationContext)
            io.execute {
                if (target.exists() && !target.delete()) Log.w(TAG, "Session non supprimée")
                File(target.path + ".tmp").delete()
            }
        }

        /**
         * Entrée à enregistrer pour un onglet, ou `null` s'il ne doit pas
         * revenir : page NyxGuard (interstitiel), schémas non web (`data:`,
         * `blob:`…), URL démesurée. Nouvel onglet et `about:blank` reviennent
         * en Nouvel onglet.
         */
        fun entry(url: String, title: String, desktop: Boolean): Saved? {
            if (NyxGuardAndroid.isInterstitial(url)) return null
            if (url.isEmpty() || url == "about:blank" || NewTabPage.isNewTab(url)) return Saved("", "", desktop)
            val scheme = url.substringBefore(':', "").lowercase()
            if ((scheme != "http" && scheme != "https") || url.length > MAX_URL) return null
            return Saved(url, title.take(MAX_TITLE), desktop)
        }

        private fun encode(s: Snapshot): String {
            val tabs = JSONArray()
            for (t in s.tabs.take(MAX_TABS)) {
                tabs.put(JSONObject().put("u", t.url).put("t", t.title).put("d", t.desktop))
            }
            val closed = JSONArray()
            for (t in s.closed.take(ClosedTabs.MAX)) closed.put(JSONObject().put("u", t.url).put("t", t.title))
            return JSONObject()
                .put("v", VERSION)
                .put("a", s.active.coerceIn(0, (tabs.length() - 1).coerceAtLeast(0)))
                .put("t", tabs)
                .put("c", closed)
                .toString()
        }

        /** Contenu relu et revalidé entrée par entrée (fichier ancien ou abîmé). */
        private fun decode(json: String): Snapshot? = try {
            val o = JSONObject(json)
            val arr = o.getJSONArray("t")
            val tabs = ArrayList<Saved>()
            for (i in 0 until minOf(arr.length(), MAX_TABS)) {
                val t = arr.optJSONObject(i) ?: continue
                entry(t.optString("u"), t.optString("t"), t.optBoolean("d"))?.let { tabs.add(it) }
            }
            // Fermés récemment : vraies pages seulement (jamais de Nouvel onglet vide).
            val closed = ArrayList<Saved>()
            val c = o.optJSONArray("c")
            if (c != null) {
                for (i in 0 until minOf(c.length(), ClosedTabs.MAX)) {
                    val t = c.optJSONObject(i) ?: continue
                    entry(t.optString("u"), t.optString("t"), false)?.takeIf { it.url.isNotEmpty() }?.let { closed.add(it) }
                }
            }
            when {
                tabs.isNotEmpty() -> Snapshot(tabs, o.optInt("a", 0).coerceIn(0, tabs.size - 1), closed)
                closed.isNotEmpty() -> Snapshot(emptyList(), 0, closed)
                else -> null
            }
        } catch (e: JSONException) {
            Log.w(TAG, "Session illisible", e)
            null
        }

        /** Fil dédié : chiffre puis remplace le fichier d'un seul coup ; vrai si écrit. */
        private fun write(target: File, json: String): Boolean {
            val tmp = File(target.path + ".tmp")
            try {
                val blob = KeyStoreWrap.wrap(json.toByteArray(Charsets.UTF_8))
                FileOutputStream(tmp).use { out ->
                    out.write(blob)
                    out.fd.sync()
                }
                if (!tmp.renameTo(target)) throw IOException("renommage impossible")
                return true
            } catch (e: IOException) {
                Log.w(TAG, "Session non enregistrée", e)
                tmp.delete()
            } catch (e: GeneralSecurityException) {
                // Keystore indisponible : on n'écrit jamais les URL en clair.
                Log.w(TAG, "Session non chiffrable", e)
                tmp.delete()
            } catch (e: RuntimeException) {
                // ProviderException du Keystore sur certains appareils : le fil
                // d'écriture ne doit jamais faire tomber l'appli.
                Log.w(TAG, "Session non enregistrée", e)
                tmp.delete()
            }
            NyxLog.e(NyxLog.SESSION, "Session non enregistrée (écriture ou chiffrement en échec)")
            return false
        }

        private fun notifyLastTab(context: Context) {
            try {
                context.contentResolver.notifyChange(ShortcutsProvider.LAST_TAB_URI, null)
            } catch (e: RuntimeException) {
                Log.w(TAG, "Avis au provider impossible", e)
            }
        }

        /**
         * Onglet actif enregistré (onglet normal, vraie page), lu de façon
         * bloquante pour [ShortcutsProvider] ; `null` si rien, réglage coupé
         * ou fichier illisible. Jamais un onglet privé (jamais enregistrés).
         */
        fun readActive(context: Context): Saved? {
            val app = context.applicationContext
            if (!enabled(app)) return null
            val s = try {
                read(file(app))
            } catch (e: RuntimeException) {
                Log.w(TAG, "Session illisible", e)
                null
            } ?: return null
            return s.tabs.getOrNull(s.active)?.takeIf { it.url.isNotEmpty() }
        }

        /** Fil dédié : `null` si absent, illisible ou clé changée. */
        private fun read(target: File): Snapshot? {
            if (!target.isFile) return null
            return try {
                val plain = KeyStoreWrap.unwrap(target.readBytes())
                decode(String(plain, Charsets.UTF_8))
            } catch (e: IOException) {
                Log.w(TAG, "Session illisible", e)
                null
            } catch (e: GeneralSecurityException) {
                Log.w(TAG, "Session indéchiffrable", e)
                null
            }
        }
    }
}
