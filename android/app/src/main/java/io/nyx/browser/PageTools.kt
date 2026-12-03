package io.nyx.browser

import android.graphics.Typeface
import android.text.format.DateFormat
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import com.google.android.material.bottomsheet.BottomSheetBehavior
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.chip.Chip
import com.google.android.material.chip.ChipGroup
import java.util.Date

/**
 * Outils de lecture d'une page, partagés par les onglets et les applis
 * web : « Voir le code source » (instantané du DOM, [SourceActivity]) et
 * « Console (lecture seule) » ([ConsoleLog], aucune évaluation de code).
 */
object PageTools {
    /** Instantané plafonné à 2 Mio de caractères (affichage et mémoire). */
    const val MAX_SOURCE_CHARS = 2 * 1024 * 1024

    private val SNAPSHOT_JS = """
        (function(){
          var d=document.documentElement; if(!d) return '';
          var dt=document.doctype, pre='';
          if(dt){ pre='<!DOCTYPE '+dt.name+(dt.publicId?' PUBLIC "'+dt.publicId+'"':'')+(dt.systemId?' "'+dt.systemId+'"':'')+'>\n'; }
          var h=pre+d.outerHTML;
          return h.length>$MAX_SOURCE_CHARS ? h.slice(0,$MAX_SOURCE_CHARS) : h;
        })()
    """.trimIndent()

    fun viewSource(activity: AppCompatActivity, webView: WebView, url: String) {
        try {
            webView.evaluateJavascript(SNAPSHOT_JS) { result ->
                if (activity.isFinishing || activity.isDestroyed) return@evaluateJavascript
                val html = WebAppInstaller.decodeJsString(result)
                if (html.isNullOrEmpty()) {
                    Toast.makeText(activity, R.string.source_failed, Toast.LENGTH_SHORT).show()
                } else {
                    SourceActivity.open(activity, url, html, truncated = html.length >= MAX_SOURCE_CHARS)
                }
            }
        } catch (e: RuntimeException) {
            Toast.makeText(activity, R.string.source_failed, Toast.LENGTH_SHORT).show()
        }
    }

    // ── Console ───────────────────────────────────────────────────────────

    private enum class Filter { ALL, ERRORS, WARNINGS, INFOS }

    fun showConsole(activity: AppCompatActivity, log: ConsoleLog, title: String) {
        val dialog = BottomSheetDialog(NyxTheme.ui(activity))
        val pad = NyxUi.dp(activity, 16)
        var filter = Filter.ALL

        val list = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        fun render() {
            list.removeAllViews()
            val entries = log.snapshot().filter {
                when (filter) {
                    Filter.ALL -> true
                    Filter.ERRORS -> it.level == ConsoleLog.Level.ERROR
                    Filter.WARNINGS -> it.level == ConsoleLog.Level.WARNING
                    Filter.INFOS -> it.level == ConsoleLog.Level.INFO || it.level == ConsoleLog.Level.DEBUG
                }
            }
            if (entries.isEmpty()) {
                list.addView(NyxUi.placeholder(activity, activity.getString(R.string.console_empty)))
                return
            }
            for (e in entries.asReversed()) list.addView(entryView(activity, e))
        }

        val header = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(pad, pad, NyxUi.dp(activity, 4), 0)
            addView(
                NyxUi.twoLines(activity, activity.getString(R.string.menu_console), title),
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            addView(NyxUi.textButton(activity, activity.getString(R.string.console_clear)) {
                log.clear()
                render()
            })
        }

        val chips = ChipGroup(activity).apply {
            isSingleSelection = true
            isSelectionRequired = true
            setPadding(pad, 0, pad, 0)
        }
        val labels = listOf(
            Filter.ALL to R.string.console_all,
            Filter.ERRORS to R.string.console_errors,
            Filter.WARNINGS to R.string.console_warnings,
            Filter.INFOS to R.string.console_infos,
        )
        for ((f, label) in labels) {
            chips.addView(Chip(activity).apply {
                id = View.generateViewId()
                text = activity.getString(label)
                isCheckable = true
                isChecked = f == Filter.ALL
                setOnClickListener {
                    filter = f
                    render()
                }
            })
        }

        val note = TextView(activity).apply {
            text = activity.getString(R.string.console_note, ConsoleLog.CAPACITY)
            textSize = 11f
            setTextColor(NyxUi.color(activity, R.color.nyx_dim))
            setPadding(pad, 0, pad, NyxUi.dp(activity, 4))
        }

        val column = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(NyxUi.color(activity, R.color.nyx_surface))
            addView(header)
            addView(chips)
            addView(note)
            addView(
                ScrollView(activity).apply { addView(list) },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, consoleHeight(activity)),
            )
        }
        render()
        dialog.setContentView(column)
        dialog.behavior.state = BottomSheetBehavior.STATE_EXPANDED
        dialog.behavior.skipCollapsed = true
        dialog.show()
    }

    /** ~70 % de la hauteur : la liste défile, l'en-tête reste visible. */
    private fun consoleHeight(activity: AppCompatActivity): Int =
        (activity.resources.displayMetrics.heightPixels * 0.7f).toInt()

    private fun entryView(activity: AppCompatActivity, e: ConsoleLog.Entry): View {
        val (color, tag) = when (e.level) {
            ConsoleLog.Level.ERROR -> R.color.nyx_error to "ERR"
            ConsoleLog.Level.WARNING -> R.color.console_warning to "WARN"
            ConsoleLog.Level.INFO -> R.color.nyx_text to "INFO"
            ConsoleLog.Level.DEBUG -> R.color.nyx_dim to "DBG"
        }
        val pad = NyxUi.dp(activity, 16)
        val time = DateFormat.format("HH:mm:ss", Date(e.time))
        return LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, NyxUi.dp(activity, 6), pad, NyxUi.dp(activity, 6))
            addView(TextView(activity).apply {
                text = "$time  $tag  ${e.message}"
                textSize = 12f
                typeface = Typeface.MONOSPACE
                setTextColor(NyxUi.color(activity, color))
                setTextIsSelectable(true)
            })
            if (e.source.isNotEmpty()) {
                addView(TextView(activity).apply {
                    text = e.source
                    textSize = 10f
                    typeface = Typeface.MONOSPACE
                    maxLines = 1
                    ellipsize = android.text.TextUtils.TruncateAt.START
                    setTextColor(NyxUi.color(activity, R.color.nyx_dim))
                })
            }
        }
    }
}
