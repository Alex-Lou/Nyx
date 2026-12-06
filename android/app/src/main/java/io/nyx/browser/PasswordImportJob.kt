package io.nyx.browser

import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.util.Log
import org.json.JSONException
import org.json.JSONObject
import java.io.FileOutputStream
import java.io.IOException
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Pont JNI de l'import des mots de passe exportés d'un autre navigateur ou
 * gestionnaire — Chrome, Brave, Opera, Edge, Firefox, Safari, Bitwarden,
 * 1Password, KeePass ; format reconnu par Rust à l'en-tête
 * (`crates/nyx-ffi`, modules `import_api` et `jni_exports::import`).
 * Réponses JSON ; `{"error": "…"}` en cas d'échec. Ne jamais appeler si
 * [NyxCore.loaded] est faux, ni sur le thread UI : passer par
 * [PasswordImportJob].
 */
object NyxImport {
    /** Analyse le CSV (Rust efface sa copie ; l'appelant efface `csv`). */
    @JvmStatic external fun begin(csv: ByteArray): String?

    /** Insère le lot suivant (une transaction) ; rend la progression. */
    @JvmStatic external fun step(): String?

    /** Progression finale + `conflictHosts`. */
    @JvmStatic external fun summary(): String?

    /** Abandonne / clôt l'import (restes effacés côté Rust). */
    @JvmStatic external fun cancel()
}

/**
 * Import en cours, hors de toute Activity : survit à la rotation et à la
 * fermeture de l'écran ([PasswordImportActivity] s'abonne en `onStart`, se
 * désabonne en `onStop` — aucune référence d'Activity n'est gardée).
 *
 * Le fichier est lu via le ContentResolver, en mémoire seulement (jamais
 * copié sur le stockage), borné à [MAX_BYTES] ; tampons effacés après
 * l'analyse. Les lots sont insérés sur un fil dédié ; l'annulation prend
 * effet entre deux lots.
 */
object PasswordImportJob {
    private const val TAG = "NyxImport"

    /** Même plafond que Rust (`password_import::MAX_CSV_BYTES`). */
    const val MAX_BYTES = 10 * 1024 * 1024

    data class Progress(
        val done: Int = 0,
        val total: Int = 0,
        val imported: Int = 0,
        val duplicates: Int = 0,
        val conflicts: Int = 0,
        val invalid: Int = 0,
        /** Format reconnu (« Firefox », « Bitwarden »…), vide si inconnu. */
        val format: String = "",
    ) {
        /** Avancement 0..1000 (barre déterminée). */
        val perMille: Int get() = if (total <= 0) 1000 else ((done.toLong() * 1000) / total).toInt()
    }

    sealed class State {
        object Idle : State()

        /** Lecture et analyse du fichier (barre indéterminée). */
        object Reading : State()
        data class Running(val progress: Progress) : State()
        data class Done(
            val progress: Progress,
            val conflictHosts: List<String>,
            val conflictHostCount: Int,
            val cancelled: Boolean,
            /** Fichier source supprimable par Nyx (document SAF qui l'autorise). */
            val deletable: Boolean,
            val source: Uri,
        ) : State()
        data class Failed(val message: String) : State()
    }

    private val io: ExecutorService = Executors.newSingleThreadExecutor { r -> Thread(r, "nyx-import") }
    private val main = Handler(Looper.getMainLooper())
    private val listeners = CopyOnWriteArraySet<(State) -> Unit>()
    private val cancelled = AtomicBoolean(false)

    /** État courant (lu et écrit sur le thread UI). */
    var state: State = State.Idle
        private set

    val isBusy: Boolean get() = state is State.Reading || state is State.Running

    fun addListener(l: (State) -> Unit) {
        listeners.add(l)
    }

    fun removeListener(l: (State) -> Unit) {
        listeners.remove(l)
    }

    private fun publish(s: State) {
        main.post {
            state = s
            listeners.forEach { it(s) }
        }
    }

    /** Lance l'import de [uri] (déjà validée, coffre déverrouillé). Thread UI. */
    fun start(context: Context, uri: Uri) {
        if (isBusy) return
        if (!NyxCore.loaded) {
            state = State.Failed(context.getString(R.string.pwimport_unavailable))
            listeners.forEach { it(state) }
            return
        }
        val app = context.applicationContext
        cancelled.set(false)
        state = State.Reading
        listeners.forEach { it(state) }
        io.execute { publish(runImport(app, uri)) }
    }

    /** Arrêt demandé : pris en compte avant le lot suivant. */
    fun cancel() {
        cancelled.set(true)
    }

    /** Retour à l'écran d'accueil (après le résumé ou une erreur). Thread UI. */
    fun reset() {
        if (isBusy) return
        state = State.Idle
    }

    // ── Fil d'import ─────────────────────────────────────────────────────

