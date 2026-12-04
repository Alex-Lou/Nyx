package io.nyx.browser

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextUtils
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.view.WindowManager
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.core.graphics.ColorUtils
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.recyclerview.widget.GridLayoutManager
import androidx.recyclerview.widget.ItemTouchHelper
import androidx.recyclerview.widget.RecyclerView
import kotlin.math.abs

/**
 * Grille des onglets (remplace l'ancienne feuille) : plein écran, aux
 * couleurs de [NyxTheme], deux colonnes sur téléphone, plus sur tablette.
 *
 * * Carte : pastille (favicon ou couleur), titre tronqué, ✕, aperçu
 *   ([TabThumbnails]) ; onglet en sommeil ou sans aperçu : pastille +
 *   titre sur sa couleur. Onglet courant bordé d'`accent`.
 * * « Normaux · N » / « Privés · N » ; les privés gardent leur teinte
 *   (`accent2`), et la fenêtre passe en FLAG_SECURE tant qu'on les montre.
 * * Glisser une carte de côté la ferme, puis « Onglet fermé — Rouvrir »
 *   pendant 5 s ([NyxSnackbar]).
 * * « Fermé récemment » ([ClosedTabs], onglets normaux), « + Nouvel onglet ».
 *
 * Vue posée sur le contenu de l'écran (pas de fenêtre à part) ; Retour la
 * ferme. Les images restent à [TabThumbnails] : rien n'est libéré tant que
 * la grille est affichée.
 */
class TabGrid(private val activity: AppCompatActivity, private val host: Host) {

    /** Ce que la grille demande à l'écran principal. */
    interface Host {
        val tabs: List<BrowserTab>
        val current: BrowserTab?
        val thumbnails: TabThumbnails
        val closedTabs: ClosedTabs
        fun label(tab: BrowserTab): String
        fun select(tab: BrowserTab)
        fun close(tab: BrowserTab)
        fun newTab(isPrivate: Boolean)
        fun reopen(entry: TabSession.Saved)

        /** Onglet fermé par la grille, rouvert depuis « Rouvrir » (même place). */
        fun undoClose(url: String, title: String, isPrivate: Boolean, index: Int)

        /** FLAG_SECURE remis selon l'onglet courant. */
        fun restoreSecure()
    }

    private val density = activity.resources.displayMetrics.density
    private fun dp(v: Int) = (v * density + 0.5f).toInt()

    private var overlay: FrameLayout? = null
    private var list: RecyclerView? = null
    private var showPrivate = false
    private var items: List<BrowserTab> = emptyList()
    private val adapter = Adapter()

    private val back = object : OnBackPressedCallback(false) {
        override fun handleOnBackPressed() = dismiss()
    }

    init {
        // Ajouté après le rappel de l'écran : prioritaire tant qu'il est actif.
        activity.onBackPressedDispatcher.addCallback(activity, back)
    }

    val isShowing: Boolean get() = overlay != null

