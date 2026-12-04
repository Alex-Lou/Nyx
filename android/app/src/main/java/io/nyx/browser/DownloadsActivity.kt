package io.nyx.browser

import android.content.ActivityNotFoundException
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.format.Formatter
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import java.text.DateFormat
import java.util.Date

/**
 * « Téléchargements » (menu ⋮) : fichiers téléchargés par Nyx depuis les
 * onglets normaux ([DownloadIndex]) — nom, taille, date, site source et
 * état (en cours avec pourcentage, terminé, échec, annulé).
 *
 * Par ligne : « Ouvrir » (appli choisie par Android, Uri `content://` du
 * DownloadManager avec lecture accordée), « Partager », « Supprimer »
 * (après confirmation : fichier et entrée). En tête : « Tout effacer de la
 * liste » (les fichiers restent).
 *
 * La progression est relue chaque seconde, seulement tant que l'écran est
 * visible et qu'un téléchargement est en cours ; rien en arrière-plan.
 */
class DownloadsActivity : AppCompatActivity() {

    private lateinit var list: LinearLayout
    private lateinit var clearButton: TextView
    private val handler = Handler(Looper.getMainLooper())
    private var visible = false
    private var rows: List<DownloadIndex.Row> = emptyList()

    private val tick = Runnable { reload() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        NyxTheme.track(this)
        val root = NyxUi.root(this)
        clearButton = NyxUi.textButton(this, getString(R.string.downloads_clear)) { confirmClear() }
        root.addView(NyxUi.header(this, getString(R.string.downloads_title), clearButton))
        list = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        root.addView(
            ScrollView(this).apply { addView(list) },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
        )
        setContentView(root)
    }

    override fun onStart() {
        super.onStart()
        visible = true
        reload()
    }

    override fun onStop() {
        visible = false
        handler.removeCallbacks(tick)
        super.onStop()
    }

    override fun onDestroy() {
        handler.removeCallbacks(tick)
        super.onDestroy()
    }

    /** Relit l'index et l'état DownloadManager (hors thread UI). */
    private fun reload() {
        handler.removeCallbacks(tick)
        DownloadIndex.snapshot(this) { result ->
            if (isFinishing || isDestroyed) return@snapshot
            rows = result
            render()
            // Progression : relue tant que l'écran est visible et qu'il reste un téléchargement en cours.
            if (visible && result.any { it.entry.state.inProgress }) handler.postDelayed(tick, REFRESH_MS)
        }
    }

    private fun render() {
        list.removeAllViews()
        clearButton.isEnabled = rows.isNotEmpty()
        clearButton.alpha = if (rows.isEmpty()) 0.4f else 1f
        if (rows.isEmpty()) {
            list.addView(NyxUi.placeholder(this, getString(R.string.downloads_empty)))
            return
        }
        val format = DateFormat.getDateTimeInstance(DateFormat.SHORT, DateFormat.SHORT)
        for (row in rows) list.addView(rowView(row, format))
    }

