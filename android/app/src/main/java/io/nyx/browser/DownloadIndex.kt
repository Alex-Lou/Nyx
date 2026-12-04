package io.nyx.browser

import android.app.DownloadManager
import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.Log
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * Index des téléchargements de Nyx (écran « Téléchargements »,
 * [DownloadsActivity]) : petit fichier JSON dans le stockage privé de
 * l'appli (`filesDir/downloads/index.json`), borné à [MAX_ENTRIES] entrées
 * (les plus anciennes partent d'abord), jamais synchronisé.
 *
 * Le fichier lui-même reste confié au DownloadManager (dossier
 * Téléchargements, cf. [WebViewSetup]) : l'index ne garde que l'identifiant
 * DownloadManager, le nom, le type, le site source, la date et le dernier
 * état connu. L'état « en cours » est relu auprès du DownloadManager,
 * seulement quand l'écran le demande ([snapshot]) — aucune scrutation en
 * arrière-plan.
 *
 * Onglets privés : jamais indexés (l'appelant ne transmet rien).
 *
 * Toutes les lectures / écritures passent par un fil unique, hors du
 * thread UI ; les réponses reviennent sur le thread UI.
 */
object DownloadIndex {
    private const val TAG = "NyxDownloads"
    private const val DIR = "downloads"
    private const val FILE = "index.json"
    const val MAX_ENTRIES = 200

    /** Dernier état connu d'un téléchargement. */
    enum class State(val key: String) {
        PENDING("pending"),
        RUNNING("running"),
        PAUSED("paused"),
        DONE("done"),
        FAILED("failed"),
        CANCELLED("cancelled"),
        MISSING("missing");

        val inProgress: Boolean get() = this == PENDING || this == RUNNING || this == PAUSED

        companion object {
            fun of(key: String): State = values().firstOrNull { it.key == key } ?: FAILED
        }
    }

    /** Entrée persistée. [size] : `-1` tant qu'elle est inconnue. */
    data class Entry(
        val id: Long,
        val name: String,
        val mime: String,
        val site: String,
        val createdAt: Long,
        val size: Long,
        val state: State,
    )

    /** Ligne affichée : entrée + progression (`-1` : inconnue). */
    data class Row(val entry: Entry, val percent: Int)

    private val io: ExecutorService = Executors.newSingleThreadExecutor { r ->
        Thread(r, "nyx-downloads").apply { isDaemon = true }
    }
    private val main = Handler(Looper.getMainLooper())

    /** Copie en mémoire (fil [io] seulement) ; `null` : pas encore lue. */
    private var cache: MutableList<Entry>? = null

    // ── API (thread UI) ──────────────────────────────────────────────────

    /**
     * Téléchargement confié au DownloadManager depuis un onglet NORMAL :
     * ajouté en tête. [pageUrl] : page d'où il part (site affiché).
     */
    fun record(context: Context, id: Long, name: String, mime: String?, pageUrl: String, url: String) {
        if (id < 0) return
        val app = context.applicationContext
        val site = siteOf(pageUrl) ?: siteOf(url).orEmpty()
        val entry = Entry(id, name, mime.orEmpty(), site, System.currentTimeMillis(), -1L, State.PENDING)
        io.execute {
            val list = entries(app)
            list.removeAll { it.id == id }
            list.add(0, entry)
            while (list.size > MAX_ENTRIES) list.removeAt(list.size - 1)
            save(app, list)
        }
    }

    /**
     * Liste à afficher, états relus auprès du DownloadManager. États
     * changés (terminé, taille connue…) réécrits dans l'index.
     */
    fun snapshot(context: Context, onResult: (List<Row>) -> Unit) {
        val app = context.applicationContext
        io.execute {
            val rows = try {
                refresh(app)
            } catch (e: RuntimeException) {
                // Fournisseur DownloadManager indisponible : dernier état connu.
                Log.w(TAG, "DownloadManager illisible", e)
                entries(app).map { Row(it, -1) }
            }
            main.post { onResult(rows) }
        }
    }

    /**
     * « Supprimer » : téléchargement annulé ou fichier effacé par le
     * DownloadManager, puis entrée retirée. `true` = fait.
     */
    fun delete(context: Context, id: Long, onDone: (Boolean) -> Unit) {
        val app = context.applicationContext
        io.execute {
            val ok = try {
                manager(app).remove(id)
                true
            } catch (e: RuntimeException) {
                Log.w(TAG, "Suppression refusée", e)
                false
            }
            if (ok) {
                val list = entries(app)
                if (list.removeAll { it.id == id }) save(app, list)
            }
            main.post { onDone(ok) }
        }
    }

    /** « Tout effacer de la liste » : l'index seulement, les fichiers restent. */
    fun clear(context: Context, onDone: () -> Unit) {
        val app = context.applicationContext
        io.execute {
            val list = entries(app)
            list.clear()
            save(app, list)
            main.post { onDone() }
        }
    }

    /**
     * Uri `content://` du fichier terminé (lisible par l'appli choisie via
     * `FLAG_GRANT_READ_URI_PERMISSION`) et son type ; `null` s'il n'existe plus.
     */
    fun resolve(context: Context, entry: Entry, onResult: (Uri?, String) -> Unit) {
        val app = context.applicationContext
        io.execute {
            var uri: Uri? = null
            var mime = entry.mime
            try {
                val dm = manager(app)
                uri = dm.getUriForDownloadedFile(entry.id)
                dm.getMimeTypeForDownloadedFile(entry.id)?.takeIf { it.isNotBlank() }?.let { mime = it }
            } catch (e: RuntimeException) {
                Log.w(TAG, "Fichier introuvable", e)
            }
            val type = mime.ifBlank { "application/octet-stream" }
            main.post { onResult(uri, type) }
        }
    }

    // ── Fil io ───────────────────────────────────────────────────────────

    private fun manager(context: Context): DownloadManager =
        context.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager

    private fun refresh(context: Context): List<Row> {
        val list = entries(context)
        if (list.isEmpty()) return emptyList()
        val live = HashMap<Long, Live>()
        val ids = list.map { it.id }.toLongArray()
        manager(context).query(DownloadManager.Query().setFilterById(*ids))?.use { c ->
            val colId = c.getColumnIndex(DownloadManager.COLUMN_ID)
            val colStatus = c.getColumnIndex(DownloadManager.COLUMN_STATUS)
            val colDone = c.getColumnIndex(DownloadManager.COLUMN_BYTES_DOWNLOADED_SO_FAR)
            val colTotal = c.getColumnIndex(DownloadManager.COLUMN_TOTAL_SIZE_BYTES)
            if (colId < 0 || colStatus < 0) return@use
            while (c.moveToNext()) {
                val done = if (colDone >= 0) c.getLong(colDone) else -1L
                val total = if (colTotal >= 0) c.getLong(colTotal) else -1L
                live[c.getLong(colId)] = Live(c.getInt(colStatus), done, total)
            }
        }
        var changed = false
        val rows = ArrayList<Row>(list.size)
        for (i in list.indices) {
            val old = list[i]
            val now = live[old.id]
            val state = when {
                now != null -> stateOf(now.status)
                // Plus connu du DownloadManager : annulé en cours de route
                // (notification), ou fichier effacé ailleurs une fois terminé.
                old.state == State.DONE || old.state == State.MISSING -> State.MISSING
                else -> State.CANCELLED
            }
            val size = when {
                now != null && now.total > 0 -> now.total
                else -> old.size
            }
            val percent = if (now != null && now.total > 0 && now.done >= 0) {
                ((now.done * 100) / now.total).toInt().coerceIn(0, 100)
            } else {
                -1
            }
            val entry = if (state != old.state || size != old.size) {
                changed = true
                old.copy(state = state, size = size).also { list[i] = it }
            } else {
                old
            }
            rows.add(Row(entry, percent))
        }
        if (changed) save(context, list)
        return rows
    }

    private class Live(val status: Int, val done: Long, val total: Long)

    private fun stateOf(status: Int): State = when (status) {
        DownloadManager.STATUS_PENDING -> State.PENDING
        DownloadManager.STATUS_RUNNING -> State.RUNNING
        DownloadManager.STATUS_PAUSED -> State.PAUSED
        DownloadManager.STATUS_SUCCESSFUL -> State.DONE
        else -> State.FAILED
    }

    private fun file(context: Context): File = File(File(context.filesDir, DIR).apply { mkdirs() }, FILE)

    private fun entries(context: Context): MutableList<Entry> {
        cache?.let { return it }
        val list = ArrayList<Entry>()
        val f = file(context)
        if (f.exists()) {
            try {
                val array = JSONArray(f.readText(Charsets.UTF_8))
                for (i in 0 until minOf(array.length(), MAX_ENTRIES)) {
                    val o = array.optJSONObject(i) ?: continue
                    val id = o.optLong("id", -1L)
                    if (id < 0) continue
                    list.add(
                        Entry(
                            id = id,
                            name = o.optString("name").take(MAX_TEXT),
                            mime = o.optString("mime").take(MAX_TEXT),
                            site = o.optString("site").take(MAX_TEXT),
                            createdAt = o.optLong("at", 0L),
                            size = o.optLong("size", -1L),
                            state = State.of(o.optString("state")),
                        ),
                    )
                }
            } catch (e: IOException) {
                Log.w(TAG, "Index illisible", e)
            } catch (e: JSONException) {
                // Index abîmé : on repart d'une liste vide (les fichiers restent).
                Log.w(TAG, "Index abîmé", e)
            }
        }
        cache = list
        return list
    }

    /** Écriture atomique : fichier temporaire puis renommage. */
    private fun save(context: Context, list: List<Entry>) {
        val array = JSONArray()
        for (e in list.take(MAX_ENTRIES)) {
            array.put(
                JSONObject()
                    .put("id", e.id)
                    .put("name", e.name)
                    .put("mime", e.mime)
                    .put("site", e.site)
                    .put("at", e.createdAt)
                    .put("size", e.size)
                    .put("state", e.state.key),
            )
        }
        val target = file(context)
        val tmp = File(target.parentFile, "$FILE.tmp")
        try {
            tmp.writeText(array.toString(), Charsets.UTF_8)
            if (!tmp.renameTo(target)) {
                target.delete()
                tmp.renameTo(target)
            }
        } catch (e: IOException) {
            Log.w(TAG, "Index non enregistré", e)
        }
    }

    /** Hôte affiché comme source (http(s) seulement, jamais une page interne). */
    private fun siteOf(url: String): String? {
        val uri = Uri.parse(url)
        val scheme = uri.scheme?.lowercase()
        if (scheme != "http" && scheme != "https") return null
        val host = uri.host?.lowercase()
        if (host.isNullOrEmpty() || host == NewTabPage.HOST) return null
        return host.removePrefix("www.")
    }

    private const val MAX_TEXT = 512
}
