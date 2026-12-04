package io.nyx.browser

import android.app.Activity
import android.content.Context
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

/**
 * Message bref aux couleurs de Nyx (remplace le toast gris du système) :
 * pilule `raised` bordée de `line`, point `accent`, en bas de l'écran,
 * au-dessus des barres système et du clavier.
 *
 * Une seule pilule par écran (la suivante remplace la précédente). Vue
 * ajoutée au contenu de l'activité : elle disparaît avec elle, et ses
 * minuteries sont annulées au détachement (aucune fuite). Annoncée à
 * TalkBack. Sans activité vivante (contexte d'application, écran qui se
 * ferme) : toast système.
 */
object NyxToast {

    private const val SHORT_MS = 2200L
    private const val LONG_MS = 3500L
    private const val ANIM_MS = 180L

    fun show(context: Context, text: Int, long: Boolean = false) =
        show(context, context.getString(text), long)

    fun show(context: Context, text: CharSequence, long: Boolean = false) {
        val activity = context as? Activity
        val content = activity?.takeIf { !it.isFinishing && !it.isDestroyed }
            ?.findViewById<FrameLayout>(android.R.id.content)
        if (content == null || !content.isAttachedToWindow) {
            Toast.makeText(context.applicationContext, text, if (long) Toast.LENGTH_LONG else Toast.LENGTH_SHORT).show()
            return
        }
        val pill = (content.findViewWithTag<Pill>(TAG) ?: Pill(activity).also { content.addView(it) })
        pill.show(text, if (long) LONG_MS else SHORT_MS)
    }

    private const val TAG = "nyx-toast"

    private class Pill(activity: Activity) : LinearLayout(activity) {
        private val density = resources.displayMetrics.density
        private fun dp(v: Int) = (v * density + 0.5f).toInt()

        private val label = TextView(activity)
        private val dot = View(activity)
        private val hide = Runnable { fadeOut() }
        private var insetBottom = 0

        init {
            tag = TAG
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(16), dp(11), dp(18), dp(11))
            elevation = dp(6).toFloat()
            alpha = 0f
            visibility = GONE
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
            addView(dot, LayoutParams(dp(6), dp(6)).apply { marginEnd = dp(10) })
            label.textSize = 14f
            label.maxLines = 3
            addView(label, LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            layoutParams = FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL,
            )
            ViewCompat.setOnApplyWindowInsetsListener(this) { _, insets ->
                insetBottom = insets.getInsets(
                    WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime(),
                ).bottom
                place()
                insets
            }
        }

        private fun place() {
            val lp = layoutParams as? FrameLayout.LayoutParams ?: return
            val side = dp(24)
            lp.setMargins(side, 0, side, insetBottom + dp(28))
            layoutParams = lp
        }

        fun show(text: CharSequence, duration: Long) {
            val p = NyxTheme.of(context)
            background = NyxTheme.rounded(context, p.raised, p.line, 22f)
            dot.background = NyxTheme.rounded(context, p.accent, 0, 3f)
            label.text = text
            label.setTextColor(p.text)
            NyxTheme.font(label, p)
            removeCallbacks(hide)
            bringToFront()
            ViewCompat.requestApplyInsets(this)
            place()
            animate().cancel()
            if (visibility != VISIBLE) {
                visibility = VISIBLE
                translationY = dp(12).toFloat()
            }
            animate().alpha(1f).translationY(0f).setDuration(ANIM_MS)
                .setInterpolator(DecelerateInterpolator()).start()
            announceForAccessibility(text)
            postDelayed(hide, duration)
        }

        private fun fadeOut() {
            animate().cancel()
            animate().alpha(0f).translationY(dp(8).toFloat()).setDuration(ANIM_MS)
                .withEndAction { visibility = GONE }.start()
        }

        override fun onDetachedFromWindow() {
            removeCallbacks(hide)
            animate().cancel()
            super.onDetachedFromWindow()
        }
    }
}
