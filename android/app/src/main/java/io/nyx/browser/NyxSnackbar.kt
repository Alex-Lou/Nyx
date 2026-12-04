package io.nyx.browser

import android.app.Activity
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

/**
 * Message bref avec une action (« Onglet fermé — Rouvrir »), même pilule
 * que [NyxToast] : `raised` bordé de `line`, point `accent`, action en
 * `accent`. Une seule à la fois par écran ; [DURATION_MS] puis fondu.
 * Minuteries annulées au détachement (aucune fuite) ; annoncée à TalkBack.
 */
object NyxSnackbar {
    const val DURATION_MS = 5000L
    private const val ANIM_MS = 180L
    private const val TAG = "nyx-snackbar"

    fun show(activity: Activity, text: CharSequence, action: CharSequence, onAction: () -> Unit) {
        if (activity.isFinishing || activity.isDestroyed) return
        val content = activity.findViewById<FrameLayout>(android.R.id.content) ?: return
        val bar = content.findViewWithTag<Bar>(TAG) ?: Bar(activity).also { content.addView(it) }
        bar.show(text, action, onAction)
    }

    /** Ferme la pilule en cours (onglet rouvert autrement, écran qui change). */
    fun dismiss(activity: Activity) {
        activity.findViewById<FrameLayout>(android.R.id.content)?.findViewWithTag<Bar>(TAG)?.hide()
    }

    private class Bar(activity: Activity) : LinearLayout(activity) {
        private val density = resources.displayMetrics.density
        private fun dp(v: Int) = (v * density + 0.5f).toInt()

        private val dot = View(activity)
        private val label = TextView(activity)
        private val button = TextView(activity)
        private val timeout = Runnable { hide() }
        private var insetBottom = 0

        init {
            tag = TAG
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(16), dp(4), dp(6), dp(4))
            elevation = dp(8).toFloat()
            alpha = 0f
            visibility = GONE
            addView(dot, LayoutParams(dp(6), dp(6)).apply { marginEnd = dp(10) })
            label.textSize = 14f
            label.maxLines = 2
            addView(label, LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            button.textSize = 14f
            button.gravity = Gravity.CENTER
            button.minHeight = dp(44)
            button.setPadding(dp(14), 0, dp(14), 0)
            button.isClickable = true
            button.isFocusable = true
            addView(button, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            layoutParams = FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM,
            )
            ViewCompat.setOnApplyWindowInsetsListener(this) { _, insets ->
                insetBottom = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime()).bottom
                place()
                insets
            }
        }

        private fun place() {
            val lp = layoutParams as? FrameLayout.LayoutParams ?: return
            // Au-dessus du bouton « + Nouvel onglet » de la grille et de la barre du bas.
            lp.setMargins(dp(14), 0, dp(14), insetBottom + dp(76))
            layoutParams = lp
        }

        fun show(text: CharSequence, action: CharSequence, onAction: () -> Unit) {
            val p = NyxTheme.of(context)
            background = NyxTheme.rounded(context, p.raised, p.line, 22f)
            dot.background = NyxTheme.rounded(context, p.accent, 0, 3f)
            label.text = text
            label.setTextColor(p.text)
            button.text = action
            button.setTextColor(p.accent)
            NyxTheme.font(label, p)
            NyxTheme.font(button, p, bold = true)
            if (p.textFont == null) button.typeface = android.graphics.Typeface.DEFAULT_BOLD
            button.setOnClickListener {
                hide()
                onAction()
            }
            removeCallbacks(timeout)
            bringToFront()
            ViewCompat.getRootWindowInsets(this)?.let {
                insetBottom = it.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime()).bottom
            }
            place()
            animate().cancel()
            if (visibility != VISIBLE) {
                visibility = VISIBLE
                translationY = dp(12).toFloat()
            }
            animate().alpha(1f).translationY(0f).setDuration(ANIM_MS).setInterpolator(DecelerateInterpolator()).start()
            announceForAccessibility("$text. $action")
            postDelayed(timeout, DURATION_MS)
        }

        fun hide() {
            removeCallbacks(timeout)
            // L'action (adresse d'un onglet, peut-être privé) n'est pas gardée au-delà.
            button.setOnClickListener(null)
            if (visibility != VISIBLE) return
            animate().cancel()
            animate().alpha(0f).translationY(dp(8).toFloat()).setDuration(ANIM_MS)
                .withEndAction { visibility = GONE }.start()
        }

        override fun onDetachedFromWindow() {
            removeCallbacks(timeout)
            animate().cancel()
            super.onDetachedFromWindow()
        }
    }
}
