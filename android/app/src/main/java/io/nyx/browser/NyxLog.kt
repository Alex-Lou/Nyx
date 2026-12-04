package io.nyx.browser

import android.content.Context
import android.content.SharedPreferences
import android.content.pm.ApplicationInfo
import android.util.Log
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileOutputStream
import java.text.SimpleDateFormat
import java.util.ArrayDeque
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.Future
import java.util.concurrent.RejectedExecutionHandler
import java.util.concurrent.ThreadFactory
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

/**
 * Journal de diagnostic du téléphone — `filesDir/logs/nyx.log` (privé à
 * l'app), tourné à ≈ 1 Mo (3 fichiers gardés), comme sur le PC.
 *
 * Même politique que Windows : chaque ligne est mise en forme ET masquée
 * par Rust (`nyx_core::journal`, via `nyx-ffi`) — adresses réduites au nom
 * du site (masquées en privé), requêtes coupées, mots de passe, jetons,
 * cookies, courriels et chemins du stockage partagé masqués. Sans la
 * bibliothèque native : repli prudent (tout mot suspect masqué).
 *
 * Écriture sur un seul fil d'arrière-plan (« nyx-journal »), file bornée :
 * pleine, la ligne est perdue (comptée), jamais d'attente sur le fil UI.
 * 500 dernières lignes en mémoire pour l'écran du journal. Logcat aussi,
 * seulement sur une version de débogage. Jamais d'envoi réseau.
 */
object NyxLog {

    // Niveaux (même ordre que `nyx_core::journal::Level`).
    const val ERREUR = 0
    const val AVERT = 1
    const val INFO = 2
    const val DETAIL = 3

    // Domaines (mêmes noms que `nyx_core::journal::area`).
    const val DEMARRAGE = "démarrage"
    const val ONGLETS = "onglets"
    const val RESEAU = "réseau"
    const val NYXGUARD = "NyxGuard"
    const val COFFRE = "coffre"
    const val SYNCHRO = "synchro"
    const val MISES_A_JOUR = "mises à jour"
    const val WEBVIEW = "WebView"
    const val PLANTAGE = "plantage"
    const val TELECHARGEMENTS = "téléchargements"
    const val SESSION = "session"
    const val PRIVE = "privé"
    const val JOURNAL = "journal"

    val AREAS = listOf(
        DEMARRAGE, ONGLETS, RESEAU, NYXGUARD, COFFRE, SYNCHRO, MISES_A_JOUR, WEBVIEW, PLANTAGE,
        TELECHARGEMENTS, SESSION, PRIVE, JOURNAL,
    )

    /** Identifiants des niveaux pour les filtres (`Level::id` côté Rust). */
    val LEVEL_IDS = listOf("erreur", "avert", "info", "detail")

    private const val TAG = "Nyx"
    private const val FILE = "nyx.log"
    private const val MAX_FILE_BYTES = 1024L * 1024L
    private const val KEEP_FILES = 3
    const val VIEW_LINES = 500
    private const val QUEUE = 1024
    private const val DETAIL_MS = 24L * 3600L * 1000L
    private const val PREFS = "nyx_log"
    private const val KEY_DETAIL_UNTIL = "detail_until"

    @Volatile private var app: Context? = null
    @Volatile private var debuggable = false
    @Volatile private var detailUntil = 0L
    private val ring = ArrayDeque<String>()
    private val dropped = AtomicInteger()

    private val executor = ThreadPoolExecutor(
        1, 1, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue<Runnable>(QUEUE),
        ThreadFactory { r -> Thread(r, "nyx-journal").apply { isDaemon = true } },
        RejectedExecutionHandler { _, _ -> dropped.incrementAndGet() },
    )

    // Fichier courant : touché seulement par le fil « nyx-journal ».
    private var out: BufferedOutputStream? = null
    private var size = 0L

    @JvmStatic private external fun nativeLine(
        level: Int, area: String, message: String, unixMs: Long, offsetMin: Int, home: String,
    ): String?
    @JvmStatic private external fun nativeRedactUrl(url: String, private: Boolean): String?
    @JvmStatic private external fun nativeHostOnly(url: String, private: Boolean): String?
    @JvmStatic private external fun nativeFilter(lines: String, level: String, area: String, query: String): String?
    @JvmStatic private external fun nativeExport(version: String, whenText: String, lines: String): String?
    @JvmStatic private external fun nativeTraceLines(trace: ByteArray, max: Int): String?