    private fun rowView(row: DownloadIndex.Row, format: DateFormat): LinearLayout {
        val e = row.entry
        val view = NyxUi.row(this)
        val parts = ArrayList<String>(4)
        parts.add(stateLabel(row))
        if (e.size > 0) parts.add(Formatter.formatShortFileSize(this, e.size))
        if (e.createdAt > 0) parts.add(format.format(Date(e.createdAt)))
        if (e.site.isNotEmpty()) parts.add(e.site)
        val text = NyxUi.twoLines(this, e.name.ifBlank { "—" }, parts.joinToString(" · "))
        // Sous-titre : jamais coupé au milieu de l'état ; échec en couleur d'alerte.
        (text.getChildAt(1) as? TextView)?.let { sub ->
            sub.ellipsize = android.text.TextUtils.TruncateAt.END
            if (e.state == DownloadIndex.State.FAILED) sub.setTextColor(NyxUi.color(this, R.color.nyx_error))
        }
        if (e.state == DownloadIndex.State.DONE) {
            text.isClickable = true
            text.setOnClickListener { open(e) }
        }
        view.addView(text, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        if (e.state == DownloadIndex.State.DONE) {
            view.addView(NyxUi.textButton(this, getString(R.string.downloads_open)) { open(e) })
            view.addView(NyxUi.iconButton(this, R.drawable.ic_share, getString(R.string.cd_downloads_share)) { share(e) })
        }
        view.addView(NyxUi.iconButton(this, R.drawable.ic_delete, getString(R.string.cd_downloads_delete)) { confirmDelete(e) })
        return view
    }

    private fun stateLabel(row: DownloadIndex.Row): String = when (row.entry.state) {
        DownloadIndex.State.PENDING -> getString(R.string.downloads_state_pending)
        DownloadIndex.State.RUNNING ->
            if (row.percent >= 0) getString(R.string.downloads_state_running, row.percent)
            else getString(R.string.downloads_state_running_unknown)
        DownloadIndex.State.PAUSED -> getString(R.string.downloads_state_paused, row.percent.coerceAtLeast(0))
        DownloadIndex.State.DONE -> getString(R.string.downloads_state_done)
        DownloadIndex.State.FAILED -> getString(R.string.downloads_state_failed)
        DownloadIndex.State.CANCELLED -> getString(R.string.downloads_state_cancelled)
        DownloadIndex.State.MISSING -> getString(R.string.downloads_state_missing)
    }

    // ── Actions ──────────────────────────────────────────────────────────

    /** Ouvre le fichier avec l'appli choisie par Android (lecture seule accordée). */
    private fun open(e: DownloadIndex.Entry) {
        DownloadIndex.resolve(this, e) { uri, mime ->
            if (isFinishing || isDestroyed) return@resolve
            if (uri == null) {
                NyxToast.show(this, R.string.downloads_unavailable)
                reload()
                return@resolve
            }
            val intent = Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, mime)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            try {
                startActivity(intent)
            } catch (x: ActivityNotFoundException) {
                NyxToast.show(this, R.string.downloads_no_app)
            } catch (x: SecurityException) {
                NyxToast.show(this, R.string.downloads_no_app)
            }
        }
    }

    private fun share(e: DownloadIndex.Entry) {
        DownloadIndex.resolve(this, e) { uri, mime ->
            if (isFinishing || isDestroyed) return@resolve
            if (uri == null) {
                NyxToast.show(this, R.string.downloads_unavailable)
                reload()
                return@resolve
            }
            val send = Intent(Intent.ACTION_SEND)
                .setType(mime)
                .putExtra(Intent.EXTRA_STREAM, uri)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            try {
                startActivity(Intent.createChooser(send, getString(R.string.downloads_share)))
            } catch (x: ActivityNotFoundException) {
                NyxToast.show(this, R.string.downloads_no_app)
            }
        }
    }

    private fun confirmDelete(e: DownloadIndex.Entry) {
        val message = if (e.state.inProgress) {
            getString(R.string.downloads_cancel_confirm, e.name)
        } else {
            getString(R.string.downloads_delete_confirm, e.name)
        }
        NyxTheme.dialog(this)
            .setMessage(message)
            .setPositiveButton(R.string.downloads_delete) { _, _ ->
                DownloadIndex.delete(this, e.id) { ok ->
                    if (isFinishing || isDestroyed) return@delete
                    NyxToast.show(this, if (ok) R.string.downloads_deleted else R.string.downloads_delete_failed)
                    reload()
                }
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    private fun confirmClear() {
        if (rows.isEmpty()) return
        NyxTheme.dialog(this)
            .setMessage(R.string.downloads_clear_confirm)
            .setPositiveButton(R.string.downloads_clear) { _, _ ->
                DownloadIndex.clear(this) {
                    if (isFinishing || isDestroyed) return@clear
                    NyxToast.show(this, R.string.downloads_cleared)
                    reload()
                }
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    private companion object {
        /** Relecture de la progression, écran visible seulement. */
        const val REFRESH_MS = 1000L
    }
}
