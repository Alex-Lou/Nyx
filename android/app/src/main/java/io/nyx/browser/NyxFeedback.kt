package io.nyx.browser

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PathMeasure
import android.os.Build
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.animation.DecelerateInterpolator
import androidx.core.graphics.ColorUtils
import com.google.android.material.button.MaterialButton
import com.google.android.material.progressindicator.CircularProgressIndicatorSpec
import com.google.android.material.progressindicator.IndeterminateDrawable

/**
 * Retours clairs pour les actions longues ou importantes :
 * - [busy] : le bouton montre un petit cercle qui tourne et ne répond plus ;
 * - [Badge] : pastille ronde qui se dessine (coche « fait », croix « échec ») ;
 * - [success] / [failure] : légère vibration (sans permission : retour
 *   haptique du système, respecte le réglage « vibrations » de l'appareil).
 *
 * Aucune animation ne survit à sa vue (annulée au détachement).
 */
object NyxFeedback {

    /** Bouton occupé : cercle animé à la place du texte d'action, clics ignorés. */
    fun busy(button: MaterialButton, on: Boolean, label: CharSequence? = null) {
        if (on) {
            if (button.getTag(R.id.nyx_busy_label) == null) button.setTag(R.id.nyx_busy_label, button.text)
            val p = NyxTheme.of(button.context)
            val spec = CircularProgressIndicatorSpec(
                button.context,
                null,
                0,
                com.google.android.material.R.style.Widget_Material3_CircularProgressIndicator_ExtraSmall,
            ).apply {
                indicatorColors = intArrayOf(button.currentTextColor)
                trackColor = ColorUtils.setAlphaComponent(p.text, 0)
            }
            button.icon = IndeterminateDrawable.createCircularDrawable(button.context, spec)
            button.iconGravity = MaterialButton.ICON_GRAVITY_TEXT_START
            if (label != null) button.text = label
            button.isEnabled = false
        } else {
            button.icon = null
            (button.getTag(R.id.nyx_busy_label) as? CharSequence)?.let { button.text = it }
            button.setTag(R.id.nyx_busy_label, null)
            button.isEnabled = true
        }
    }

    fun success(view: View) {
        val c = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.CONFIRM else HapticFeedbackConstants.CONTEXT_CLICK
        view.performHapticFeedback(c)
    }

    fun failure(view: View) {
        val c = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.REJECT else HapticFeedbackConstants.LONG_PRESS
        view.performHapticFeedback(c)
    }

    /**
     * Pastille ronde (couleur [ok] : accent, sinon danger) dont le trait se
     * dessine en ~450 ms. Taille fixée par le parent (carré conseillé).
     */
    class Badge(context: Context, private val ok: Boolean) : View(context) {
        private val p = NyxTheme.of(context)
        private val color = if (ok) p.accent else p.danger
        private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = ColorUtils.setAlphaComponent(color, 0x2E) }
        private val ring = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            this.color = color
        }
        private val mark = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
            this.color = color
        }
        private val path = Path()
        private val part = Path()
        private val measure = PathMeasure()
        private var length = 0f
        private var t = 0f
        private var anim: ValueAnimator? = null

        init {
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        }

        override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
            val s = minOf(w, h).toFloat()
            val cx = w / 2f
            val cy = h / 2f
            ring.strokeWidth = s * 0.045f
            mark.strokeWidth = s * 0.085f
            path.reset()
            if (ok) {
                path.moveTo(cx - s * 0.2f, cy + s * 0.01f)
                path.lineTo(cx - s * 0.05f, cy + s * 0.16f)
                path.lineTo(cx + s * 0.22f, cy - s * 0.14f)
            } else {
                val d = s * 0.16f
                path.moveTo(cx - d, cy - d)
                path.lineTo(cx + d, cy + d)
                path.moveTo(cx + d, cy - d)
                path.lineTo(cx - d, cy + d)
            }
            measure.setPath(path, false)
            length = 0f
            do { length += measure.length } while (measure.nextContour())
        }

        override fun onAttachedToWindow() {
            super.onAttachedToWindow()
            anim = ValueAnimator.ofFloat(0f, 1f).apply {
                duration = 450L
                startDelay = 80L
                interpolator = DecelerateInterpolator()
                addUpdateListener {
                    t = it.animatedValue as Float
                    invalidate()
                }
                start()
            }
        }

        override fun onDetachedFromWindow() {
            anim?.cancel()
            anim = null
            super.onDetachedFromWindow()
        }

        override fun onDraw(canvas: Canvas) {
            val s = minOf(width, height).toFloat()
            val r = s / 2f - ring.strokeWidth
            val scale = 0.85f + 0.15f * t
            canvas.save()
            canvas.scale(scale, scale, width / 2f, height / 2f)
            canvas.drawCircle(width / 2f, height / 2f, r, fill)
            canvas.drawCircle(width / 2f, height / 2f, r, ring)
            // Trait dessiné progressivement, contour après contour.
            var budget = length * t
            part.reset()
            measure.setPath(path, false)
            do {
                val l = measure.length
                if (budget <= 0f) break
                measure.getSegment(0f, minOf(l, budget), part, true)
                budget -= l
            } while (measure.nextContour())
            canvas.drawPath(part, mark)
            canvas.restore()
        }
    }
}
