package io.nyx.browser

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.Process
import androidx.annotation.RequiresApi
import androidx.appcompat.app.AppCompatActivity
import androidx.webkit.WebViewCompat
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.lang.ref.WeakReference
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.system.exitProcess

/**
 * Plantages et fins anormales, pour le [NyxLog] et la personne :
 *
 * (a) Java : gestionnaire d'exception non rattrapée installé par [NyxApp]
 *     (le précédent est chaîné : comportement d'Android inchangé) — type,
 *     message (masqué par Rust, aucune adresse) et pile écrits dans le
 *     journal, PLUS un petit rapport local (`files/plantage/dernier.txt` :
 *     version, horodatage, type et message SANS adresse, 30 premières
 *     lignes de pile) ;
 * (b) natif, ANR, mémoire : au lancement suivant (Android 11+), la
 *     dernière fin du processus (`getHistoricalProcessExitReasons`) est
 *     notée — plantage Java ou natif (début du tombstone : piles, aucune
 *     donnée de l'utilisateur), ANR (début de la trace), manque de mémoire.
 *     Une seule fois par fin (horodatage gardé).
 *
 * Au lancement suivant, [MainActivity] montre UNE bulle [NyxMessage]
 * « Nyx s'est fermé brusquement la dernière fois » (« Continuer »,
 * détails repliés + « Copier le rapport »), puis le rapport est marqué lu
 * (`dernier.lu.txt`). Rien ne quitte le téléphone : aucun envoi réseau.
 */
object NyxCrash {

    private const val PREFS = "nyx_log"
    private const val KEY_LAST_EXIT = "last_exit_ts"
    private const val TRACE_LINES = 200
    private const val TRACE_MAX_BYTES = 512 * 1024
    private const val MAX_FRAMES = 30
    /** Lignes de pile du rapport local (causes comprises). */
    private const val REPORT_LINES = 30
    private const val REPORT_DIR = "plantage"
    private const val REPORT_FILE = "dernier.txt"
    private const val REPORT_READ = "dernier.lu.txt"
    private const val REPORT_MAX_CHARS = 8000

    /** Fin anormale relevée par Android (b), en attente de la bulle. */
    @Volatile private var pendingExit: String? = null
    /** Dossier privé de l'appli (posé par [install]). */
    @Volatile private var filesDir: File? = null
    @Volatile private var version: String = "?"
    /** Une bulle par lancement au plus (thread principal). */
    private var shown = false
    private var target: WeakReference<AppCompatActivity>? = null
    private val main = Handler(Looper.getMainLooper())

