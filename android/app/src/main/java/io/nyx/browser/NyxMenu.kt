package io.nyx.browser

import android.animation.ValueAnimator
import android.app.Activity
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Rect
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.RippleDrawable
import android.os.Build
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.view.accessibility.AccessibilityNodeInfo
import android.view.animation.DecelerateInterpolator
import android.widget.Button
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.PopupWindow
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import androidx.core.graphics.ColorUtils
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner

/**
 * Menu ⋮ aux couleurs de [NyxTheme] (remplace `PopupMenu`, resté à
 * l'apparence système) : surface arrondie bordée de `line`, ombre, rangées
 * de 48 dp, séparateurs entre groupes, `accent` pour les éléments cochés,
 * ouverture en fondu + zoom depuis l'ancre.
 *
 * Usage, comme `PopupMenu` :
 * ```
 * val menu = NyxMenu(this, anchor)
 * menu.add(ID, R.string.titre, group = 1).enabled(ok)
 * menu.add(ID2, R.string.autre).checkable(actif)
 * menu.setOnItemClickListener { item -> … }
 * menu.show()
 * ```
 * Accessible (rangées focalisables au clavier, états coché / désactivé
 * exposés à TalkBack), fermé par appui hors du menu ou Retour, fermé
 * d'office en `onPause` / `onDestroy` de l'écran (aucune fuite), re-teinté
 * à chaud si la palette change pendant qu'il est ouvert.
 */
class NyxMenu(private val context: Context, private val anchor: View) {

    class Item internal constructor(val id: Int, val title: CharSequence, val group: Int) {
        var icon: Int = 0
            private set
        /** Icône teintée selon la palette (faux : couleurs propres, ex. alerte). */
        var iconTinted: Boolean = true
            private set
        var isCheckable: Boolean = false
            private set
        var isChecked: Boolean = false
            private set
        var isEnabled: Boolean = true
            private set
        /** Seconde ligne atténuée (explication d'un élément désactivé…). */
        var summary: CharSequence? = null
            private set

        /** Icône (vecteur), teintée selon la palette. */
        fun icon(res: Int, tinted: Boolean = true): Item = apply {
            icon = res
            iconTinted = tinted
        }

        /** Élément à bascule ; [checked] = état actuel (non basculé au clic). */
        fun checkable(checked: Boolean): Item = apply {
            isCheckable = true
            isChecked = checked
        }

        fun enabled(on: Boolean): Item = apply { isEnabled = on }

        /** Explication sous le titre, lisible même si l'élément est désactivé. */
        fun summary(text: CharSequence?): Item = apply { summary = text }
    }

    private val items = ArrayList<Item>()
    private var listener: ((Item) -> Unit)? = null
    private var popup: PopupWindow? = null
    private var sheet: ScrollView? = null
    private var list: LinearLayout? = null

    private val density = context.resources.displayMetrics.density
    private fun dp(v: Int): Int = (v * density + 0.5f).toInt()

    private val themeListener: () -> Unit = {
        val l = list
        val s = sheet
        if (l != null && s != null) populate(s, l, NyxTheme.of(context))
    }

    private val lifecycleObserver = object : DefaultLifecycleObserver {
        override fun onPause(owner: LifecycleOwner) = dismiss()
        override fun onDestroy(owner: LifecycleOwner) = dismiss()
    }

    fun add(id: Int, title: Int, group: Int = 0): Item = add(id, context.getString(title), group)

    fun add(id: Int, title: CharSequence, group: Int = 0): Item =
        Item(id, title, group).also { items.add(it) }

    fun setOnItemClickListener(l: (Item) -> Unit) {
        listener = l
    }

    val isShowing: Boolean get() = popup?.isShowing == true