    private fun runImport(context: Context, uri: Uri): State {
        val bytes = try {
            readCapped(context, uri)
        } catch (e: TooLarge) {
            return State.Failed(context.getString(R.string.pwimport_too_large))
        } catch (e: Exception) {
            Log.w(TAG, "Lecture du fichier impossible", e)
            return State.Failed(context.getString(R.string.pwimport_unreadable))
        }
        val start = try {
            parse(NyxImport.begin(bytes))
        } finally {
            bytes.fill(0)
        }
        start.optString("error").takeIf { it.isNotEmpty() }?.let { return State.Failed(it) }
        val format = start.optString("formatLabel")
        var progress = progressOf(start, format)
        publish(State.Running(progress))
        try {
            while (!start.optBoolean("finished") && progress.done < progress.total) {
                if (cancelled.get()) break
                val step = parse(NyxImport.step())
                step.optString("error").takeIf { it.isNotEmpty() }?.let { return State.Failed(it) }
                progress = progressOf(step, format)
                publish(State.Running(progress))
                if (step.optBoolean("finished")) break
            }
            val summary = parse(NyxImport.summary())
            val hosts = summary.optJSONArray("conflictHosts")
            // Famille WuOS : les mots de passe importés lui parviennent aussi.
            WuosPasswords.markDirty(context)
            WuosPasswords.autoSync(context)
            return State.Done(
                progress = progressOf(summary, format).takeIf { summary.optString("error").isEmpty() } ?: progress,
                conflictHosts = hosts?.let { a -> (0 until a.length()).map { a.optString(it) } } ?: emptyList(),
                conflictHostCount = summary.optInt("conflictHostCount"),
                cancelled = cancelled.get() && progress.done < progress.total,
                deletable = canDelete(context, uri),
                source = uri,
            )
        } finally {
            NyxImport.cancel()
        }
    }

    private class TooLarge : IOException()

    /**
     * Contenu de [uri] en mémoire, au plus [MAX_BYTES] (taille annoncée
     * vérifiée d'abord, puis bornée pendant la lecture). Les tampons
     * intermédiaires sont effacés.
     */
    private fun readCapped(context: Context, uri: Uri): ByteArray {
        val resolver = context.contentResolver
        val announced = try {
            resolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)?.use { c ->
                if (c.moveToFirst() && !c.isNull(0)) c.getLong(0) else -1L
            } ?: -1L
        } catch (e: Exception) {
            -1L
        }
        if (announced > MAX_BYTES) throw TooLarge()
        val input = resolver.openInputStream(uri) ?: throw IOException("flux indisponible")
        var buf = ByteArray(if (announced in 1..MAX_BYTES) announced.toInt() + 1 else 64 * 1024)
        var n = 0
        try {
            input.use { stream ->
                while (true) {
                    if (n == buf.size) {
                        if (buf.size > MAX_BYTES) throw TooLarge()
                        val bigger = buf.copyOf(minOf(buf.size * 2, MAX_BYTES + 1))
                        buf.fill(0)
                        buf = bigger
                    }
                    val r = stream.read(buf, n, buf.size - n)
                    if (r < 0) break
                    n += r
                    if (n > MAX_BYTES) throw TooLarge()
                }
            }
            return buf.copyOf(n)
        } finally {
            buf.fill(0)
        }
    }

    /** Le fichier peut-il être supprimé par Nyx (document SAF avec FLAG_SUPPORTS_DELETE) ? */
    private fun canDelete(context: Context, uri: Uri): Boolean = try {
        DocumentsContract.isDocumentUri(context, uri) &&
            context.contentResolver.query(
                uri, arrayOf(DocumentsContract.Document.COLUMN_FLAGS), null, null, null,
            )?.use { c ->
                c.moveToFirst() && (c.getInt(0) and DocumentsContract.Document.FLAG_SUPPORTS_DELETE) != 0
            } == true
    } catch (e: Exception) {
        false
    }

    /**
     * Supprime le fichier exporté ; `done(true)` si c'est fait. Son contenu
     * est d'abord écrasé par des zéros (mode « rw » : sans troncature, les
     * mêmes blocs sont réécrits) quand le fournisseur le permet — effacement
     * « au mieux » : la mémoire flash peut garder d'anciennes copies.
     */
    fun deleteSource(context: Context, uri: Uri, done: (Boolean) -> Unit) {
        val app = context.applicationContext
        io.execute {
            overwrite(app, uri)
            val ok = try {
                DocumentsContract.deleteDocument(app.contentResolver, uri)
            } catch (e: Exception) {
                Log.w(TAG, "Suppression du fichier exporté impossible", e)
                false
            }
            main.post { done(ok) }
        }
    }

    /** Écrase le contenu de [uri] par des zéros (même longueur). Échec ignoré. */
    private fun overwrite(context: Context, uri: Uri) {
        try {
            context.contentResolver.openFileDescriptor(uri, "rw")?.use { pfd ->
                val size = pfd.statSize
                if (size <= 0 || size > MAX_BYTES) return
                FileOutputStream(pfd.fileDescriptor).use { out ->
                    val zeros = ByteArray(64 * 1024)
                    var left = size
                    while (left > 0) {
                        val n = minOf(left, zeros.size.toLong()).toInt()
                        out.write(zeros, 0, n)
                        left -= n
                    }
                    out.flush()
                    out.fd.sync()
                }
            }
        } catch (e: Exception) {
            Log.w(TAG, "Écrasement du fichier exporté impossible (suppression seule)", e)
        }
    }

    private fun parse(json: String?): JSONObject = try {
        JSONObject(json ?: "{}")
    } catch (e: JSONException) {
        JSONObject().put("error", "Réponse illisible")
    }

    private fun progressOf(o: JSONObject, format: String) = Progress(
        done = o.optInt("done"),
        total = o.optInt("total"),
        imported = o.optInt("imported"),
        duplicates = o.optInt("duplicates"),
        conflicts = o.optInt("conflicts"),
        invalid = o.optInt("invalid"),
        format = format,
    )
}
