package io.nyx.browser

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Paint
import android.graphics.Typeface
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.SpannableString
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.view.View
import android.view.ViewGroup
import android.util.TypedValue
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity

/**
 * « Voir le code source » : instantané en lecture seule du DOM
 * (`document.documentElement.outerHTML`, ≤ 2 Mio de caractères), police à
 * chasse fixe, numéros de ligne, défilement horizontal, coloration
 * (balises, attributs, valeurs, commentaires) calculée par Rust
 * (`NyxCore.highlightHtml`, hors du thread UI). « Copier » seulement.
 *
 * Les lignes très longues (HTML minifié) sont coupées en segments de
 * [CHUNK] caractères ; la vue reste une `ListView` (aucune mise en page
 * de 2 Mio d'un bloc).
 */
class SourceActivity : AppCompatActivity() {

    private class Row(val line: Int, val start: Int, val end: Int)

    private var source: String = ""
    private var rows: List<Row> = emptyList()
    private var spans: IntArray = IntArray(0)
    private lateinit var adapter: SourceAdapter
    private val main = Handler(Looper.getMainLooper())

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Instantané à usage unique : pas de recréation, thème relu à la prochaine ouverture.
        NyxTheme.track(this) {}
        val snapshot = pending
        pending = null
        if (snapshot == null) {
            // Processus recréé : l'instantané n'existe plus.
            finish()
            return
        }
        source = snapshot.html

        val root = NyxUi.root(this)
        root.addView(
            NyxUi.header(
                this,
                getString(R.string.source_title),
                NyxUi.textButton(this, getString(R.string.source_copy)) { copy() },
            ),
        )
        root.addView(TextView(this).apply {
            val size = getString(R.string.source_size, source.length)
            text = if (snapshot.truncated) "${snapshot.url}\n$size · ${getString(R.string.source_truncated)}" else "${snapshot.url}\n$size"
            textSize = 12f
            maxLines = 2
            setTextColor(NyxUi.color(this@SourceActivity, R.color.nyx_dim))
            val pad = NyxUi.dp(this@SourceActivity, 16)
            setPadding(pad, 0, pad, NyxUi.dp(this@SourceActivity, 8))
        })

        val textSizePx = resources.getDimension(R.dimen.code_text_size)
        val paint = Paint().apply {
            typeface = Typeface.MONOSPACE
            textSize = textSizePx
        }
        val charWidth = paint.measureText("M")

        rows = splitRows(source)
        val digits = (rows.lastOrNull()?.line ?: 1).toString().length
        val gutter = (charWidth * (digits + 2)).toInt()
        val longest = rows.maxOfOrNull { it.end - it.start } ?: 0
        val width = gutter + (charWidth * (longest + 2)).toInt() + NyxUi.dp(this, 16)

