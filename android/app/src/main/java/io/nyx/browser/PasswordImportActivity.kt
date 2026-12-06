package io.nyx.browser

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.IntentCompat
import com.google.android.material.button.MaterialButton
import com.google.android.material.progressindicator.LinearProgressIndicator

/**
 * « Importer depuis un autre navigateur » : guide par navigateur (Chrome,
 * Brave, Opera, Opera GX, Edge, Firefox, Samsung Internet) avec « Ouvrir
 * <navigateur> » s'il est installé, choix du fichier (sélecteur système),
 * ou réception du fichier partagé (« Partager › Nyx »). Tous les exports
 * CSV reconnus par Rust sont acceptés (Chromium, Firefox, Safari/iCloud,
 * Bitwarden, 1Password, KeePass). Favoris et historique : Android ne les
 * expose pas aux autres applis — l'écran le dit et renvoie vers le PC.
 *
 * L'import lui-même vit dans [PasswordImportJob] (survit à la rotation ;
 * cet écran ne fait que s'abonner). Le fichier n'est jamais copié : lu via
 * le ContentResolver (content:// seulement, 10 Mo au plus), puis Nyx
 * propose de le supprimer — il contient les mots de passe en clair.
 *
 * Seule activité exportée hors du lanceur : uniquement pour les filtres
 * ACTION_SEND / ACTION_VIEW de fichiers CSV. Un fichier reçu n'est importé
 * qu'après confirmation, et coffre déverrouillé.
 */
class PasswordImportActivity : AppCompatActivity() {

    private lateinit var content: LinearLayout

    /** Fichier reçu (partage) en attente de confirmation. */
    private var pending: Uri? = null

    /** Vue de progression réutilisée tant que l'import tourne (animation fluide). */
    private var bar: LinearProgressIndicator? = null
    private var barLabel: TextView? = null
    private var barCounts: TextView? = null
    private var cancelButton: TextView? = null
    private var rendered: Class<*>? = null

    private val onState: (PasswordImportJob.State) -> Unit = { render(it) }

    private val pick = registerForActivityResult(OpenCsv()) { uri ->
        if (uri != null) begin(uri)
    }