    /** Au tout début de [NyxApp.onCreate] : relit la fin du journal précédent. */
    fun init(context: Context) {
        val a = context.applicationContext
        app = a
        debuggable = (a.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
        detailUntil = prefs(a).getLong(KEY_DETAIL_UNTIL, 0L)
        executor.execute { loadTail() }
    }

    private fun prefs(c: Context): SharedPreferences = c.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun e(area: String, message: String) = log(ERREUR, area, message)
    fun w(area: String, message: String) = log(AVERT, area, message)
    fun i(area: String, message: String) = log(INFO, area, message)

    /** Niveau détail : le message n'est construit qu'en mode détaillé. */
    inline fun d(area: String, message: () -> String) {
        if (isDetailed()) log(DETAIL, area, message())
    }

    /** Écrit un enregistrement (masqué) ; ne bloque jamais. */
    fun log(level: Int, area: String, message: String) {
        if (level == DETAIL && !isDetailed()) return
        val line = format(level, area, message)
        synchronized(ring) {
            ring.addLast(line)
            while (ring.size > VIEW_LINES) ring.removeFirst()
        }
        if (debuggable) Log.println(priority(level), TAG, line)
        val lost = dropped.getAndSet(0)
        if (lost > 0) {
            val note = format(AVERT, JOURNAL, "$lost ligne(s) perdue(s) : écriture en retard")
            executor.execute { append(note) }
        }
        executor.execute { append(line) }
    }

    private fun priority(level: Int) = when (level) {
        ERREUR -> Log.ERROR
        AVERT -> Log.WARN
        INFO -> Log.INFO
        else -> Log.DEBUG
    }

    /** Ligne horodatée et masquée (Rust ; repli Kotlin prudent sinon). */
    private fun format(level: Int, area: String, message: String): String {
        val now = System.currentTimeMillis()
        val offset = TimeZone.getDefault().getOffset(now) / 60000
        if (NyxCore.loaded) {
            try {
                nativeLine(level, area, message, now, offset, "")?.let { if (it.isNotEmpty()) return it }
            } catch (t: Throwable) {
                // Bibliothèque ancienne ou absente : repli ci-dessous.
            }
        }
        val stamp = SimpleDateFormat("yyyy-MM-dd HH:mm:ss.SSS XXX", Locale.ROOT).format(Date(now))
        val tag = when (level) {
            ERREUR -> "ERREUR"
            AVERT -> "AVERT "
            INFO -> "INFO  "
            else -> "DÉTAIL"
        }
        return "$stamp $tag [${area.replace("[", "").replace("]", "")}] ${fallbackRedact(message)}"
    }

    /** Sans Rust : tout mot qui pourrait porter une donnée est masqué. */
    private fun fallbackRedact(message: String): String =
        message.replace('\n', ' ').replace('\r', ' ').split(' ').joinToString(" ") { w ->
            if (w.contains("://") || w.contains('@') || w.contains('=') || w.contains('?') ||
                w.contains("/storage/") || w.length >= 32
            ) "[masqué]" else w
        }.take(2000)

    // ── Mode détaillé (24 h) ──────────────────────────────────────────────

    /** Mode détaillé en vigueur ? (expiré → retour au mode normal, noté.) */
    fun isDetailed(): Boolean {
        val until = detailUntil
        if (until == 0L) return false
        if (System.currentTimeMillis() < until) return true
        detailUntil = 0L
        app?.let { prefs(it).edit().putLong(KEY_DETAIL_UNTIL, 0L).apply() }
        log(INFO, JOURNAL, "Mode détaillé coupé automatiquement (24 h écoulées)")
        return false
    }

    /** Fin du mode détaillé (ms epoch), 0 = mode normal. */
    fun detailedUntil(): Long = if (isDetailed()) detailUntil else 0L

    fun setDetailed(on: Boolean) {
        val until = if (on) System.currentTimeMillis() + DETAIL_MS else 0L
        detailUntil = until
        app?.let { prefs(it).edit().putLong(KEY_DETAIL_UNTIL, until).apply() }
        log(INFO, JOURNAL, if (on) "Mode détaillé activé pour 24 h" else "Mode normal")
    }

    // ── Adresses ──────────────────────────────────────────────────────────

    /** `schéma://hôte` (masquée en privé ou sans hôte). */
    fun url(url: String?, private: Boolean): String {
        if (private) return "[adresse masquée]"
        if (url.isNullOrEmpty() || !NyxCore.loaded) return "[adresse masquée]"
        return try {
            nativeRedactUrl(url, false) ?: "[adresse masquée]"
        } catch (t: Throwable) {
            "[adresse masquée]"
        }
    }

    /** Hôte seul (certificat refusé, erreur réseau). */
    fun host(url: String?, private: Boolean): String {
        if (private || url.isNullOrEmpty() || !NyxCore.loaded) return "[adresse masquée]"
        return try {
            nativeHostOnly(url, false) ?: "[adresse masquée]"
        } catch (t: Throwable) {
            "[adresse masquée]"
        }
    }

    // ── Lecture, filtres, export ──────────────────────────────────────────

    /** Dernières lignes (500 au plus), de la plus ancienne à la plus récente. */
    fun lines(): List<String> = synchronized(ring) { ring.toList() }

    /** Lignes qui passent les filtres (`level` : identifiant ou vide). */
    fun filter(lines: List<String>, level: String, area: String, query: String): List<String> {
        if (NyxCore.loaded) {
            try {
                val out = nativeFilter(lines.joinToString("\n"), level, area, query)
                if (out != null) return if (out.isEmpty()) emptyList() else out.split('\n')
            } catch (t: Throwable) {
                // Repli Kotlin ci-dessous.
            }
        }
        val q = query.trim().lowercase(Locale.ROOT)
        return lines.filter { l ->
            (level.isEmpty() || levelOf(l) == level) &&
                (area.isEmpty() || l.contains("[$area]")) &&
                (q.isEmpty() || l.lowercase(Locale.ROOT).contains(q))
        }
    }

    /** Identifiant du niveau d'une ligne (couleurs de l'écran du journal). */
    fun levelOf(line: String): String = when {
        line.contains(" ERREUR [") -> "erreur"
        line.contains(" AVERT  [") -> "avert"
        line.contains(" DÉTAIL [") -> "detail"
        else -> "info"
    }

    /** Texte exact du fichier partagé (en-tête, note sur le masquage, lignes). */
    fun exportText(version: String): String {
        val whenText = SimpleDateFormat("dd/MM/yyyy 'à' HH:mm", Locale.FRANCE).format(Date())
        val body = lines().joinToString("\n")
        if (NyxCore.loaded) {
            try {
                nativeExport(version, whenText, body)?.let { if (it.isNotEmpty()) return it }
            } catch (t: Throwable) {
                // Repli ci-dessous.
            }
        }
        return "Journal de diagnostic Nyx — Android $version\nExporté le $whenText\n\n$body\n"
    }

    /** Lignes lisibles d'une trace système (ANR, tombstone), [max] au plus. */
    fun traceLines(trace: ByteArray, max: Int): List<String> {
        if (!NyxCore.loaded) return emptyList()
        return try {
            nativeTraceLines(trace, max)?.split('\n')?.filter { it.isNotBlank() }.orEmpty()
        } catch (t: Throwable) {
            emptyList()
        }
    }

    /** « Effacer » : mémoire et fichiers. */
    fun clear() {
        synchronized(ring) { ring.clear() }
        executor.execute {
            closeOut()
            val d = dir() ?: return@execute
            for (i in 0 until KEEP_FILES) File(d, name(i)).delete()
        }
        log(INFO, JOURNAL, "Journal effacé")
    }

    /**
     * Attend que tout soit écrit (plantage : avant de rendre la main au
     * gestionnaire précédent). `false` si le délai est dépassé.
     */
    fun flush(timeoutMs: Long): Boolean {
        val f: Future<*> = try {
            executor.submit(Runnable { out?.flush() })
        } catch (t: Throwable) {
            return false
        }
        return try {
            f.get(timeoutMs, TimeUnit.MILLISECONDS)
            true
        } catch (t: Throwable) {
            false
        }
    }

    /** Écriture immédiate sur le fil appelant (plantage, fil d'écriture bloqué). */
    fun appendNow(lines: List<String>) {
        val d = dir() ?: return
        try {
            FileOutputStream(File(d, FILE), true).use { o ->
                for (l in lines) o.write((l + "\n").toByteArray(Charsets.UTF_8))
            }
        } catch (t: Throwable) {
            // Rien à faire : le processus se termine.
        }
    }

    /** Ligne mise en forme sans l'écrire (plantage : écriture synchrone). */
    fun formatLine(level: Int, area: String, message: String): String = format(level, area, message)

    // ── Fichiers (fil « nyx-journal ») ────────────────────────────────────

    private fun dir(): File? = app?.let { File(it.filesDir, "logs").apply { mkdirs() } }

    private fun name(i: Int) = if (i == 0) FILE else "$FILE.$i"

    private fun append(line: String) {
        val d = dir() ?: return
        val bytes = (line + "\n").toByteArray(Charsets.UTF_8)
        try {
            val file = File(d, FILE)
            if (out == null) {
                size = file.length()
                out = BufferedOutputStream(FileOutputStream(file, true), 16 * 1024)
            }
            if (size > 0 && size + bytes.size > MAX_FILE_BYTES) {
                closeOut()
                for (i in KEEP_FILES - 1 downTo 1) {
                    val to = File(d, name(i))
                    to.delete()
                    File(d, name(i - 1)).renameTo(to)
                }
                size = 0L
                out = BufferedOutputStream(FileOutputStream(file, true), 16 * 1024)
            }
            out?.write(bytes)
            size += bytes.size
            // Lot terminé : sur le disque.
            if (executor.queue.isEmpty()) out?.flush()
        } catch (t: Throwable) {
            closeOut()
        }
    }

    private fun closeOut() {
        try {
            out?.flush()
            out?.close()
        } catch (t: Throwable) {
            // Fichier déjà fermé.
        }
        out = null
    }

    /** Fin du journal précédent (fichier courant puis précédent) → mémoire. */
    private fun loadTail() {
        val d = dir() ?: return
        val older = ArrayList<String>()
        for (i in 0 until KEEP_FILES) {
            val f = File(d, name(i))
            if (!f.exists()) continue
            val chunk = try {
                f.readLines(Charsets.UTF_8).filter { it.isNotBlank() }.takeLast(VIEW_LINES - older.size)
            } catch (t: Throwable) {
                emptyList()
            }
            older.addAll(0, chunk)
            if (older.size >= VIEW_LINES) break
        }
        synchronized(ring) {
            for (l in older.asReversed()) {
                if (ring.size >= VIEW_LINES) break
                ring.addFirst(l)
            }
        }
    }
}
