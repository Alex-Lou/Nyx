package io.nyx.browser

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ValueAnimator
import android.app.Activity
import android.content.Context
import android.content.res.ColorStateList
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.animation.DecelerateInterpolator
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.view.ViewCompat

/**
 * Catégories repliables des Paramètres (accordéon) : en-tête (icône,
 * titre, résumé d'une ligne, chevron) puis le contenu, ouvert ou fermé
 * d'un toucher. Une catégorie ouverte à la fois ; la dernière ouverte est
 * retenue sur cet appareil (préférence locale, jamais synchronisée).
 *
 * Animation sobre : la hauteur du contenu seulement, 260 ms, puis plus
 * aucun calcul ; instantanée quand les animations sont coupées.
 *
 * Mode recherche ([showOnly] / [endSearch]) : seules les catégories
 * trouvées restent, ouvertes, sans toucher à la catégorie retenue.
 */
class ReglagesAccordion(private val activity: Activity, private val container: LinearLayout) {

    /** Une catégorie : son bloc, son contenu (à remplir), son résumé. */
    class Category(
        val id: String,
        val root: LinearLayout,
        val header: View,
        val body: LinearLayout,
        val summary: TextView,
        val chevron: ImageView,
        val title: String,
    ) {
        var open = false
        var animator: ValueAnimator? = null
    }

    private val categories = LinkedHashMap<String, Category>()
    private val palette = NyxTheme.of(activity)
    private val animate get() = ValueAnimator.areAnimatorsEnabled()
    private var searching = false

    private fun dp(v: Int) = NyxUi.dp(activity, v)