    fun show() {
        if (overlay != null || activity.isFinishing || activity.isDestroyed) return
        val content = activity.findViewById<FrameLayout>(android.R.id.content) ?: return
        showPrivate = host.current?.isPrivate == true
        host.thumbnails.pinned = true
        val view = build()
        overlay = view
        content.addView(view, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        back.isEnabled = true
        render()
        if (android.animation.ValueAnimator.areAnimatorsEnabled()) {
            view.alpha = 0f
            view.scaleX = 0.98f
            view.scaleY = 0.98f
            view.animate().alpha(1f).scaleX(1f).scaleY(1f).setDuration(160L).setInterpolator(DecelerateInterpolator()).start()
        }
    }

    fun dismiss() {
        val view = overlay ?: return
        overlay = null
        list = null
        back.isEnabled = false
        view.animate().cancel()
        (view.parent as? ViewGroup)?.removeView(view)
        host.thumbnails.pinned = false
        host.restoreSecure()
    }

    /** Onglets changés pendant que la grille est ouverte. */
    fun refresh() {
        if (overlay != null) render()
    }

    // ── Construction ─────────────────────────────────────────────────────

    private lateinit var title: TextView
    private lateinit var subtitle: TextView
    private lateinit var segNormal: TextView
    private lateinit var segPrivate: TextView
    private lateinit var recent: TextView
    private lateinit var newButton: TextView

    private fun build(): FrameLayout {
        val p = NyxTheme.of(activity)
        val frame = FrameLayout(activity).apply {
            setBackgroundColor(p.bg)
            isClickable = true // rien ne passe à la page dessous
        }
        val column = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        frame.addView(column, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        val applyInsets: (WindowInsetsCompat) -> Unit = { insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
            column.setPadding(bars.left, bars.top, bars.right, bars.bottom)
        }
        ViewCompat.getRootWindowInsets(activity.window.decorView)?.let(applyInsets)
        ViewCompat.setOnApplyWindowInsetsListener(frame) { _, insets ->
            applyInsets(insets)
            insets
        }

        // En-tête : « Onglets » + « N ouverts ».
        val header = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.BOTTOM
            setPadding(dp(18), dp(14), dp(18), dp(6))
        }
        title = TextView(activity).apply {
            text = activity.getString(R.string.tabs_title)
            textSize = 20f
            setTextColor(p.text)
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            NyxTheme.font(this, p, bold = true)
        }
        subtitle = TextView(activity).apply {
            textSize = 13f
            setTextColor(p.text2)
            NyxTheme.font(this, p)
            setPadding(dp(10), 0, 0, dp(2))
        }
        header.addView(title)
        header.addView(subtitle)
        column.addView(header)

        // Segments.
        val seg = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(dp(16), dp(4), dp(16), dp(10))
        }
        segNormal = chip(p).apply { setOnClickListener { setSegment(false) } }
        segPrivate = chip(p).apply { setOnClickListener { setSegment(true) } }
        seg.addView(segNormal)
        seg.addView(segPrivate, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = dp(8) })
        column.addView(seg)

        // Grille.
        val span = (activity.resources.configuration.screenWidthDp / 180).coerceIn(2, 5)
        val grid = RecyclerView(activity).apply {
            layoutManager = GridLayoutManager(activity, span)
            adapter = this@TabGrid.adapter
            clipToPadding = false
            setPadding(dp(10), 0, dp(10), dp(8))
            overScrollMode = View.OVER_SCROLL_NEVER
            itemAnimator?.changeDuration = 0
        }
        ItemTouchHelper(SwipeToClose()).attachToRecyclerView(grid)
        list = grid
        column.addView(grid, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        // Fermé récemment.
        recent = TextView(activity).apply {
            textSize = 13f
            setTextColor(p.text2)
            NyxTheme.font(this, p)
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            gravity = Gravity.CENTER_VERTICAL
            minHeight = dp(44)
            setPadding(dp(14), 0, dp(14), 0)
            background = GradientDrawable().apply {
                cornerRadius = 12 * density
                setStroke(dp(1), p.line, 5 * density, 4 * density)
            }
            setOnClickListener { host.closedTabs.latest()?.let { reopen(it) } }
            setOnLongClickListener {
                showClosedList()
                true
            }
        }
        column.addView(recent, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            setMargins(dp(14), dp(4), dp(14), 0)
        })

