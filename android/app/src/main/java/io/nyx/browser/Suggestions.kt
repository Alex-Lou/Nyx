package io.nyx.browser

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.RippleDrawable
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.text.TextUtils
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.graphics.ColorUtils
import androidx.core.widget.doAfterTextChanged
import org.json.JSONArray
import org.json.JSONException
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger

/**
 * Suggestions de la barre d'adresse : liste déroulante sous la barre,
 * par-dessus la page ([host]), aux couleurs de [NyxTheme] (carte arrondie
 * comme [NyxMenu]).
 *
 * • Locales : favoris et historique du coffre qui contiennent le texte
 *   tapé (`NyxVault.suggestJson`, recherche bornée et classée en Rust).
 * • Distantes, facultatives : recherches proposées par DuckDuckGo
 *   ([remoteEnabled], coupé par défaut) — jamais en navigation privée,
 *   jamais pour une adresse ou un texte qui ressemble à un mot de passe
 *   ([remoteAllowed]), sans cookie ni identifiant.
 *
 * Au plus [MAX_ROWS] lignes : toucher une ligne y va ([onPick]), la flèche
 * recopie la suggestion dans le champ. Requêtes regroupées ([DEBOUNCE_MS]),
 * hors du thread UI, les réponses périmées sont jetées (numéro de
 * génération) et l'appel réseau en cours est coupé. [dismiss] en `onPause`,
 * [release] en `onDestroy` : rien ne survit à l'écran.
 */