    /** Sélecteur de documents, avec l'écriture demandée (suppression après import). */
    private class OpenCsv : ActivityResultContracts.OpenDocument() {
        override fun createIntent(context: Context, input: Array<String>): Intent =
            super.createIntent(context, input)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        NyxTheme.track(this)
        val root = NyxUi.root(this)
        root.addView(NyxUi.header(this, getString(R.string.pwimport_screen_title)))
        content = NyxUi.MaxWidthLinearLayout(this, resources.getDimensionPixelSize(R.dimen.content_max_width)).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, 0, 0, NyxUi.dp(this@PasswordImportActivity, 24))
        }
        root.addView(
            ScrollView(this).apply {
                addView(
                    content,
                    FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                        Gravity.CENTER_HORIZONTAL,
                    ),
                )
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
        )
        setContentView(root)
        pending = if (savedInstanceState != null) {
            savedInstanceState.getString(KEY_PENDING)?.let(Uri::parse)
        } else {
            receive(intent)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        receive(intent)?.let { pending = it }
        render(PasswordImportJob.state)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        pending?.let { outState.putString(KEY_PENDING, it.toString()) }
    }

    override fun onStart() {
        super.onStart()
        PasswordImportJob.addListener(onState)
        render(PasswordImportJob.state)
    }

    override fun onStop() {
        PasswordImportJob.removeListener(onState)
        super.onStop()
    }

    override fun onDestroy() {
        // Écran quitté (pas une rotation) : résumé oublié, l'import en cours continue.
        if (isFinishing) PasswordImportJob.reset()
        super.onDestroy()
    }

    // ── Fichier reçu ─────────────────────────────────────────────────────

    /** Uri d'un partage / d'une ouverture, si elle est acceptable. */
    private fun receive(intent: Intent): Uri? {
        val uri = when (intent.action) {
            Intent.ACTION_SEND -> IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
            Intent.ACTION_VIEW -> intent.data
            else -> null
        } ?: return null
        if (!acceptable(uri)) {
            NyxToast.show(this, R.string.pwimport_bad_uri, long = true)
            return null
        }
        if (PasswordImportJob.isBusy) {
            NyxToast.show(this, R.string.pwimport_busy)
            return null
        }
        PasswordImportJob.reset()
        return uri
    }

    /**
     * `content://` seulement (jamais `file://`), et jamais un fournisseur de
     * Nyx lui-même : une autre appli ne doit pas pouvoir nous faire lire nos
     * propres fichiers.
     */
    private fun acceptable(uri: Uri): Boolean {
        if (uri.scheme != "content") return false
        val authority = uri.authority ?: return false
        if (authority == packageName || authority.startsWith("$packageName.")) return false
        val owner = try {
            if (Build.VERSION.SDK_INT >= 33) {
                packageManager.resolveContentProvider(authority, PackageManager.ComponentInfoFlags.of(0))
            } else {
                @Suppress("DEPRECATION")
                packageManager.resolveContentProvider(authority, 0)
            }?.packageName
        } catch (e: Exception) {
            null
        }
        return owner != packageName
    }

    private fun displayName(uri: Uri): String = try {
        contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst() && !c.isNull(0)) c.getString(0) else null
        }
    } catch (e: Exception) {
        null
    } ?: uri.lastPathSegment.orEmpty()

    /** Coffre déverrouillé d'abord (mot de passe principal demandé si besoin), puis import. */
    private fun begin(uri: Uri, from: MaterialButton? = null) {
        if (PasswordImportJob.isBusy) {
            NyxToast.show(this, R.string.pwimport_busy)
            return
        }
        VaultDialogs.start(this) {
            if (isFinishing || isDestroyed) return@start
            if (!VaultRepo.isOpen) {
                NyxToast.show(this, R.string.pwimport_locked)
                return@start
            }
            pending = null
            from?.let { NyxFeedback.busy(it, true, getString(R.string.pwimport_starting)) }
            PasswordImportJob.start(this, uri)
        }
    }

    // ── Rendu ────────────────────────────────────────────────────────────

    private fun render(state: PasswordImportJob.State) {
        if (state is PasswordImportJob.State.Running && rendered == state.javaClass && bar != null) {
            updateRunning(state.progress)
            return
        }
        content.removeAllViews()
        bar = null
        barLabel = null
        barCounts = null
        cancelButton = null
        // Vibration seulement au passage « en cours → fini », pas à chaque
        // réaffichage (rotation, retour sur l'écran).
        val fresh = rendered == PasswordImportJob.State.Running::class.java ||
            rendered == PasswordImportJob.State.Reading.javaClass
        rendered = state.javaClass
        when (state) {
            PasswordImportJob.State.Idle -> pending?.let { renderConfirm(it) } ?: renderIntro()
            PasswordImportJob.State.Reading -> renderProgress(null)
            is PasswordImportJob.State.Running -> renderProgress(state.progress)
            is PasswordImportJob.State.Done -> renderDone(state, fresh)
            is PasswordImportJob.State.Failed -> renderFailed(state.message, fresh)
        }
    }

    private val palette get() = NyxTheme.of(this)

    private fun dp(v: Int) = NyxUi.dp(this, v)

    private fun card(): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        val p = palette
        background = NyxTheme.rounded(this@PasswordImportActivity, p.surface, p.line, 16f)
        setPadding(dp(16), dp(14), dp(16), dp(14))
        layoutParams = LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.WRAP_CONTENT,
        ).apply { setMargins(dp(16), dp(12), dp(16), 0) }
    }

    private fun text(value: String, size: Float = 14f, colorId: Int = R.color.nyx_text, bold: Boolean = false) =
        TextView(this).apply {
            text = value
            textSize = size
            setTextColor(NyxUi.color(this@PasswordImportActivity, colorId))
            NyxTheme.font(this, palette, bold)
            setPadding(0, dp(4), 0, dp(4))
        }

    private fun button(label: String, danger: Boolean = false, onClick: (MaterialButton) -> Unit) =
        MaterialButton(this).apply {
            text = label
            setAllCaps(false)
            val p = palette
            if (danger) {
                backgroundTintList = ColorStateList.valueOf(p.danger)
                setTextColor(p.bg)
            } else {
                NyxTheme.tint(this, p)
            }
            setOnClickListener { onClick(this) }
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = dp(8) }
        }

    /** Pastille d'un navigateur : initiale(s) blanches sur sa couleur. */
    private fun badge(browser: Browser): TextView = TextView(this).apply {
        text = browser.initial
        textSize = 13f
        gravity = Gravity.CENTER
        setTextColor(0xFFFFFFFF.toInt())
        NyxTheme.font(this, palette, bold = true)
        background = NyxTheme.rounded(this@PasswordImportActivity, browser.color, browser.color, 10f)
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        layoutParams = LinearLayout.LayoutParams(dp(36), dp(36)).apply { marginEnd = dp(12) }
    }

    /** Ligne « pastille + nom (+ mention) ». */
    private fun browserHead(browser: Browser, note: String?): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        addView(badge(browser))
        addView(text(browser.name, 16f, bold = true))
        if (note != null) {
            addView(text("  ·  $note", 13f, R.color.nyx_dim))
        }
    }

    private fun launchIntent(pkg: String): Intent? = try {
        packageManager.getLaunchIntentForPackage(pkg)
    } catch (e: Exception) {
        null
    }

    private fun renderIntro() {
        val intro = card()
        intro.addView(text(getString(R.string.pwimport_intro)))
        content.addView(intro)

        // Navigateurs installés : étapes + « Ouvrir <navigateur> ».
        val installed = BROWSERS.mapNotNull { b -> launchIntent(b.pkg)?.let { b to it } }
        content.addView(NyxUi.section(this, getString(R.string.pwimport_installed_title)))
        if (installed.isEmpty()) {
            content.addView(card().apply { addView(text(getString(R.string.pwimport_none_installed), 13f, R.color.nyx_dim)) })
        }
        for ((browser, launch) in installed) {
            val box = card()
            box.addView(browserHead(browser, null))
            box.addView(text(getString(browser.steps)).apply { setPadding(0, dp(8), 0, dp(4)) })
            box.addView(button(getString(R.string.pwimport_open, browser.name)) {
                try {
                    startActivity(launch)
                } catch (e: Exception) {
                    NyxToast.show(this, getString(R.string.msg_open_failed, browser.name), long = true)
                }
            })
            content.addView(box)
        }

        // Les autres : étapes dépliées au toucher (export souvent fait ailleurs).
        val missing = BROWSERS.filter { b -> installed.none { it.first.pkg == b.pkg } }
        if (missing.isNotEmpty()) {
            val others = card()
            others.addView(text(getString(R.string.pwimport_others_title), 15f, R.color.nyx_moon, bold = true))
            others.addView(text(getString(R.string.pwimport_others_hint), 13f, R.color.nyx_dim))
            for (browser in missing) {
                val steps = text(getString(browser.steps), 13f).apply {
                    visibility = View.GONE
                    setPadding(dp(48), 0, 0, dp(8))
                }
                val head = browserHead(browser, getString(R.string.pwimport_not_installed)).apply {
                    setPadding(0, dp(8), 0, dp(8))
                    isClickable = true
                    isFocusable = true
                    contentDescription = browser.name
                    setOnClickListener {
                        steps.visibility = if (steps.visibility == View.VISIBLE) View.GONE else View.VISIBLE
                    }
                }
                others.addView(head)
                others.addView(steps)
            }
            content.addView(others)
        }

        val managers = card()
        managers.addView(text(getString(R.string.pwimport_managers_title), 15f, R.color.nyx_moon, bold = true))
        managers.addView(text(getString(R.string.pwimport_managers), 13f))
        content.addView(managers)

        val file = card()
        file.addView(text(getString(R.string.pwimport_or_file), 13f, R.color.nyx_dim))
        file.addView(button(getString(R.string.pwimport_choose)) { pick.launch(MIME_TYPES) })
        content.addView(file)

        // Honnêteté : Android n'expose pas les favoris des autres applis.
        val bookmarks = card()
        bookmarks.addView(text(getString(R.string.pwimport_bookmarks_title), 15f, R.color.nyx_moon, bold = true))
        bookmarks.addView(text(getString(R.string.pwimport_bookmarks), 13f, R.color.nyx_dim))
        content.addView(bookmarks)
    }

    private fun renderConfirm(uri: Uri) {
        val box = card()
        box.addView(text(displayName(uri), 15f, bold = true))
        box.addView(text(getString(R.string.pwimport_confirm)))
        box.addView(text(getString(R.string.pwimport_confirm_note), 13f, R.color.nyx_dim))
        box.addView(button(getString(R.string.pwimport_go)) { begin(uri, it) })
        box.addView(NyxUi.textButton(this, getString(R.string.pwimport_cancel)) {
            pending = null
            finish()
        })
        content.addView(box)
    }

    /** `null` : lecture du fichier (barre indéterminée). */
    private fun renderProgress(initial: PasswordImportJob.Progress?) {
        val box = card()
        val p = palette
        val reading = initial == null
        barLabel = text(getString(R.string.pwimport_reading), 15f, bold = true).also { box.addView(it) }
        bar = LinearProgressIndicator(this).apply {
            isIndeterminate = reading
            max = 1000
            setIndicatorColor(p.accent)
            trackColor = p.line
            trackThickness = dp(6)
            trackCornerRadius = dp(3)
            contentDescription = getString(R.string.pwimport_title)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply { setMargins(0, dp(10), 0, dp(10)) }
        }.also { box.addView(it) }
        barCounts = text("", 13f, R.color.nyx_dim).also { box.addView(it) }
        if (initial != null && initial.format.isNotEmpty()) {
            box.addView(text(getString(R.string.pwimport_format, initial.format), 13f, R.color.nyx_dim))
        }
        if (initial != null) {
            cancelButton = NyxUi.textButton(this, getString(R.string.pwimport_cancel)) {
                PasswordImportJob.cancel()
                cancelButton?.isEnabled = false
                barCounts?.text = getString(R.string.pwimport_cancelling)
            }.also { box.addView(it) }
            updateRunning(initial)
        }
        content.addView(box)
    }

    private fun updateRunning(progress: PasswordImportJob.Progress) {
        val bar = bar ?: return
        if (bar.isIndeterminate) bar.isIndeterminate = false
        bar.setProgressCompat(progress.perMille, true)
        barLabel?.text = getString(R.string.pwimport_running, progress.done, progress.total) +
            "  ·  " + getString(R.string.pwimport_percent, progress.perMille / 10)
        if (cancelButton?.isEnabled != false) barCounts?.text = countsLine(progress)
    }

    private fun countsLine(p: PasswordImportJob.Progress): String = listOf(
        getString(R.string.pwimport_count_imported) to p.imported,
        getString(R.string.pwimport_count_duplicates) to p.duplicates,
        getString(R.string.pwimport_count_conflicts) to p.conflicts,
    ).joinToString(" · ") { (label, n) -> "$label : $n" }

    private fun renderDone(state: PasswordImportJob.State.Done, fresh: Boolean) {
        val p = state.progress
        val box = card()
        box.addView(statusBadge(ok = true))
        if (fresh) NyxFeedback.success(content)
        box.addView(
            text(
                getString(if (state.cancelled) R.string.pwimport_cancelled else R.string.pwimport_done),
                17f,
                bold = true,
            ).apply { gravity = android.view.Gravity.CENTER_HORIZONTAL },
        )
        if (state.cancelled) box.addView(text(getString(R.string.pwimport_cancelled_note), 13f, R.color.nyx_dim))
        if (p.format.isNotEmpty()) {
            box.addView(
                text(getString(R.string.pwimport_format, p.format), 13f, R.color.nyx_dim).apply {
                    gravity = Gravity.CENTER_HORIZONTAL
                },
            )
        }
        for ((label, n) in listOf(
            R.string.pwimport_count_imported to p.imported,
            R.string.pwimport_count_duplicates to p.duplicates,
            R.string.pwimport_count_conflicts to p.conflicts,
            R.string.pwimport_count_invalid to p.invalid,
        )) {
            box.addView(countRow(getString(label), n))
        }
        if (state.conflictHosts.isNotEmpty()) {
            var hosts = state.conflictHosts.joinToString(", ")
            val more = state.conflictHostCount - state.conflictHosts.size
            if (more > 0) hosts += " " + getString(R.string.pwimport_conflicts_more, more)
            box.addView(text(getString(R.string.pwimport_conflicts_hosts, hosts), 13f, R.color.nyx_dim))
        }
        content.addView(box)

        val warn = card().apply {
            background = NyxTheme.rounded(this@PasswordImportActivity, palette.surface, palette.danger, 16f, 1.5f)
        }
        warn.addView(text(getString(R.string.pwimport_delete_title), 15f, R.color.nyx_error, bold = true))
        warn.addView(text(getString(R.string.pwimport_delete_warning)))
        if (state.deletable) {
            warn.addView(text(getString(R.string.pwimport_delete_overwrite), 13f, R.color.nyx_dim))
            warn.addView(button(getString(R.string.pwimport_delete), danger = true) { confirmDelete(state.source) })
        } else {
            warn.addView(text(getString(R.string.pwimport_delete_manual), 13f, R.color.nyx_dim))
        }
        content.addView(warn)

        content.addView(
            button(getString(R.string.pwimport_finish)) { finish() }.apply {
                (layoutParams as LinearLayout.LayoutParams).setMargins(dp(16), dp(16), dp(16), 0)
            },
        )
    }

    /** Pastille animée centrée : coche (fini) ou croix (échec). */
    private fun statusBadge(ok: Boolean): View = NyxFeedback.Badge(this, ok).apply {
        layoutParams = LinearLayout.LayoutParams(dp(72), dp(72)).apply {
            gravity = android.view.Gravity.CENTER_HORIZONTAL
            setMargins(0, dp(6), 0, dp(6))
        }
    }

    private fun countRow(label: String, n: Int): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        addView(text(label), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        addView(text(n.toString(), 15f, bold = true).apply { NyxTheme.digits(this, palette, bold = true) })
    }

    private fun confirmDelete(uri: Uri) {
        VaultDialogs.confirm(this, getString(R.string.pwimport_delete_confirm)) {
            PasswordImportJob.deleteSource(this, uri) { ok ->
                if (isFinishing || isDestroyed) return@deleteSource
                if (ok) NyxFeedback.success(content) else NyxFeedback.failure(content)
                if (ok) {
                    // L'écran se ferme : message hors de l'écran (toast du système).
                    NyxToast.show(applicationContext, R.string.pwimport_deleted, long = true)
                    finish()
                } else {
                    NyxToast.show(this, R.string.pwimport_delete_failed, long = true)
                }
            }
        }
    }

    private fun renderFailed(message: String, fresh: Boolean) {
        val box = card()
        box.addView(statusBadge(ok = false))
        if (fresh) NyxFeedback.failure(content)
        box.addView(text(getString(R.string.pwimport_error_title), 17f, R.color.nyx_error, bold = true))
        box.addView(text(message))
        box.addView(button(getString(R.string.pwimport_retry)) {
            PasswordImportJob.reset()
            pick.launch(MIME_TYPES)
        })
        box.addView(NyxUi.textButton(this, getString(R.string.pwimport_finish)) { finish() })
        content.addView(box)
    }

    /** Navigateur guidé : paquet, nom, pastille (initiale(s), couleur), étapes. */
    private data class Browser(
        val pkg: String,
        val name: String,
        val initial: String,
        val color: Int,
        val steps: Int,
    )

    companion object {
        private const val KEY_PENDING = "pending"

        /**
         * Navigateurs guidés, dans l'ordre d'affichage (paquets déclarés dans
         * les `<queries>` du manifeste, sinon invisibles depuis Android 11).
         */
        private val BROWSERS = listOf(
            Browser("com.android.chrome", "Chrome", "C", 0xFF4285F4.toInt(), R.string.pwimport_steps_chrome),
            Browser("com.brave.browser", "Brave", "B", 0xFFFB542B.toInt(), R.string.pwimport_steps_brave),
            Browser("com.opera.browser", "Opera", "O", 0xFFFF1B2D.toInt(), R.string.pwimport_steps_opera),
            Browser("com.opera.gx", "Opera GX", "GX", 0xFFFA1E4E.toInt(), R.string.pwimport_steps_opera),
            Browser("com.microsoft.emmx", "Edge", "E", 0xFF0C8484.toInt(), R.string.pwimport_steps_edge),
            Browser("org.mozilla.firefox", "Firefox", "F", 0xFFFF7139.toInt(), R.string.pwimport_steps_firefox),
            Browser(
                "com.sec.android.app.sbrowser",
                "Samsung Internet",
                "S",
                0xFF6F4BE8.toInt(),
                R.string.pwimport_steps_samsung,
            ),
        )

        /** Types proposés au sélecteur (certains gestionnaires étiquettent mal le CSV). */
        private val MIME_TYPES = arrayOf(
            "text/csv",
            "text/comma-separated-values",
            "application/csv",
            "text/plain",
            "application/octet-stream",
        )
    }
}