        // + Nouvel onglet.
        newButton = TextView(activity).apply {
            gravity = Gravity.CENTER
            textSize = 15f
            minHeight = dp(46)
            typeface = Typeface.DEFAULT_BOLD
            NyxTheme.font(this, p, bold = true)
            isClickable = true
            isFocusable = true
            setOnClickListener {
                val priv = showPrivate
                dismiss()
                host.newTab(priv)
            }
        }
        column.addView(newButton, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            setMargins(dp(14), dp(10), dp(14), dp(12))
        })
        return frame
    }

    private fun chip(p: NyxPalette) = TextView(activity).apply {
        textSize = 13f
        gravity = Gravity.CENTER
        minHeight = dp(34)
        setPadding(dp(14), 0, dp(14), 0)
        NyxTheme.font(this, p)
        isClickable = true
        isFocusable = true
    }

    private fun setSegment(wantPrivate: Boolean) {
        if (wantPrivate == showPrivate) return
        showPrivate = wantPrivate
        render()
        list?.scrollToPosition(0)
    }

    // ── Rendu ────────────────────────────────────────────────────────────

    private fun render() {
        val p = NyxTheme.of(activity)
        val all = host.tabs
        val normal = all.count { !it.isPrivate }
        val priv = all.size - normal
        if (showPrivate && priv == 0) showPrivate = false
        items = all.filter { it.isPrivate == showPrivate }
        adapter.notifyDataSetChanged()

        subtitle.text = activity.resources.getQuantityString(R.plurals.tabs_open_count, all.size, all.size)
        styleChip(segNormal, activity.getString(R.string.tabs_seg_normal, normal), !showPrivate, p.accent, p)
        styleChip(segPrivate, activity.getString(R.string.tabs_seg_private, priv), showPrivate, p.accent2, p)
        segPrivate.visibility = if (priv > 0 || PrivateMode.isSupported()) View.VISIBLE else View.GONE

        // Onglets privés à l'écran : aucune capture, rien dans les applis récentes.
        if (showPrivate) activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE) else host.restoreSecure()

        val latest = host.closedTabs.latest()
        if (showPrivate || latest == null) {
            recent.visibility = View.GONE
        } else {
            recent.visibility = View.VISIBLE
            val label = latest.title.ifBlank { latest.url }
            val sb = SpannableStringBuilder("↺  ").append(activity.getString(R.string.tabs_recent_closed)).append(" ")
            val start = sb.length
            sb.append(label)
            sb.setSpan(ForegroundColorSpan(p.text), start, sb.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            sb.setSpan(StyleSpan(Typeface.BOLD), start, sb.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            recent.text = sb
            recent.contentDescription = activity.getString(R.string.cd_reopen_closed, label)
        }

        val tint = if (showPrivate) p.accent2 else p.accent
        newButton.text = activity.getString(if (showPrivate) R.string.tabs_new_private else R.string.tabs_new)
        newButton.setTextColor(if (showPrivate) p.text else p.onAccent)
        newButton.background = if (showPrivate) {
            NyxTheme.rounded(activity, ColorUtils.setAlphaComponent(tint, 0x33), tint, 23f)
        } else {
            NyxTheme.rounded(activity, tint, 0, 23f)
        }
    }

    private fun styleChip(chip: TextView, text: String, on: Boolean, tint: Int, p: NyxPalette) {
        chip.text = text
        chip.isSelected = on
        if (on) {
            chip.setTextColor(if (tint == p.accent) p.onAccent else p.text)
            chip.background = NyxTheme.rounded(activity, if (tint == p.accent) tint else ColorUtils.setAlphaComponent(tint, 0x40), tint, 17f)
            chip.typeface = Typeface.DEFAULT_BOLD
        } else {
            chip.setTextColor(if (tint == p.accent2) tint else p.text2)
            chip.background = NyxTheme.rounded(activity, Color.TRANSPARENT, if (tint == p.accent2) ColorUtils.setAlphaComponent(tint, 0x80) else p.line, 17f)
            chip.typeface = Typeface.DEFAULT
        }
        NyxTheme.font(chip, p, bold = on)
    }

    // ── Fermer, rouvrir ──────────────────────────────────────────────────

    private fun closeFromGrid(tab: BrowserTab) {
        val index = host.tabs.indexOf(tab)
        if (index < 0) return
        val url = tab.pageUrl
        val title = tab.title
        val wasPrivate = tab.isPrivate
        host.close(tab)
        refresh()
        if (url.isEmpty() || NewTabPage.isNewTab(url)) return
        NyxSnackbar.show(activity, activity.getString(R.string.tab_closed), activity.getString(R.string.tab_reopen)) {
            host.undoClose(url, title, wasPrivate, index)
            refresh()
        }
    }

    private fun reopen(entry: TabSession.Saved) {
        dismiss()
        host.reopen(entry)
    }

    /** Appui long sur « Fermé récemment » : les dix derniers. */
    private fun showClosedList() {
        val entries = host.closedTabs.list()
        if (entries.isEmpty()) return
        val labels = entries.map { it.title.ifBlank { it.url } }.toTypedArray()
        NyxTheme.dialog(activity)
            .setTitle(R.string.tabs_recent_title)
            .setItems(labels) { _, which -> entries.getOrNull(which)?.let { reopen(it) } }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    // ── Cartes ───────────────────────────────────────────────────────────

    private inner class Adapter : RecyclerView.Adapter<CardHolder>() {
        override fun getItemCount(): Int = items.size

        override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): CardHolder = CardHolder(parent.context)

        override fun onBindViewHolder(holder: CardHolder, position: Int) {
            holder.bind(items[position])
        }

        override fun onViewRecycled(holder: CardHolder) {
            // L'image appartient à TabThumbnails : on la lâche seulement.
            holder.preview.setImageDrawable(null)
            holder.dot.setImageDrawable(null)
        }
    }

    private inner class CardHolder(context: Context) : RecyclerView.ViewHolder(LinearLayout(context)) {
        val card = itemView as LinearLayout
        val dot = ImageView(context)
        val label = TextView(context)
        val close = ImageButton(context)
        val frame = AspectFrame(context)
        val preview = TopCropImageView(context)
        val placeholder = TextView(context)
        var tab: BrowserTab? = null

        init {
            card.orientation = LinearLayout.VERTICAL
            card.layoutParams = RecyclerView.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                setMargins(dp(5), dp(5), dp(5), dp(5))
            }
            card.isClickable = true
            card.isFocusable = true
            val top = LinearLayout(context).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(10), dp(4), dp(2), dp(2))
            }
            top.addView(dot, LinearLayout.LayoutParams(dp(14), dp(14)).apply { marginEnd = dp(8) })
            dot.scaleType = ImageView.ScaleType.CENTER_CROP
            dot.outlineProvider = ViewOutlineProvider.BACKGROUND
            dot.clipToOutline = true
            label.textSize = 12.5f
            label.maxLines = 1
            label.ellipsize = TextUtils.TruncateAt.END
            top.addView(label, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            close.setImageResource(R.drawable.ic_close)
            close.setBackgroundResource(android.R.color.transparent)
            close.contentDescription = activity.getString(R.string.cd_close_tab)
            close.scaleType = ImageView.ScaleType.CENTER_INSIDE
            close.setPadding(dp(10), dp(10), dp(10), dp(10))
            top.addView(close, LinearLayout.LayoutParams(dp(40), dp(40)))
            card.addView(top)

            frame.outlineProvider = ViewOutlineProvider.BACKGROUND
            frame.clipToOutline = true
            preview.scaleType = ImageView.ScaleType.MATRIX
            preview.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            frame.addView(preview, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
            placeholder.gravity = Gravity.CENTER
            placeholder.textSize = 28f
            placeholder.typeface = Typeface.create("sans-serif-light", Typeface.NORMAL)
            placeholder.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            frame.addView(placeholder, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
            card.addView(frame, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                setMargins(dp(6), 0, dp(6), dp(6))
            })

            card.setOnClickListener {
                val t = tab ?: return@setOnClickListener
                dismiss()
                host.select(t)
            }
            close.setOnClickListener { tab?.let { closeFromGrid(it) } }
        }

        fun bind(t: BrowserTab) {
            tab = t
            val p = NyxTheme.of(activity)
            val active = t === host.current
            val tint = if (t.isPrivate) p.accent2 else p.accent
            val text = host.label(t)
            card.background = when {
                active -> NyxTheme.rounded(activity, ColorUtils.blendARGB(p.surface, tint, 0.10f), tint, 14f, 2f)
                t.isPrivate -> NyxTheme.rounded(activity, ColorUtils.blendARGB(p.surface, tint, 0.06f), ColorUtils.setAlphaComponent(tint, 0x80), 14f)
                else -> NyxTheme.rounded(activity, p.surface, p.line, 14f)
            }
            card.contentDescription = if (active) activity.getString(R.string.cd_tab_current, text) else text
            label.text = text
            label.setTextColor(if (active) tint else p.text)
            NyxTheme.font(label, p, bold = active)
            close.imageTintList = ColorStateList.valueOf(p.text2)
            close.contentDescription = activity.getString(R.string.cd_close_named_tab, text)

            val color = tabColor(t, p)
            val icon = host.thumbnails.icon(t)
            dot.background = NyxTheme.rounded(activity, color, 0, 4f)
            dot.setImageBitmap(icon)

            frame.background = NyxTheme.rounded(activity, ColorUtils.blendARGB(p.bg, color, 0.18f), 0, 10f)
            val thumb = host.thumbnails.get(t)
            preview.setImageBitmap(thumb)
            if (thumb == null) {
                placeholder.visibility = View.VISIBLE
                placeholder.text = initial(text)
                placeholder.setTextColor(color)
            } else {
                placeholder.visibility = View.GONE
            }
        }
    }

    /** Couleur de la pastille : d'après l'hôte, dans la palette ; Nouvel onglet = `accent`. */
    private fun tabColor(t: BrowserTab, p: NyxPalette): Int {
        val host = HomeShortcuts.iconKey(t.pageUrl)
        if (host == null || NewTabPage.isNewTab(t.pageUrl)) return if (t.isPrivate) p.accent2 else p.accent
        val choices = intArrayOf(p.accent2, p.accent, 0xFFFF4FA3.toInt(), 0xFF7AA2FF.toInt(), p.section)
        return choices[Math.floorMod(host.hashCode(), choices.size)]
    }

    private fun initial(text: String): String =
        text.trim().firstOrNull { it.isLetterOrDigit() }?.uppercaseChar()?.toString() ?: "•"

    /** Glisser une carte de côté : fermée (fondu pendant le geste). */
    private inner class SwipeToClose : ItemTouchHelper.SimpleCallback(0, ItemTouchHelper.LEFT or ItemTouchHelper.RIGHT) {
        override fun onMove(rv: RecyclerView, vh: RecyclerView.ViewHolder, target: RecyclerView.ViewHolder) = false

        override fun onSwiped(vh: RecyclerView.ViewHolder, direction: Int) {
            val tab = (vh as? CardHolder)?.tab ?: return
            closeFromGrid(tab)
        }

        override fun onChildDraw(
            c: Canvas,
            rv: RecyclerView,
            vh: RecyclerView.ViewHolder,
            dX: Float,
            dY: Float,
            actionState: Int,
            isCurrentlyActive: Boolean,
        ) {
            super.onChildDraw(c, rv, vh, dX, dY, actionState, isCurrentlyActive)
            val w = vh.itemView.width.coerceAtLeast(1)
            vh.itemView.alpha = 1f - (abs(dX) / w).coerceAtMost(1f) * 0.8f
        }

        override fun clearView(rv: RecyclerView, vh: RecyclerView.ViewHolder) {
            super.clearView(rv, vh)
            vh.itemView.alpha = 1f
        }
    }

    /** Cadre de l'aperçu : hauteur = largeur × 1,2 (format d'un téléphone, rogné). */
    private class AspectFrame(context: Context) : FrameLayout(context) {
        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val w = MeasureSpec.getSize(widthMeasureSpec)
            super.onMeasure(widthMeasureSpec, MeasureSpec.makeMeasureSpec((w * 1.2f).toInt(), MeasureSpec.EXACTLY))
        }
    }

    /** Image calée en haut, à la largeur de la carte (on voit le haut de la page). */
    private class TopCropImageView(context: Context) : ImageView(context) {
        private val m = Matrix()

        override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
            super.onSizeChanged(w, h, oldw, oldh)
            fit()
        }

        override fun setImageBitmap(bm: Bitmap?) {
            super.setImageBitmap(bm)
            fit()
        }

        private fun fit() {
            val d = drawable ?: return
            val dw = d.intrinsicWidth
            if (dw <= 0 || width <= 0) return
            val s = width.toFloat() / dw
            m.setScale(s, s)
            imageMatrix = m
        }
    }
}
