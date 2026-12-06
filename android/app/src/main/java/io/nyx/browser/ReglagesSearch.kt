package io.nyx.browser

import android.animation.ObjectAnimator
import android.animation.ValueAnimator
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.drawable.ColorDrawable
import android.os.Handler
import android.os.Looper
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.graphics.ColorUtils
import androidx.core.widget.doAfterTextChanged
import org.json.JSONException
import org.json.JSONObject

/**
 * Recherche en haut des Paramètres : mots tapés → `nyx_core::reglages`
 * (titres, descriptions, synonymes français, accents et casse ignorés),
 * via [NyxCore.safeSettingsSearch].
 *
 * Réglages trouvés : catégories correspondantes seules et ouvertes,
 * réglages mis en évidence, liste en tête ; un toucher fait défiler
 * jusqu'au réglage et l'éclaire brièvement.
 *
 * Mots de passe : seulement coffre ouvert. Rust reçoit les identifiants
 * SANS mot de passe (`NyxVault.passwordsJson` : id, site, nom) et ne
 * cherche que dans le site et le nom ; un toucher ouvre l'identifiant
 * dans la bibliothèque ([LibraryActivity], mode mots de passe). Coffre
 * verrouillé : « Déverrouillez le coffre… ».
 *
 * [anchors] : identifiant de l'index → vue du réglage.
 */
