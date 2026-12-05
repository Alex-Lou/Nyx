package io.nyx.browser

import android.app.Activity
import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.Process
import androidx.annotation.RequiresApi
import androidx.webkit.WebViewCompat
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.lang.ref.WeakReference
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.system.exitProcess

/**
 * Plantages et fins anormales, pour le [NyxLog] :
 *
 * (a) Java : gestionnaire d'exception non rattrapée installé par [NyxApp] —
 *     type, message (masqué par Rust, aucune adresse) et pile écrits tout
 *     de suite, puis le gestionnaire précédent prend la main (comportement
 *     d'Android inchangé) ;
 * (b) natif, ANR, mémoire : au lancement suivant (Android 11+), la
 *     dernière fin du processus (`getHistoricalProcessExitReasons`) est
 *     notée — plantage Java ou natif (début du tombstone : piles, aucune
 *     donnée de l'utilisateur), ANR (début de la trace), manque de mémoire
 *     — et un avis discret propose « Voir le rapport ». Une seule fois par
 *     fin (horodatage gardé).
 */
object NyxCrash {

    private const val PREFS = "nyx_log"
    private const val KEY_LAST_EXIT = "last_exit_ts"
    private const val TRACE_LINES = 200
    private const val TRACE_MAX_BYTES = 512 * 1024
    private const val MAX_FRAMES = 30

    @Volatile private var pendingNotice = false
    private var target: WeakReference<Activity>? = null
    private val main = Handler(Looper.getMainLooper())

    /** [NyxApp.onCreate], juste après [NyxLog.init]. */
    fun install(context: Context) {
        val app = context.applicationContext
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            try {
                record(thread, error)
            } catch (t: Throwable) {
                // Le journal ne doit jamais empêcher le rapport d'Android.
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
        val version = try {
            app.packageManager.getPackageInfo(app.packageName, 0).versionName.orEmpty()
        } catch (e: Exception) {
            "?"
        }
        val abi = Build.SUPPORTED_ABIS.firstOrNull().orEmpty()
        NyxLog.i(NyxLog.DEMARRAGE, "Démarrage de Nyx $version (Android ${Build.VERSION.RELEASE}, API ${Build.VERSION.SDK_INT}, $abi)")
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
        pendingNotice = true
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

    // ── Avis « Nyx s'est fermé de façon inattendue » ───────────────────────

    /** [MainActivity.onCreate] : avis montré maintenant ou dès que la fin est lue. */
    fun attach(activity: Activity) {
        target = WeakReference(activity)
        if (pendingNotice) activity.window.decorView.post { show() }
    }

    private fun show() {
        val a = target?.get() ?: return
        if (!pendingNotice || a.isFinishing || a.isDestroyed) return
        pendingNotice = false
        NyxSnackbar.show(a, a.getString(R.string.log_crash_notice), a.getString(R.string.log_crash_open)) {
            a.startActivity(Intent(a, NyxLogActivity::class.java))
        }
    }
}