    fun show() {
        if (items.isEmpty() || popup != null) return
        val activity = context as? Activity
        if (activity != null && (activity.isFinishing || activity.isDestroyed)) return
        if (!anchor.isAttachedToWindow) return

        val p = NyxTheme.of(context)
        val shadow = dp(12)
        val edge = dp(8)

        val content = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(6), 0, dp(6))
        }
        val scroll = ScrollView(context).apply {
            isVerticalScrollBarEnabled = false
            overScrollMode = View.OVER_SCROLL_NEVER
            isFillViewport = true
            elevation = dp(8).toFloat()
            outlineProvider = ViewOutlineProvider.BACKGROUND
            clipToOutline = true
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                accessibilityPaneTitle = context.getString(R.string.cd_menu)
            }
            addView(content)
        }
        sheet = scroll
        list = content
        populate(scroll, content, p)

        // Mesures : largeur naturelle bornée, hauteur bornée à l'espace libre.
        val frame = Rect()
        anchor.getWindowVisibleDisplayFrame(frame)
        val onScreen = IntArray(2).also { anchor.getLocationOnScreen(it) }
        val inWindow = IntArray(2).also { anchor.getLocationInWindow(it) }
        val anchorTop = onScreen[1]
        val anchorBottom = anchorTop + anchor.height
        val anchorRight = onScreen[0] + anchor.width

        val unspecified = View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED)
        content.measure(unspecified, unspecified)
        val maxWidth = minOf(dp(296), frame.width() - 2 * edge)
        val width = content.measuredWidth.coerceIn(minOf(dp(200), maxWidth), maxWidth)
        content.measure(View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY), unspecified)
        val natural = content.measuredHeight

        val overlap = dp(6)
        val below = frame.bottom - edge - (anchorBottom - overlap)
        val above = (anchorTop + overlap) - (frame.top + edge)
        val down = below >= natural || below >= above
        val height = minOf(natural, if (down) below else above).coerceAtLeast(dp(48))

        val cardRight = (anchorRight - dp(4)).coerceAtMost(frame.right - edge)
        val cardLeft = (cardRight - width).coerceAtLeast(frame.left + edge)
        val cardTop = if (down) anchorBottom - overlap else anchorTop + overlap - height

        val root = FrameLayout(context).apply {
            setPadding(shadow, shadow, shadow, shadow)
            clipToPadding = false
            addView(scroll, FrameLayout.LayoutParams(width, height))
        }

        val window = PopupWindow(root, width + 2 * shadow, height + 2 * shadow, true).apply {
            setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
            isOutsideTouchable = true
            isClippingEnabled = false
            animationStyle = 0
            elevation = 0f
            setOnDismissListener { cleanup() }
        }
        popup = window

        // Coordonnées dans la fenêtre parente (comme showAsDropDown).
        val dx = onScreen[0] - inWindow[0]
        val dy = onScreen[1] - inWindow[1]
        window.showAtLocation(anchor, Gravity.TOP or Gravity.START, cardLeft - shadow - dx, cardTop - shadow - dy)

        NyxTheme.addListener(themeListener)
        (context as? LifecycleOwner)?.lifecycle?.addObserver(lifecycleObserver)

        // Ouverture : zoom + fondu depuis l'ancre (rien si animations coupées).
        scroll.pivotX = ((onScreen[0] + anchor.width / 2) - cardLeft).coerceIn(0, width).toFloat()
        scroll.pivotY = if (down) 0f else height.toFloat()
        if (ValueAnimator.areAnimatorsEnabled()) {
            scroll.alpha = 0f
            scroll.scaleX = 0.88f
            scroll.scaleY = 0.88f
            scroll.animate()
                .alpha(1f).scaleX(1f).scaleY(1f)
                .setDuration(170L)
                .setInterpolator(DecelerateInterpolator(1.6f))
                .start()
        }

        // Ouvert au clavier : focus sur le premier élément actif.
        if (!anchor.isInTouchMode) {
            content.post {
                (0 until content.childCount).map { content.getChildAt(it) }
                    .firstOrNull { it.isFocusable && it.isEnabled }?.requestFocus()
            }
        }
    }

    fun dismiss() {
        popup?.dismiss()
        cleanup()
    }

    private fun cleanup() {
        if (popup == null && sheet == null) return
        NyxTheme.removeListener(themeListener)
        (context as? LifecycleOwner)?.lifecycle?.removeObserver(lifecycleObserver)
        sheet?.animate()?.cancel()
        popup = null
        sheet = null
        list = null
    }

    // ── Contenu ──────────────────────────────────────────────────────────

    private fun populate(sheet: ScrollView, content: LinearLayout, p: NyxPalette) {
        sheet.background = NyxTheme.rounded(context, p.surface, p.line, 18f)
        content.removeAllViews()
        var previous: Item? = null
        for (item in items) {
            if (previous != null && previous.group != item.group) content.addView(divider(p))
            content.addView(row(item, p))
            previous = item
        }
    }

    private fun divider(p: NyxPalette): View = View(context).apply {
        setBackgroundColor(p.line)
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1)).apply {
            topMargin = dp(6)
            bottomMargin = dp(6)
        }
    }

    private fun row(item: Item, p: NyxPalette): View {
        val row = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(48)
            setPadding(dp(16), dp(4), dp(16), dp(4))
            isClickable = true
            isFocusable = true
            isEnabled = item.isEnabled
            contentDescription = item.summary?.let { "${item.title}. $it" } ?: item.title
            background = RippleDrawable(
                ColorStateList.valueOf(ColorUtils.setAlphaComponent(p.text, 0x26)),
                null,
                ColorDrawable(Color.WHITE),
            )
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            )
            accessibilityDelegate = object : View.AccessibilityDelegate() {
                override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                    super.onInitializeAccessibilityNodeInfo(host, info)
                    if (item.isCheckable) {
                        info.className = Switch::class.java.name
                        info.isCheckable = true
                        @Suppress("DEPRECATION")
                        info.isChecked = item.isChecked
                    } else {
                        info.className = Button::class.java.name
                    }
                }
            }
            setOnClickListener {
                dismiss()
                listener?.invoke(item)
            }
        }
        val alpha = if (item.isEnabled) 1f else 0.38f

        if (item.icon != 0) {
            row.addView(
                ImageView(context).apply {
                    setImageResource(item.icon)
                    if (item.iconTinted) {
                        imageTintList = ColorStateList.valueOf(if (item.isChecked) p.accent else p.icon)
                    }
                    this.alpha = alpha
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                },
                LinearLayout.LayoutParams(dp(20), dp(20)).apply { marginEnd = dp(14) },
            )
        }

        val title = TextView(context).apply {
            text = item.title
            textSize = 15f
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            setTextColor(p.text)
            this.alpha = alpha
            NyxTheme.font(this, p)
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        val summary = item.summary
        if (summary.isNullOrEmpty()) {
            row.addView(title, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        } else {
            // Titre + explication (jusqu'à 3 lignes, jamais estompée au point d'être illisible).
            val texts = LinearLayout(context).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(0, dp(6), 0, dp(6))
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            }
            texts.addView(title)
            texts.addView(
                TextView(context).apply {
                    text = summary
                    textSize = 12f
                    maxLines = 3
                    ellipsize = TextUtils.TruncateAt.END
                    setTextColor(p.muted)
                    NyxTheme.font(this, p)
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                },
            )
            row.addView(texts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }

        if (item.isCheckable) row.addView(toggle(item.isChecked, p, alpha))
        return row
    }

    /** Petit interrupteur décoratif : piste + point `accent` quand coché. */
    private fun toggle(checked: Boolean, p: NyxPalette, alpha: Float): View {
        val track = FrameLayout(context).apply {
            background = NyxTheme.rounded(
                context,
                if (checked) ColorUtils.setAlphaComponent(p.accent, 0x59) else 0,
                if (checked) 0 else p.text2,
                9f,
                1.5f,
            )
            this.alpha = alpha
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            layoutParams = LinearLayout.LayoutParams(dp(32), dp(18)).apply { marginStart = dp(16) }
        }
        track.addView(
            View(context).apply {
                background = NyxTheme.rounded(context, if (checked) p.accent else p.text2, 0, 6f)
            },
            FrameLayout.LayoutParams(dp(12), dp(12)).apply {
                gravity = Gravity.CENTER_VERTICAL or (if (checked) Gravity.END else Gravity.START)
                marginStart = dp(3)
                marginEnd = dp(3)
            },
        )
        return track
    }
}