class ReglagesSearch(
    private val activity: Activity,
    private val accordion: ReglagesAccordion,
    private val anchors: Map<String, View>,
    private val scroll: ScrollView,
    private val content: View,
) {
    private val palette = NyxTheme.of(activity)
    private val handler = Handler(Looper.getMainLooper())
    private var pending: Runnable? = null
    private val marked = mutableListOf<View>()
    private fun dp(v: Int) = NyxUi.dp(activity, v)

    private val field = EditText(activity)
    private val clear = ImageButton(activity)

    /** Barre de recherche (hors défilement, toujours visible). */
    val bar: View = buildBar()

    /** Résultats, en tête du contenu défilant. */
    val results: LinearLayout = LinearLayout(activity).apply {
        orientation = LinearLayout.VERTICAL
        visibility = View.GONE
        background = NyxTheme.rounded(activity, palette.surface, palette.line, 16f)
        setPadding(dp(6), dp(6), dp(6), dp(6))
    }

    private fun buildBar(): View {
        val p = palette
        val box = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = NyxTheme.fieldBackground(activity, p)
            setPadding(dp(14), 0, dp(4), 0)
        }
        box.addView(
            android.widget.ImageView(activity).apply {
                setImageResource(R.drawable.ic_search)
                imageTintList = android.content.res.ColorStateList.valueOf(p.muted)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },
            LinearLayout.LayoutParams(dp(20), dp(20)).apply { marginEnd = dp(10) },
        )
        field.apply {
            setHint(R.string.reglages_search_hint)
            contentDescription = activity.getString(R.string.reglages_search_hint)
            setSingleLine(true)
            textSize = 15f
            background = null
            setPadding(0, 0, 0, 0)
            inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            imeOptions = EditorInfo.IME_ACTION_SEARCH
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            setTextColor(p.text)
            setHintTextColor(p.muted)
            NyxTheme.font(this, p)
            doAfterTextChanged { onTyped() }
            setOnEditorActionListener { _, action, _ ->
                if (action == EditorInfo.IME_ACTION_SEARCH) hideKeyboard()
                false
            }
        }
        box.addView(field, LinearLayout.LayoutParams(0, dp(46), 1f))
        clear.apply {
            setImageResource(R.drawable.ic_close)
            imageTintList = android.content.res.ColorStateList.valueOf(p.muted)
            contentDescription = activity.getString(R.string.reglages_search_clear)
            setBackgroundResource(android.R.color.transparent)
            visibility = View.GONE
            setOnClickListener { field.setText("") }
        }
        box.addView(clear, LinearLayout.LayoutParams(dp(40), dp(40)))
        return LinearLayout(activity).apply {
            addView(
                box,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    setMargins(dp(12), dp(4), dp(12), dp(8))
                },
            )
        }
    }

    /** Écran quitté : plus rien en attente. */
    fun release() {
        pending?.let { handler.removeCallbacks(it) }
        pending = null
        handler.removeCallbacksAndMessages(null)
    }

    /** Recherche relancée (coffre déverrouillé, données reçues). */
    fun refresh() {
        if (field.text.isNotBlank()) run()
    }

    private fun onTyped() {
        clear.visibility = if (field.text.isEmpty()) View.GONE else View.VISIBLE
        pending?.let { handler.removeCallbacks(it) }
        if (field.text.isBlank()) {
            end()
            return
        }
        val task = Runnable { run() }
        pending = task
        handler.postDelayed(task, DEBOUNCE_MS)
    }

    private fun run() {
        val query = field.text.toString().trim()
        if (query.isEmpty()) return end()
        // Coffre ouvert : identifiants sans mot de passe ; sinon "".
        val logins = if (VaultRepo.isOpen) NyxVault.passwordsJson().orEmpty().ifEmpty { "[]" } else ""
        val json = NyxCore.safeSettingsSearch(query, logins)
        val r = try {
            JSONObject(json)
        } catch (e: JSONException) {
            JSONObject()
        }
        render(query, r)
    }

    private fun end() {
        unmark()
        results.removeAllViews()
        results.visibility = View.GONE
        accordion.endSearch()
    }

    private fun render(query: String, r: JSONObject) {
        val cats = mutableSetOf<String>()
        r.optJSONArray("categories")?.let { a -> for (i in 0 until a.length()) cats.add(a.optString(i)) }
        accordion.showOnly(cats)
        unmark()
        results.removeAllViews()

        val settings = r.optJSONArray("settings")
        if (settings != null && settings.length() > 0) {
            results.addView(group(R.string.reglages_results_settings))
            for (i in 0 until settings.length()) {
                val h = settings.optJSONObject(i) ?: continue
                val id = h.optString("id")
                anchors[id]?.let { mark(it) }
                results.addView(resultRow(h.optString("title"), h.optString("categoryTitle"), null) { go(id, h.optString("category")) })
            }
        }
        val passwords = r.optJSONArray("passwords")
        if (passwords != null && passwords.length() > 0) {
            results.addView(group(R.string.reglages_results_passwords))
            for (i in 0 until passwords.length()) {
                val pw = passwords.optJSONObject(i) ?: continue
                val title = pw.optString("title")
                val user = pw.optString("username").ifEmpty { pw.optString("site") }
                results.addView(resultRow(title, user, title.take(1).uppercase()) { openPassword(pw.optLong("id", -1L)) })
            }
            val more = r.optInt("morePasswords", 0)
            if (more > 0) {
                results.addView(resultRow(activity.getString(R.string.reglages_results_more, more), "", null) { openPassword(-1L) })
            }
        }
        if (r.optBoolean("locked", false)) results.addView(note(activity.getString(R.string.reglages_results_locked)))
        if (results.childCount == 0) results.addView(note(activity.getString(R.string.reglages_results_none, query)))
        results.visibility = View.VISIBLE
    }

    // ── Rangées ──────────────────────────────────────────────────────────

    private fun group(text: Int): TextView = TextView(activity).apply {
        this.text = activity.getString(text)
        textSize = 11f
        isAllCaps = true
        letterSpacing = 0.14f
        setTextColor(palette.accent2)
        NyxTheme.font(this, palette)
        setPadding(dp(10), dp(8), dp(10), dp(4))
    }

    private fun note(text: String): TextView = TextView(activity).apply {
        this.text = text
        textSize = 13f
        setTextColor(palette.muted)
        setPadding(dp(10), dp(10), dp(10), dp(10))
    }

    /** Résultat : pastille facultative ([initial]), titre, sous-titre. */
    private fun resultRow(title: String, subtitle: String, initial: String?, onClick: () -> Unit): View {
        val p = palette
        val row = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(48)
            setPadding(dp(10), dp(6), dp(10), dp(6))
            isClickable = true
            isFocusable = true
            contentDescription = if (subtitle.isEmpty()) title else "$title, $subtitle"
            setOnClickListener { onClick() }
        }
        if (initial != null) {
            row.addView(
                TextView(activity).apply {
                    text = initial
                    gravity = Gravity.CENTER
                    textSize = 12f
                    setTextColor(p.onAccent)
                    background = NyxTheme.rounded(activity, p.accent2, 0, 8f)
                },
                LinearLayout.LayoutParams(dp(26), dp(26)).apply { marginEnd = dp(10) },
            )
        }
        val text = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        text.addView(TextView(activity).apply {
            this.text = title
            textSize = 14.5f
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            setTextColor(p.text)
            NyxTheme.font(this, p)
        })
        if (subtitle.isNotEmpty()) {
            text.addView(TextView(activity).apply {
                this.text = subtitle
                textSize = 12f
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.MIDDLE
                setTextColor(p.muted)
            })
        }
        row.addView(text, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        return row
    }

    // ── Mise en évidence et défilement ───────────────────────────────────

    private fun highlight(alpha: Int) = ColorDrawable(ColorUtils.setAlphaComponent(palette.accent, alpha))

    private fun mark(view: View) {
        view.foreground = highlight(0x1A)
        marked.add(view)
    }

    private fun unmark() {
        for (v in marked) v.foreground = null
        marked.clear()
    }

    /** Ouverture directe sur un réglage (lien venu d'une autre appli). */
    fun jump(id: String, category: String) = go(id, category)

    /** Défile jusqu'au réglage [id] (ou sa catégorie) et l'éclaire 1,6 s. */
    private fun go(id: String, category: String) {
        hideKeyboard()
        val target = anchors[id] ?: accordion.category(category)?.root ?: return
        accordion.reveal(target)
        scroll.postDelayed({
            scroll.smoothScrollTo(0, (offsetIn(target) - scroll.height / 4).coerceAtLeast(0))
            flash(target)
        }, SCROLL_DELAY_MS)
    }

    private fun flash(view: View) {
        val d = highlight(0x40)
        view.foreground = d
        val restore = Runnable { view.foreground = if (view in marked) highlight(0x1A) else null }
        if (ValueAnimator.areAnimatorsEnabled()) {
            ObjectAnimator.ofInt(d, "alpha", 255, 0).apply {
                startDelay = FLASH_HOLD_MS
                duration = FLASH_FADE_MS
                start()
            }
        }
        handler.postDelayed(restore, FLASH_HOLD_MS + FLASH_FADE_MS)
    }

    /** Position de [view] dans le contenu défilant. */
    private fun offsetIn(view: View): Int {
        var y = 0
        var v: View? = view
        while (v != null && v !== content) {
            y += v.top
            v = v.parent as? View
        }
        return y
    }

    private fun openPassword(id: Long) {
        val intent = Intent(activity, LibraryActivity::class.java)
            .putExtra(LibraryActivity.EXTRA_MODE, LibraryActivity.MODE_PASSWORDS)
        if (id >= 0) intent.putExtra(LibraryActivity.EXTRA_FOCUS_ID, id)
        activity.startActivity(intent)
    }

    private fun hideKeyboard() {
        val imm = activity.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        imm.hideSoftInputFromWindow(field.windowToken, 0)
        field.clearFocus()
    }

    private companion object {
        const val DEBOUNCE_MS = 120L
        const val SCROLL_DELAY_MS = 80L
        const val FLASH_HOLD_MS = 600L
        const val FLASH_FADE_MS = 1000L
    }
}