    /** Ajoute la catégorie [id] (ordre d'appel = ordre d'affichage) ; rend son contenu. */
    fun add(id: String, title: Int, icon: Int): LinearLayout {
        val p = palette
        val root = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            background = NyxTheme.rounded(activity, p.surface, p.line, 18f)
            // Ondulation de l'en-tête et contenu découpés aux coins arrondis.
            clipToOutline = true
            tag = TAG_PREFIX + id
        }
        val header = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(64)
            setPadding(dp(14), dp(10), dp(12), dp(10))
            isClickable = true
            isFocusable = true
            background = selectable(activity)
        }
        val iconBox = ImageView(activity).apply {
            setImageResource(icon)
            if (p.following) imageTintList = ColorStateList.valueOf(p.accent2)
            background = NyxTheme.rounded(activity, androidx.core.graphics.ColorUtils.setAlphaComponent(p.accent2, 0x22), 0, 12f)
            setPadding(dp(8), dp(8), dp(8), dp(8))
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        header.addView(iconBox, LinearLayout.LayoutParams(dp(40), dp(40)).apply { marginEnd = dp(14) })
        val text = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        val titleView = TextView(activity).apply {
            this.text = activity.getString(title)
            textSize = 16f
            setTextColor(p.text)
            NyxTheme.font(this, p)
        }
        val summary = TextView(activity).apply {
            textSize = 12.5f
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            setTextColor(p.muted)
            NyxTheme.font(this, p)
        }
        text.addView(titleView)
        text.addView(summary)
        header.addView(text, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        val chevron = ImageView(activity).apply {
            setImageResource(R.drawable.ic_reglages_chevron)
            if (p.following) imageTintList = ColorStateList.valueOf(p.muted)
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        header.addView(chevron, LinearLayout.LayoutParams(dp(22), dp(22)))
        val body = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            setPadding(0, 0, 0, dp(10))
        }
        root.addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        root.addView(body, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        container.addView(
            root,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                setMargins(dp(12), dp(5), dp(12), dp(5))
            },
        )
        val category = Category(id, root, header, body, summary, chevron, activity.getString(title))
        categories[id] = category
        header.setOnClickListener { toggle(id) }
        describe(category)
        return body
    }

    fun setSummary(id: String, text: String) {
        val c = categories[id] ?: return
        c.summary.text = text
        describe(c)
    }

    /** Dernière catégorie ouverte (ou [forced], ouverte d'office : mise à jour en attente). */
    fun restore(forced: String? = null) {
        val last = prefs(activity).getString(KEY_OPEN, "").orEmpty()
        for (c in categories.values) setOpen(c, c.id == last || c.id == forced, animated = false)
    }

    fun toggle(id: String) {
        val c = categories[id] ?: return
        val open = !c.open
        if (!searching) {
            for (other in categories.values) if (other !== c && other.open) setOpen(other, false, animate)
            prefs(activity).edit().putString(KEY_OPEN, if (open) id else "").apply()
        }
        setOpen(c, open, animate)
    }

    /** Ouvre la catégorie qui contient [view] (résultat de recherche). */
    fun reveal(view: View) {
        val c = categoryOf(view) ?: return
        c.root.visibility = View.VISIBLE
        if (!c.open) setOpen(c, true, animated = false)
    }

    fun categoryOf(view: View): Category? {
        var v: View? = view
        while (v != null) {
            val tag = v.tag
            if (tag is String && tag.startsWith(TAG_PREFIX)) return categories[tag.removePrefix(TAG_PREFIX)]
            v = v.parent as? View
        }
        return null
    }

    fun category(id: String): Category? = categories[id]

    // ── Recherche ────────────────────────────────────────────────────────

    /** Seules les catégories [ids] restent, ouvertes (sans animation). */
    fun showOnly(ids: Set<String>) {
        searching = true
        for (c in categories.values) {
            val shown = c.id in ids
            c.root.visibility = if (shown) View.VISIBLE else View.GONE
            setOpen(c, shown, animated = false)
        }
    }

    /** Fin de recherche : toutes les catégories, la dernière ouverte seule. */
    fun endSearch() {
        if (!searching) return
        searching = false
        for (c in categories.values) c.root.visibility = View.VISIBLE
        restore()
    }

    // ── Ouverture / fermeture ────────────────────────────────────────────

    private fun setOpen(c: Category, open: Boolean, animated: Boolean) {
        c.animator?.cancel()
        c.animator = null
        c.open = open
        describe(c)
        val body = c.body
        val width = c.root.width
        if (!animated || width <= 0) {
            c.chevron.rotation = if (open) 180f else 0f
            body.layoutParams.height = ViewGroup.LayoutParams.WRAP_CONTENT
            body.visibility = if (open) View.VISIBLE else View.GONE
            body.requestLayout()
            return
        }
        c.chevron.animate().rotation(if (open) 180f else 0f).setDuration(DURATION_MS).start()
        val from = if (body.visibility == View.VISIBLE) body.height else 0
        val to = if (open) {
            body.measure(
                View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED),
            )
            body.measuredHeight
        } else {
            0
        }
        body.layoutParams.height = from
        body.visibility = View.VISIBLE
        val anim = ValueAnimator.ofInt(from, to).apply {
            duration = DURATION_MS
            interpolator = DecelerateInterpolator()
            addUpdateListener {
                body.layoutParams.height = it.animatedValue as Int
                body.requestLayout()
            }
            addListener(object : AnimatorListenerAdapter() {
                private var cancelled = false

                override fun onAnimationCancel(animation: Animator) {
                    cancelled = true
                }

                override fun onAnimationEnd(animation: Animator) {
                    if (cancelled) return
                    body.layoutParams.height = ViewGroup.LayoutParams.WRAP_CONTENT
                    body.visibility = if (open) View.VISIBLE else View.GONE
                    body.requestLayout()
                    c.animator = null
                }
            })
        }
        c.animator = anim
        anim.start()
    }

    /** Lecteur d'écran : titre, résumé, état. */
    private fun describe(c: Category) {
        c.header.contentDescription = c.title + ", " + c.summary.text
        ViewCompat.setStateDescription(
            c.header,
            activity.getString(if (c.open) R.string.reglages_cat_expanded else R.string.reglages_cat_collapsed),
        )
    }

    companion object {
        private const val KEY_OPEN = "categorie_ouverte"
        private const val TAG_PREFIX = "reglages-cat:"
        private const val DURATION_MS = 260L

        private fun prefs(context: Context) =
            context.applicationContext.getSharedPreferences(SplashPrefs.PREFS, Context.MODE_PRIVATE)

        /** Fond « touchable » du thème (ondulation). */
        private fun selectable(activity: Activity): android.graphics.drawable.Drawable? {
            val attrs = activity.obtainStyledAttributes(intArrayOf(android.R.attr.selectableItemBackground))
            val d = attrs.getDrawable(0)
            attrs.recycle()
            return d
        }
    }
}