    /** [NyxApp.onCreate], juste après [NyxLog.init]. */
    fun install(context: Context) {
        val app = context.applicationContext
        filesDir = app.filesDir
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            try {
                record(thread, error)
            } catch (t: Throwable) {
                // Le journal ne doit jamais empêcher le rapport d'Android.
            }
            try {
                writeReport(thread, error)
            } catch (t: Throwable) {
                // Idem : le rapport local est un bonus.
            }
            if (previous != null) {
                previous.uncaughtException(thread, error)
            } else {
                Process.killProcess(Process.myPid())
                exitProcess(10)
            }
        }
        logStartup(app)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Thread({
                try {
                    readLastExit(app)
                } catch (t: Throwable) {
                    NyxLog.w(NyxLog.PLANTAGE, "Fin précédente illisible : ${t.javaClass.simpleName}")
                }
            }, "nyx-sortie").start()
        }
    }

    /** Démarrage : version, Android, moteur WebView (paquet et version). */
    private fun logStartup(app: Context) {
        val name = try {
            app.packageManager.getPackageInfo(app.packageName, 0).versionName.orEmpty()
        } catch (e: Exception) {
            "?"
        }
        version = name.ifEmpty { "?" }
        val abi = Build.SUPPORTED_ABIS.firstOrNull().orEmpty()
        NyxLog.i(NyxLog.DEMARRAGE, "Démarrage de Nyx $name (Android ${Build.VERSION.RELEASE}, API ${Build.VERSION.SDK_INT}, $abi)")
        val webView = try {
            WebViewCompat.getCurrentWebViewPackage(app)
        } catch (t: Throwable) {
            null
        }
        if (webView != null) {
            NyxLog.i(NyxLog.WEBVIEW, "Moteur WebView : ${webView.packageName} ${webView.versionName.orEmpty()}")
        } else {
            NyxLog.w(NyxLog.WEBVIEW, "Moteur WebView introuvable")
        }
    }

    // ── (a) Plantage Java ──────────────────────────────────────────────────

    private fun describe(e: Throwable): String = e.javaClass.name + (e.message?.let { " : $it" } ?: "")

    private fun record(thread: Thread, error: Throwable) {
        val lines = ArrayList<String>()
        fun add(text: String) {
            lines += NyxLog.formatLine(NyxLog.ERREUR, NyxLog.PLANTAGE, text)
        }
        add("Plantage Java dans le fil « ${thread.name} » : ${describe(error)}")
        var cause: Throwable? = error
        var depth = 0
        while (cause != null && depth < 4) {
            if (depth > 0) add("Cause : ${describe(cause)}")
            val frames = cause.stackTrace
            for (frame in frames.take(MAX_FRAMES)) add("  à $frame")
            if (frames.size > MAX_FRAMES) add("  … ${frames.size - MAX_FRAMES} autres appels")
            val next = cause.cause
            cause = if (next === cause) null else next
            depth++
        }
        // Ce qui attendait d'être écrit d'abord, puis le rapport, sur ce fil.
        NyxLog.flush(500)
        NyxLog.appendNow(lines)
    }

    // Tout ce qui ressemble à une adresse : schéma://…, www.…, schémas
    // sans « // » (javascript:, data:, intent:…), domaine suivi d'un chemin.
    private val URL_LIKE = listOf(
        Regex("""[A-Za-z][A-Za-z0-9+.\-]*://\S*"""),
        Regex("""(?i)\bwww\.\S+"""),
        Regex("""(?i)\b(?:javascript|data|blob|about|intent|mailto|file|content):\S+"""),
        Regex("""(?i)\b(?:[a-z0-9\-]+\.)+[a-z]{2,}(?::\d+)?/\S*"""),
    )

    /** Retire d'un message tout ce qui ressemble à une adresse web. */
    fun scrub(message: String): String {
        var out = message
        for (re in URL_LIKE) out = re.replace(out, "[adresse masquée]")
        return out.replace('\n', ' ').take(500)
    }

    private fun summary(e: Throwable): String =
        e.javaClass.name + (e.message?.takeIf { it.isNotBlank() }?.let { " : " + scrub(it) } ?: "")

    /** Rapport local, lisible par la personne et par les techs. */
    private fun writeReport(thread: Thread, error: Throwable) {
        val dir = filesDir ?: return
        val whenText = SimpleDateFormat("d MMM yyyy 'à' HH:mm", Locale.FRANCE).format(Date())
        val out = StringBuilder()
        out.append("version : ").append(version).append('\n')
        out.append("quand : ").append(whenText).append('\n')
        out.append("Android : ").append(Build.VERSION.RELEASE).append(" (API ").append(Build.VERSION.SDK_INT).append(")\n")
        out.append("fil : ").append(thread.name).append('\n')
        out.append("erreur : ").append(summary(error)).append('\n')
        out.append("pile :\n")
        var written = 0
        var cause: Throwable? = error
        var depth = 0
        while (cause != null && depth < 4 && written < REPORT_LINES) {
            if (depth > 0) {
                out.append("cause : ").append(summary(cause)).append('\n')
                written++
            }
            for (frame in cause.stackTrace) {
                if (written >= REPORT_LINES) break
                out.append("  à ").append(frame.toString()).append('\n')
                written++
            }
            val next = cause.cause
            cause = if (next === cause) null else next
            depth++
        }
        val folder = File(dir, REPORT_DIR)
        folder.mkdirs()
        File(folder, REPORT_FILE).writeText(out.toString().take(REPORT_MAX_CHARS))
    }

    /** Rapport du lancement précédent pas encore montré (ou null). */
    private fun unreadReport(): String? {
        val dir = filesDir ?: return null
        val file = File(File(dir, REPORT_DIR), REPORT_FILE)
        if (!file.isFile) return null
        return try {
            file.readText().take(REPORT_MAX_CHARS).ifBlank { null }
        } catch (e: Exception) {
            null
        }
    }

    /** Rapport montré : gardé à part (`dernier.lu.txt`), plus jamais remontré. */
    private fun markRead() {
        val dir = filesDir ?: return
        val folder = File(dir, REPORT_DIR)
        val file = File(folder, REPORT_FILE)
        if (!file.exists()) return
        val read = File(folder, REPORT_READ)
        read.delete()
        if (!file.renameTo(read)) file.delete()
    }

    // ── (b) Fin précédente (Android 11+) ───────────────────────────────────

    @RequiresApi(Build.VERSION_CODES.R)
    private fun readLastExit(app: Context) {
        val am = app.getSystemService(ActivityManager::class.java) ?: return
        val info = am.getHistoricalProcessExitReasons(app.packageName, 0, 1).firstOrNull() ?: return
        val prefs = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (info.timestamp <= prefs.getLong(KEY_LAST_EXIT, 0L)) return
        prefs.edit().putLong(KEY_LAST_EXIT, info.timestamp).apply()
        val whenText = SimpleDateFormat("dd/MM 'à' HH:mm", Locale.FRANCE).format(Date(info.timestamp))
        val prefix = "Le lancement précédent (fin le $whenText)"
        val description = info.description?.takeIf { it.isNotBlank() }?.let { " — $it" }.orEmpty()
        val level: Int
        val text: String
        val withTrace: Boolean
        when (info.reason) {
            ApplicationExitInfo.REASON_CRASH -> {
                level = NyxLog.ERREUR
                text = "$prefix s'est terminé par un plantage Java$description"
                withTrace = false
            }
            ApplicationExitInfo.REASON_CRASH_NATIVE -> {
                level = NyxLog.ERREUR
                text = "$prefix s'est terminé par un plantage natif (signal ${info.status})$description"
                withTrace = true
            }
            ApplicationExitInfo.REASON_ANR -> {
                level = NyxLog.AVERT
                text = "$prefix : Nyx ne répondait plus (ANR)$description"
                withTrace = true
            }
            ApplicationExitInfo.REASON_LOW_MEMORY -> {
                level = NyxLog.AVERT
                text = "$prefix : Nyx a été fermé par Android faute de mémoire"
                withTrace = false
            }
            else -> {
                NyxLog.d(NyxLog.PLANTAGE) { "Fin précédente : raison ${info.reason}, état ${info.status}" }
                return
            }
        }
        NyxLog.log(level, NyxLog.PLANTAGE, text)
        if (withTrace) {
            val bytes = try {
                info.traceInputStream?.use { readBounded(it) }
            } catch (t: Throwable) {
                null
            }
            if (bytes != null && bytes.isNotEmpty()) {
                for (line in NyxLog.traceLines(bytes, TRACE_LINES)) NyxLog.log(level, NyxLog.PLANTAGE, line)
            } else {
                NyxLog.log(level, NyxLog.PLANTAGE, "Trace système indisponible")
            }
        }
        // Détails de la bulle : version et ce qu'Android a relevé (sans adresse).
        pendingExit = "version : $version\nAndroid : ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})\n" +
            scrub(text) + "\nTrace complète : Paramètres › Aide et diagnostic › Journal."
        main.post { show() }
    }

    private fun readBounded(input: InputStream): ByteArray {
        val out = ByteArrayOutputStream()
        val buf = ByteArray(16 * 1024)
        while (out.size() < TRACE_MAX_BYTES) {
            val n = input.read(buf, 0, minOf(buf.size, TRACE_MAX_BYTES - out.size()))
            if (n <= 0) break
            out.write(buf, 0, n)
        }
        return out.toByteArray()
    }

    // ── Bulle « Nyx s'est fermé brusquement la dernière fois » ─────────────

    /**
     * [MainActivity] : bulle montrée maintenant (rapport local) ou dès que
     * la fin précédente est lue. Appelé une fois l'animation d'ouverture
     * finie.
     */
    fun attach(activity: AppCompatActivity) {
        target = WeakReference(activity)
        activity.window.decorView.post { show() }
    }

    private fun show() {
        val a = target?.get() ?: return
        if (shown || a.isFinishing || a.isDestroyed) return
        // Rapport Java local d'abord (le plus précis), sinon ce qu'Android a relevé.
        val report = unreadReport() ?: pendingExit ?: return
        shown = true
        pendingExit = null
        markRead()
        NyxMessage.show(
            a,
            title = a.getString(R.string.msg_crash_title),
            text = a.getString(R.string.msg_crash_text),
            primary = a.getString(R.string.msg_continue),
            details = report,
        )
    }
}
