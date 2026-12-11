package io.nyx.browser

import android.app.Activity
import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.drawable.GradientDrawable
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView

/**
 * Pastille de téléchargement au style de Nyx, en bas de l'écran : nom du
 * fichier, barre de progression et pourcentage, puis « Terminé · Ouvrir »
 * ou « Échec ».
 *
 * · Toucher pendant le téléchargement : la liste « Téléchargements ».
 * · Toucher une fois terminé : le fichier s'ouvre (appli choisie par
 *   Android ; un APK ouvre l'installation).
 * · Suivi : une lecture du gestionnaire de téléchargements toutes les
 *   600 ms, UNIQUEMENT tant qu'un téléchargement est en cours et l'écran
 *   vivant ; plus rien ensuite (pas de batterie consommée, aucune fuite).
 */
object DownloadPill {
    private const val TAG = "nyx-download-pill"
    private const val POLL_MS = 600L
    private const val DONE_KEEP_MS = 8000L

    /** Téléchargement [id] lancé par [activity] : pastille affichée et suivie. */
    fun track(activity: Activity, id: Long, name: String) {
        if (activity.isFinishing || activity.isDestroyed) return
        val content = activity.findViewById<FrameLayout>(android.R.id.content) ?: return
        val pill = content.findViewWithTag<Pill>(TAG) ?: Pill(activity).also {
            content.addView(
                it,
                FrameLayout.LayoutParams(
                    FrameLayout.LayoutParams.MATCH_PARENT,
                    FrameLayout.LayoutParams.WRAP_CONTENT,
                    Gravity.BOTTOM,
                ),
            )
        }
        pill.start(id, name)
    }

    private class Pill(private val activity: Activity) : LinearLayout(activity) {
        private val density = resources.displayMetrics.density
        private fun dp(v: Int) = (v * density + 0.5f).toInt()

        private val title = TextView(activity)
        private val state = TextView(activity)
        private val bar = ProgressBar(activity, null, android.R.attr.progressBarStyleHorizontal)
        private var id = -1L
        private var name = ""
        private var done = false
        private var succeeded = false
        private val poll = Runnable { refresh() }
        private val hide = Runnable { (parent as? FrameLayout)?.removeView(this) }

        init {
            tag = TAG
            orientation = VERTICAL
            val p = NyxTheme.of(activity)
            background = GradientDrawable().apply {
                cornerRadius = dp(18).toFloat()
                setColor(p.raised)
                setStroke(dp(1), p.line)
            }
            setPadding(dp(16), dp(12), dp(16), dp(12))
            elevation = dp(6).toFloat()
            val row = LinearLayout(activity).apply { orientation = HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
            title.apply {
                textSize = 14f
                setTextColor(p.text)
                maxLines = 1
                ellipsize = android.text.TextUtils.TruncateAt.MIDDLE
            }
            state.apply {
                textSize = 13f
                setTextColor(p.accent)
                setPadding(dp(12), 0, 0, 0)
            }
            row.addView(title, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
            row.addView(state)
            addView(row)
            bar.apply {
                max = 100
                isIndeterminate = true
                progressTintList = android.content.res.ColorStateList.valueOf(p.accent)
                indeterminateTintList = android.content.res.ColorStateList.valueOf(p.accent)
            }
            addView(bar, LayoutParams(LayoutParams.MATCH_PARENT, dp(6)).apply { topMargin = dp(8) })
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
            isClickable = true
            setOnClickListener { onTap() }
            // Marges : au-dessus de la barre d'outils du bas.
            post {
                (layoutParams as? FrameLayout.LayoutParams)?.let {
                    it.setMargins(dp(12), 0, dp(12), dp(88))
                    layoutParams = it
                }
            }
        }

        fun start(newId: Long, newName: String) {
            removeCallbacks(hide)
            id = newId
            name = newName
            done = false
            succeeded = false
            title.text = newName
            state.text = context.getString(R.string.dl_pill_starting)
            bar.visibility = View.VISIBLE
            bar.isIndeterminate = true
            announceForAccessibility(context.getString(R.string.download_started, newName))
            removeCallbacks(poll)
            post(poll)
        }

        private fun refresh() {
            if (activity.isFinishing || activity.isDestroyed || !isAttachedToWindow) return
            val dm = context.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
            val (status, got, total) = runCatching {
                dm.query(DownloadManager.Query().setFilterById(id))?.use { c ->
                    if (!c.moveToFirst()) return@use Triple(-1, 0L, -1L)
                    Triple(
                        c.getInt(c.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS)),
                        c.getLong(c.getColumnIndexOrThrow(DownloadManager.COLUMN_BYTES_DOWNLOADED_SO_FAR)),
                        c.getLong(c.getColumnIndexOrThrow(DownloadManager.COLUMN_TOTAL_SIZE_BYTES)),
                    )
                } ?: Triple(-1, 0L, -1L)
            }.getOrDefault(Triple(-1, 0L, -1L))
            when (status) {
                DownloadManager.STATUS_SUCCESSFUL -> finish(true)
                DownloadManager.STATUS_FAILED, -1 -> finish(false)
                else -> {
                    if (total > 0) {
                        val pct = (got * 100 / total).toInt().coerceIn(0, 100)
                        bar.isIndeterminate = false
                        bar.progress = pct
                        state.text = context.getString(R.string.dl_pill_percent, pct)
                    } else {
                        state.text = if (status == DownloadManager.STATUS_PAUSED) context.getString(R.string.dl_pill_paused)
                        else context.getString(R.string.dl_pill_running)
                    }
                    postDelayed(poll, POLL_MS)
                }
            }
        }

        private fun finish(ok: Boolean) {
            done = true
            succeeded = ok
            bar.visibility = View.GONE
            state.text = context.getString(if (ok) R.string.dl_pill_done else R.string.dl_pill_failed)
            announceForAccessibility(state.text)
            if (ok) NyxFeedback.success(this) else NyxFeedback.failure(this)
            postDelayed(hide, DONE_KEEP_MS)
        }

        private fun onTap() {
            if (done && succeeded) {
                val dm = context.getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
                val uri = runCatching { dm.getUriForDownloadedFile(id) }.getOrNull()
                val mime = runCatching { dm.getMimeTypeForDownloadedFile(id) }.getOrNull() ?: "*/*"
                if (uri != null) {
                    // Famille WuOS : Fold-Up s'il est là, sinon le choix d'Android.
                    val view = FoldUp.viewIntent(activity, uri, mime, name)
                    try {
                        activity.startActivity(view)
                        removeCallbacks(hide)
                        (parent as? FrameLayout)?.removeView(this)
                        return
                    } catch (e: ActivityNotFoundException) {
                        NyxToast.show(activity, R.string.downloads_no_app)
                    } catch (e: SecurityException) {
                        NyxToast.show(activity, R.string.downloads_no_app)
                    }
                }
            }
            activity.startActivity(Intent(activity, DownloadsActivity::class.java))
        }

        override fun onDetachedFromWindow() {
            removeCallbacks(poll)
            removeCallbacks(hide)
            super.onDetachedFromWindow()
        }
    }
}
