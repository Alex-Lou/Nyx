package io.nyx.browser

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Typeface
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.Editable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextWatcher
import android.text.style.ForegroundColorSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.FileProvider
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Écran « Journal de diagnostic » (Paramètres, avis de plantage) : 500
 * dernières lignes, filtre par niveau et par domaine, recherche ; « Copier »
 * (lignes affichées), « Partager… » (aperçu EXACT du fichier .txt, puis
 * feuille de partage d'Android via [FileProvider]), « Effacer ».
 * Les lignes sont déjà masquées à l'écriture ([NyxLog]) ; le texte partagé
 * est remasqué par Rust par précaution.
 */
class NyxLogActivity : AppCompatActivity() {

    private lateinit var list: TextView
    private lateinit var count: TextView
    private lateinit var levelChip: TextView
    private lateinit var areaChip: TextView
    private lateinit var search: EditText
    private lateinit var scroll: ScrollView
    private var level = ""
    private var area = ""
    private var shown: List<String> = emptyList()
    private val main = Handler(Looper.getMainLooper())
    private val rerender = Runnable { render() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        NyxTheme.track(this)
        val root = NyxUi.root(this)
        root.addView(
            NyxUi.header(this, getString(R.string.log_title), NyxUi.textButton(this, getString(R.string.log_share)) { sharePreview() }),
        )
        val pad = NyxUi.dp(this, 16)

        // Filtres : niveau, domaine, recherche.
        val filters = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(pad - NyxUi.dp(this@NyxLogActivity, 10), 0, pad, 0)
        }
        levelChip = NyxUi.textButton(this, "") { chooseLevel() }
        areaChip = NyxUi.textButton(this, "") { chooseArea() }
        filters.addView(levelChip)
        filters.addView(areaChip)
        root.addView(filters)
        search = EditText(this).apply {
            setHint(R.string.log_search)
            setSingleLine(true)
            imeOptions = EditorInfo.IME_ACTION_SEARCH
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            background = NyxTheme.fieldBackground(context)
            setTextColor(NyxUi.color(this@NyxLogActivity, R.color.nyx_text))
            setHintTextColor(NyxUi.color(this@NyxLogActivity, R.color.nyx_dim))
            setPadding(pad, 0, pad, 0)
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
                override fun afterTextChanged(s: Editable?) {
                    main.removeCallbacks(rerender)
                    main.postDelayed(rerender, 200)
                }
            })
        }
        root.addView(
            search,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, NyxUi.dp(this, 44)).apply {
                setMargins(pad, 0, pad, NyxUi.dp(this@NyxLogActivity, 6))
            },
        )
        count = TextView(this).apply {
            textSize = 12f
            setTextColor(NyxUi.color(this@NyxLogActivity, R.color.nyx_dim))
            setPadding(pad, 0, pad, NyxUi.dp(this@NyxLogActivity, 6))
        }
        root.addView(count)

        list = TextView(this).apply {
            typeface = Typeface.MONOSPACE
            textSize = 11f
            setTextIsSelectable(true)
            setTextColor(NyxUi.color(this@NyxLogActivity, R.color.nyx_text))
            setPadding(pad, NyxUi.dp(this@NyxLogActivity, 8), pad, NyxUi.dp(this@NyxLogActivity, 8))
            setBackgroundColor(NyxUi.color(this@NyxLogActivity, R.color.nyx_surface))
        }
        scroll = ScrollView(this).apply { addView(list) }
        root.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        val actions = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.END
            setPadding(pad, 0, pad, 0)
        }
        actions.addView(NyxUi.textButton(this, getString(R.string.log_copy)) { copy() })
        actions.addView(NyxUi.textButton(this, getString(R.string.log_share)) { sharePreview() })
        actions.addView(NyxUi.textButton(this, getString(R.string.log_clear)) { confirmClear() })
        root.addView(actions)
        setContentView(root)
        updateChips()
        if (savedInstanceState == null && intent.getBooleanExtra(EXTRA_SHARE, false)) {
            root.post { sharePreview() }
        }
    }

    override fun onResume() {
        super.onResume()
        render()
    }

    override fun onDestroy() {
        main.removeCallbacks(rerender)
        super.onDestroy()
    }

    private fun updateChips() {
        val levelLabel = if (level.isEmpty()) getString(R.string.log_all_levels) else levelName(level)
        levelChip.text = getString(R.string.log_chip, levelLabel)
        areaChip.text = getString(R.string.log_chip, if (area.isEmpty()) getString(R.string.log_all_areas) else area)
    }

    private fun levelName(id: String): String = when (id) {
        "erreur" -> getString(R.string.log_level_error)
        "avert" -> getString(R.string.log_level_warning)
        "info" -> getString(R.string.log_level_info)
        else -> getString(R.string.log_level_detail)
    }

    private fun chooseLevel() {
        val ids = listOf("") + NyxLog.LEVEL_IDS
        val labels = ids.map { if (it.isEmpty()) getString(R.string.log_all_levels) else levelName(it) }
        NyxTheme.dialog(this)
            .setTitle(R.string.log_filter_level)
            .setItems(labels.toTypedArray()) { _, which ->
                level = ids[which]
                updateChips()
                render()
            }
            .show()
    }

    private fun chooseArea() {
        val areas = listOf("") + NyxLog.AREAS
        val labels = areas.map { if (it.isEmpty()) getString(R.string.log_all_areas) else it }
        NyxTheme.dialog(this)
            .setTitle(R.string.log_filter_area)
            .setItems(labels.toTypedArray()) { _, which ->
                area = areas[which]
                updateChips()
                render()
            }
            .show()
    }

    /** Lignes filtrées, colorées par niveau, défilées en bas (les plus récentes). */
    private fun render() {
        val all = NyxLog.lines()
        shown = NyxLog.filter(all, level, area, search.text.toString())
        count.text = getString(R.string.log_count, shown.size, all.size)
        if (shown.isEmpty()) {
            list.text = getString(R.string.log_empty)
            return
        }
        val error = NyxUi.color(this, R.color.nyx_error)
        val warn = NyxUi.color(this, R.color.nyx_update)
        val dim = NyxUi.color(this, R.color.nyx_dim)
        val text = SpannableStringBuilder()
        for (line in shown) {
            val start = text.length
            text.append(line).append('\n')
            val color = when (NyxLog.levelOf(line)) {
                "erreur" -> error
                "avert" -> warn
                "detail" -> dim
                else -> 0
            }
            if (color != 0) text.setSpan(ForegroundColorSpan(color), start, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        list.text = text
        scroll.post { scroll.fullScroll(View.FOCUS_DOWN) }
    }

    private fun copy() {
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return
        clipboard.setPrimaryClip(ClipData.newPlainText(getString(R.string.log_title), shown.joinToString("\n")))
        NyxToast.show(this, R.string.log_copied)
    }

    private fun version(): String = try {
        packageManager.getPackageInfo(packageName, 0).versionName.orEmpty()
    } catch (e: Exception) {
        "?"
    }

    /** Aperçu exact du fichier, puis partage (ou copie). */
    private fun sharePreview() {
        val exported = NyxLog.exportText(version())
        val pad = NyxUi.dp(this, 20)
        val body = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, NyxUi.dp(this@NyxLogActivity, 8), pad, 0)
        }
        body.addView(TextView(this).apply {
            setText(R.string.log_share_note)
            textSize = 13f
            setTextColor(NyxUi.color(this@NyxLogActivity, R.color.nyx_dim))
            setPadding(0, 0, 0, NyxUi.dp(this@NyxLogActivity, 8))
        })
        body.addView(
            ScrollView(this).apply {
                addView(TextView(this@NyxLogActivity).apply {
                    this.text = exported
                    typeface = Typeface.MONOSPACE
                    textSize = 10f
                    setTextIsSelectable(true)
                    setTextColor(NyxUi.color(this@NyxLogActivity, R.color.nyx_text))
                })
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, NyxUi.dp(this, 320)),
        )
        NyxTheme.dialog(this)
            .setTitle(R.string.log_share_title)
            .setView(body)
            .setPositiveButton(R.string.log_share) { _, _ -> shareFile(exported) }
            .setNeutralButton(R.string.log_copy) { _, _ ->
                val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                clipboard?.setPrimaryClip(ClipData.newPlainText(getString(R.string.log_title), exported))
                NyxToast.show(this, R.string.log_copied)
            }
            .setNegativeButton(android.R.string.cancel, null)
            .show()
    }

    /** Fichier .txt temporaire (cache privé), partagé en lecture seule. */
    private fun shareFile(text: String) {
        try {
            val dir = File(cacheDir, SHARE_DIR).apply { mkdirs() }
            dir.listFiles()?.forEach { it.delete() }
            val day = SimpleDateFormat("yyyy-MM-dd", Locale.ROOT).format(Date())
            val file = File(dir, "nyx-journal-$day.txt")
            file.writeText(text, Charsets.UTF_8)
            val uri = FileProvider.getUriForFile(this, "$packageName$AUTHORITY_SUFFIX", file)
            val send = Intent(Intent.ACTION_SEND).apply {
                type = "text/plain"
                putExtra(Intent.EXTRA_STREAM, uri)
                putExtra(Intent.EXTRA_SUBJECT, getString(R.string.log_title))
                clipData = ClipData.newRawUri(file.name, uri)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            startActivity(Intent.createChooser(send, getString(R.string.log_share_title)))
            NyxLog.i(NyxLog.JOURNAL, "Journal partagé (${text.length} caractères)")
        } catch (e: Exception) {
            NyxLog.e(NyxLog.JOURNAL, "Partage impossible : ${e.javaClass.simpleName}")
            NyxToast.show(this, R.string.log_share_failed)
        }
    }

    private fun confirmClear() {
        NyxTheme.dialog(this)
            .setTitle(R.string.log_clear_title)
            .setMessage(R.string.log_clear_message)
            .setPositiveButton(R.string.log_clear) { _, _ ->
                NyxLog.clear()
                render()
            }
            .setNegativeButton(android.R.string.cancel, null)
            .show()
    }

    companion object {
        /** Ouvrir directement l'aperçu du partage (Paramètres). */
        const val EXTRA_SHARE = "io.nyx.browser.extra.LOG_SHARE"
        /** Sous-dossier du cache partagé par le [FileProvider] (`res/xml/nyx_log_paths.xml`). */
        private const val SHARE_DIR = "journal"
        /** Autorité du [FileProvider] : `io.nyx.browser.journal` (manifeste). */
        private const val AUTHORITY_SUFFIX = ".journal"
    }
}