        adapter = SourceAdapter(textSizePx, gutter)
        val list = ListView(this).apply {
            this.adapter = this@SourceActivity.adapter
            divider = null
            setBackgroundColor(NyxUi.color(this@SourceActivity, R.color.nyx_void))
        }
        // HorizontalScrollView mesure son enfant en largeur libre : le cadre
        // intermédiaire impose à la liste la largeur de la plus longue ligne.
        val frame = FrameLayout(this).apply {
            addView(list, FrameLayout.LayoutParams(maxOf(width, resources.displayMetrics.widthPixels), ViewGroup.LayoutParams.MATCH_PARENT))
        }
        val horizontal = HorizontalScrollView(this).apply {
            addView(frame, ViewGroup.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.MATCH_PARENT))
        }
        root.addView(horizontal, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        setContentView(root)

        // Coloration hors du thread UI ; la vue s'affiche aussitôt en clair.
        val text = source
        Thread({
            val result = NyxCore.safeHighlight(text)
            main.post {
                if (!isDestroyed) {
                    spans = result
                    adapter.notifyDataSetChanged()
                }
            }
        }, "nyx-highlight").start()
    }

    private fun splitRows(text: String): List<Row> {
        val out = ArrayList<Row>()
        var line = 1
        var start = 0
        while (start <= text.length) {
            var end = text.indexOf('\n', start)
            if (end < 0) end = text.length
            var s = start
            var first = true
            do {
                val e = minOf(end, s + CHUNK)
                out.add(Row(if (first) line else 0, s, e))
                first = false
                s = e
            } while (s < end)
            line++
            start = end + 1
        }
        return out
    }

    private fun copy() {
        val text = if (source.length > MAX_COPY) source.substring(0, MAX_COPY) else source
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        try {
            cm.setPrimaryClip(ClipData.newPlainText(getString(R.string.source_title), text))
            val msg = if (text.length < source.length) getString(R.string.source_copied_partial, MAX_COPY) else getString(R.string.source_copied)
            Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
        } catch (e: RuntimeException) {
            Toast.makeText(this, R.string.source_copy_failed, Toast.LENGTH_SHORT).show()
        }
    }

    /** Premier span dont la fin dépasse [pos] (spans triés, disjoints). */
    private fun firstSpanAfter(pos: Int): Int {
        var lo = 0
        var hi = spans.size / 3
        while (lo < hi) {
            val mid = (lo + hi) ushr 1
            if (spans[mid * 3 + 1] <= pos) lo = mid + 1 else hi = mid
        }
        return lo
    }

    private fun colorFor(kind: Int): Int = NyxUi.color(
        this,
        when (kind) {
            0 -> R.color.code_tag
            1 -> R.color.code_attr
            2 -> R.color.code_value
            else -> R.color.code_comment
        },
    )

    private inner class SourceAdapter(private val textSizePx: Float, private val gutter: Int) : BaseAdapter() {
        private val tagColor = colorFor(0)
        private val attrColor = colorFor(1)
        private val valueColor = colorFor(2)
        private val commentColor = colorFor(3)

        override fun getCount(): Int = rows.size
        override fun getItem(position: Int): Any = rows[position]
        override fun getItemId(position: Int): Long = position.toLong()

        override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
            val row = (convertView as? LinearLayout) ?: newRow()
            val number = row.getChildAt(0) as TextView
            val code = row.getChildAt(1) as TextView
            val r = rows[position]
            number.text = if (r.line > 0) r.line.toString() else "↪"
            val chunk = SpannableString(source.substring(r.start, r.end))
            var i = firstSpanAfter(r.start)
            while (i * 3 < spans.size && spans[i * 3] < r.end) {
                val s = maxOf(spans[i * 3], r.start) - r.start
                val e = minOf(spans[i * 3 + 1], r.end) - r.start
                if (e > s) {
                    val color = when (spans[i * 3 + 2]) {
                        0 -> tagColor
                        1 -> attrColor
                        2 -> valueColor
                        else -> commentColor
                    }
                    chunk.setSpan(ForegroundColorSpan(color), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                i++
            }
            code.text = chunk
            return row
        }

        private fun newRow(): LinearLayout = LinearLayout(this@SourceActivity).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(TextView(this@SourceActivity).apply {
                typeface = Typeface.MONOSPACE
                setTextSize(TypedValue.COMPLEX_UNIT_PX, textSizePx)
                gravity = android.view.Gravity.END
                setPadding(0, 0, NyxUi.dp(this@SourceActivity, 8), 0)
                setTextColor(NyxUi.color(this@SourceActivity, R.color.nyx_dim))
            }, LinearLayout.LayoutParams(gutter, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(TextView(this@SourceActivity).apply {
                typeface = Typeface.MONOSPACE
                setTextSize(TypedValue.COMPLEX_UNIT_PX, textSizePx)
                setHorizontallyScrolling(true)
                maxLines = 1
                setTextColor(NyxUi.color(this@SourceActivity, R.color.nyx_text))
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
    }

    private class Snapshot(val url: String, val html: String, val truncated: Boolean)

    companion object {
        /** Segment maximal d'une ligne affichée (HTML minifié). */
        private const val CHUNK = 400

        /** Presse-papiers : une transaction binder plafonne vers 1 Mo. */
        private const val MAX_COPY = 200_000

        /**
         * Instantané passé à l'activité (trop gros pour un extra d'Intent :
         * limite binder). Consommé une fois dans `onCreate`.
         */
        private var pending: Snapshot? = null

        fun open(context: Context, url: String, html: String, truncated: Boolean) {
            pending = Snapshot(url, html, truncated)
            context.startActivity(Intent(context, SourceActivity::class.java))
        }
    }
}