class Suggestions(
    private val context: Context,
    private val field: EditText,
    private val host: FrameLayout,
    private val isPrivate: () -> Boolean,
    private val onPick: (String) -> Unit,
) {
    private enum class Kind { BOOKMARK, HISTORY, SEARCH }

    /** Une ligne ; [value] est ce qui est chargé ou recopié. */
    private class Row(val kind: Kind, val title: String, val url: String) {
        val value: String get() = if (kind == Kind.SEARCH) title else url
    }

    private val main = Handler(Looper.getMainLooper())
    private val density = context.resources.displayMetrics.density
    private fun dp(v: Int): Int = (v * density + 0.5f).toInt()

    /** Génération de la requête en cours : toute réponse plus ancienne est jetée. */
    private val generation = AtomicInteger()

    /** Dernières lignes reçues, avec la génération qui les a produites. */
    private var local: List<Row> = emptyList()
    private var localGen = -1
    private var remote: List<Row> = emptyList()
    private var remoteGen = -1

    /** Appel DuckDuckGo en cours (coupé si le texte change). */
    @Volatile private var connection: HttpURLConnection? = null

    private var card: ScrollView? = null
    private var list: LinearLayout? = null
    private var released = false

    private val query = Runnable { start() }

    init {
        field.doAfterTextChanged { onTextChanged() }
    }

    val isShowing: Boolean get() = card?.visibility == View.VISIBLE

    /**
     * Barre d'adresse en bas (cf. [ToolbarLayout]) : la liste s'ouvre vers
     * le haut, collée au bas de la zone des pages.
     */
    var fromBottom: Boolean = false

    /** Texte modifié : nouvelle requête après [DEBOUNCE_MS], ou fermeture. */
    private fun onTextChanged() {
        if (released) return
        main.removeCallbacks(query)
        if (!field.hasFocus() || field.text.isNullOrBlank()) {
            dismiss()
            return
        }
        main.postDelayed(query, DEBOUNCE_MS)
    }

    private fun start() {
        val text = field.text?.toString().orEmpty().trim()
        if (released || !field.hasFocus() || text.isEmpty() || text.length > MAX_QUERY) {
            dismiss()
            return
        }
        val gen = generation.incrementAndGet()
        cancelRemote()
        val wantRemote = !isPrivate() && remoteEnabled(context) && remoteAllowed(text)
        val localLimit = if (wantRemote) LOCAL_WITH_REMOTE else MAX_ROWS
        localIo.execute {
            if (gen != generation.get()) return@execute
            val rows = readLocal(text, localLimit)
            main.post {
                if (gen != generation.get() || released) return@post
                local = rows
                localGen = gen
                render()
            }
        }
        if (!wantRemote) return
        remoteIo.execute {
            if (gen != generation.get()) return@execute
            val rows = fetchRemote(text, gen)
            main.post {
                if (gen != generation.get() || released) return@post
                remote = rows
                remoteGen = gen
                render()
            }
        }
    }

    /** Ferme la liste et oublie toute requête en cours. */
    fun dismiss() {
        main.removeCallbacks(query)
        generation.incrementAndGet()
        cancelRemote()
        local = emptyList()
        remote = emptyList()
        localGen = -1
        remoteGen = -1
        card?.visibility = View.GONE
    }

    /** Écran détruit : liste retirée, plus aucun rappel. */
    fun release() {
        released = true
        dismiss()
        card?.let { host.removeView(it) }
        card = null
        list = null
    }

    private fun cancelRemote() {
        val c = connection ?: return
        connection = null
        try {
            c.disconnect()
        } catch (e: RuntimeException) {
            // Déjà fermée.
        }
    }

    // ── Sources ──────────────────────────────────────────────────────────

    /** Fil dédié : favoris et historique du coffre (vide s'il est fermé). */
    private fun readLocal(text: String, limit: Int): List<Row> {
        if (!VaultRepo.isOpen) return emptyList()
        val json = try {
            NyxVault.suggestJson(text, limit).orEmpty()
        } catch (e: UnsatisfiedLinkError) {
            return emptyList()
        }
        if (json.isEmpty()) return emptyList()
        return try {
            val arr = JSONArray(json)
            (0 until minOf(arr.length(), MAX_ROWS)).mapNotNull { i ->
                val o = arr.optJSONObject(i) ?: return@mapNotNull null
                val url = o.optString("url")
                if (url.isEmpty()) return@mapNotNull null
                val kind = if (o.optString("kind") == "bookmark") Kind.BOOKMARK else Kind.HISTORY
                Row(kind, o.optString("title"), url)
            }
        } catch (e: JSONException) {
            Log.w(TAG, "Suggestions locales illisibles", e)
            emptyList()
        }
    }

    /**
     * Fil dédié : recherches proposées par DuckDuckGo (`/ac/?type=list`,
     * réponse `["texte", ["suggestion", …]]`). Délais courts, réponse
     * bornée ; toute erreur = aucune suggestion.
     */
    private fun fetchRemote(text: String, gen: Int): List<Row> {
        val conn = try {
            URL(REMOTE_URL + Uri.encode(text) + "&type=list").openConnection() as HttpURLConnection
        } catch (e: IOException) {
            return emptyList()
        }
        connection = conn
        return try {
            conn.connectTimeout = TIMEOUT_MS
            conn.readTimeout = TIMEOUT_MS
            conn.useCaches = false
            conn.instanceFollowRedirects = false
            conn.setRequestProperty("Accept", "application/json")
            if (gen != generation.get() || conn.responseCode != HttpURLConnection.HTTP_OK) {
                emptyList()
            } else {
                parseRemote(conn.inputStream.use { readCapped(it) }, text)
            }
        } catch (e: IOException) {
            emptyList()
        } catch (e: JSONException) {
            emptyList()
        } catch (e: RuntimeException) {
            // Connexion coupée par cancelRemote, SecurityException…
            emptyList()
        } finally {
            if (connection === conn) connection = null
            conn.disconnect()
        }
    }

    private fun parseRemote(body: String, text: String): List<Row> {
        val phrases = JSONArray(body).optJSONArray(1) ?: return emptyList()
        val rows = ArrayList<Row>()
        for (i in 0 until phrases.length()) {
            val phrase = phrases.optString(i).trim()
            if (phrase.isEmpty() || phrase.length > MAX_QUERY || phrase.equals(text, ignoreCase = true)) continue
            rows.add(Row(Kind.SEARCH, phrase, ""))
            if (rows.size >= MAX_ROWS) break
        }
        return rows
    }

    private fun readCapped(input: InputStream): String {
        val out = ByteArrayOutputStream()
        val buf = ByteArray(4096)
        while (out.size() < MAX_BYTES) {
            val n = input.read(buf)
            if (n < 0) break
            out.write(buf, 0, minOf(n, MAX_BYTES - out.size()))
        }
        return out.toString("UTF-8")
    }

    // ── Liste ────────────────────────────────────────────────────────────

    /** Lignes locales d'abord, puis recherches distantes de la même requête. */
    private fun render() {
        if (released || !field.hasFocus()) return
        val rows = ArrayList<Row>(MAX_ROWS)
        rows.addAll(local)
        if (remoteGen == localGen) {
            for (r in remote) {
                if (rows.size >= MAX_ROWS) break
                rows.add(r)
            }
        }
        if (rows.isEmpty()) {
            card?.visibility = View.GONE
            return
        }
        val p = NyxTheme.of(context)
        val (sheet, content) = ensureCard()
        sheet.background = NyxTheme.rounded(context, p.surface, p.line, 18f)
        content.removeAllViews()
        for (row in rows.take(MAX_ROWS)) content.addView(rowView(row, p))
        place(sheet)
        fitHeight(sheet, content)
        if (sheet.visibility != View.VISIBLE) {
            sheet.visibility = View.VISIBLE
            // Au-dessus de la WebView, ajoutée après la liste.
            sheet.bringToFront()
        }
    }

    private fun ensureCard(): Pair<ScrollView, LinearLayout> {
        val existing = card
        val content = list
        if (existing != null && content != null) return existing to content
        val rows = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(4), 0, dp(4))
        }
        val sheet = ScrollView(context).apply {
            isVerticalScrollBarEnabled = false
            overScrollMode = View.OVER_SCROLL_NEVER
            elevation = dp(8).toFloat()
            outlineProvider = ViewOutlineProvider.BACKGROUND
            clipToOutline = true
            visibility = View.GONE
            contentDescription = context.getString(R.string.cd_suggestions)
            addView(rows)
        }
        host.addView(
            sheet,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP).apply {
                setMargins(dp(8), dp(6), dp(8), 0)
            },
        )
        card = sheet
        list = rows
        return sheet to rows
    }

    /** Sous la barre (en haut) ou au-dessus d'elle (en bas). */
    private fun place(sheet: ScrollView) {
        val lp = sheet.layoutParams as FrameLayout.LayoutParams
        val gravity = if (fromBottom) Gravity.BOTTOM else Gravity.TOP
        if (lp.gravity == gravity) return
        lp.gravity = gravity
        lp.setMargins(dp(8), if (fromBottom) 0 else dp(6), dp(8), if (fromBottom) dp(6) else 0)
        sheet.layoutParams = lp
    }

    /** Hauteur naturelle, bornée à la place laissée par le clavier. */
    private fun fitHeight(sheet: ScrollView, content: LinearLayout) {
        val lp = sheet.layoutParams as FrameLayout.LayoutParams
        val available = host.height - lp.topMargin - lp.bottomMargin - dp(8)
        val width = host.width - lp.leftMargin - lp.rightMargin
        var height = ViewGroup.LayoutParams.WRAP_CONTENT
        if (available > 0 && width > 0) {
            content.measure(
                View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED),
            )
            if (content.measuredHeight > available) height = available
        }
        if (lp.height != height) {
            lp.height = height
            sheet.layoutParams = lp
        }
    }

    private fun rowView(row: Row, p: NyxPalette): View {
        val title = row.title.ifBlank { row.url }
        val subtitle = when {
            row.kind == Kind.SEARCH -> context.getString(R.string.suggest_remote_source)
            row.title.isBlank() -> ""
            else -> row.url
        }
        val line = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(52)
            setPadding(dp(14), dp(4), dp(4), dp(4))
            isClickable = true
            isFocusable = true
            contentDescription = if (subtitle.isEmpty()) title else "$title, $subtitle"
            background = RippleDrawable(
                ColorStateList.valueOf(ColorUtils.setAlphaComponent(p.text, 0x26)),
                null,
                ColorDrawable(Color.WHITE),
            )
            setOnClickListener { pick(row) }
        }
        line.addView(
            ImageView(context).apply {
                setImageResource(
                    when (row.kind) {
                        Kind.BOOKMARK -> R.drawable.ic_bookmark
                        Kind.HISTORY -> R.drawable.ic_history
                        Kind.SEARCH -> R.drawable.ic_search
                    },
                )
                imageTintList = ColorStateList.valueOf(if (row.kind == Kind.BOOKMARK) p.accent else p.icon)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },
            LinearLayout.LayoutParams(dp(20), dp(20)).apply { marginEnd = dp(14) },
        )
        val texts = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        texts.addView(
            TextView(context).apply {
                text = title
                textSize = 15f
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                setTextColor(p.text)
                NyxTheme.font(this, p)
            },
        )
        if (subtitle.isNotEmpty()) {
            texts.addView(
                TextView(context).apply {
                    text = subtitle
                    textSize = 12f
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.MIDDLE
                    setTextColor(p.muted)
                    NyxTheme.font(this, p)
                },
            )
        }
        line.addView(texts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        line.addView(
            ImageButton(context).apply {
                setImageResource(R.drawable.ic_arrow_fill)
                imageTintList = ColorStateList.valueOf(p.text2)
                contentDescription = context.getString(R.string.suggest_fill, row.value)
                setBackgroundResource(android.R.color.transparent)
                setOnClickListener { fill(row) }
            },
            LinearLayout.LayoutParams(dp(44), dp(44)),
        )
        return line
    }

    /** Ligne touchée : on y va. */
    private fun pick(row: Row) {
        val value = row.value
        dismiss()
        onPick(value)
    }

    /** Flèche : la suggestion remplit le champ (nouvelle recherche à partir d'elle). */
    private fun fill(row: Row) {
        field.setText(row.value)
        field.setSelection(field.length())
    }

    companion object {
        private const val TAG = "NyxSuggest"
        private const val PREFS = "nyx_prefs"
        private const val KEY_REMOTE = "suggest_remote"

        /** Lignes affichées au plus. */
        const val MAX_ROWS = 6

        /** Lignes locales au plus quand des recherches distantes suivent. */
        private const val LOCAL_WITH_REMOTE = 4

        private const val DEBOUNCE_MS = 120L
        private const val MAX_QUERY = 200
        private const val TIMEOUT_MS = 1500
        private const val MAX_BYTES = 32 * 1024
        private const val REMOTE_URL = "https://duckduckgo.com/ac/?q="

        /** Un fil par source : le réseau ne retarde jamais les suggestions locales. */
        private val localIo: ExecutorService = Executors.newSingleThreadExecutor { r ->
            Thread(r, "nyx-suggest").apply { priority = Thread.MIN_PRIORITY }
        }
        private val remoteIo: ExecutorService = Executors.newSingleThreadExecutor { r ->
            Thread(r, "nyx-suggest-net").apply { priority = Thread.MIN_PRIORITY }
        }

        private fun prefs(context: Context) =
            context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

        /** Suggestions DuckDuckGo : coupées par défaut. */
        fun remoteEnabled(context: Context): Boolean = prefs(context).getBoolean(KEY_REMOTE, false)

        fun setRemoteEnabled(context: Context, on: Boolean) {
            prefs(context).edit().putBoolean(KEY_REMOTE, on).apply()
        }

        private val SCHEME = Regex("^[a-z][a-z0-9+.-]*:", RegexOption.IGNORE_CASE)
        private val DOMAIN = Regex("^[\\p{L}\\p{N}-]+(\\.[\\p{L}\\p{N}-]+)*\\.\\p{L}{2,}(:\\d+)?([/?#].*)?$")
        private val IPV4 = Regex("^\\d{1,3}(\\.\\d{1,3}){3}")

        /**
         * Texte qui peut partir chez DuckDuckGo : ni adresse (schéma,
         * domaine, IP, `localhost`, e-mail), ni mot de passe probable (un
         * seul mot d'au moins 8 caractères mêlant au moins trois familles :
         * minuscules, majuscules, chiffres, symboles), ni trop court ou long.
         */
        fun remoteAllowed(text: String): Boolean {
            val t = text.trim()
            if (t.length < 2 || t.length > 80) return false
            if (t.contains("://") || SCHEME.containsMatchIn(t) && !t.contains(' ')) return false
            if (t.contains(' ')) return true
            val lower = t.lowercase()
            if (lower.startsWith("www.") || lower.startsWith("localhost") || t.contains('@') || t.contains('/')) return false
            if (DOMAIN.matches(t) || IPV4.containsMatchIn(t)) return false
            if (t.length >= 8) {
                var families = 0
                if (t.any { it.isLowerCase() }) families++
                if (t.any { it.isUpperCase() }) families++
                if (t.any { it.isDigit() }) families++
                if (t.any { !it.isLetterOrDigit() }) families++
                if (families >= 3) return false
            }
            return true
        }
    }
}
