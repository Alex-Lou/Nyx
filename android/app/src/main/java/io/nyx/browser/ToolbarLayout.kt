package io.nyx.browser

import android.animation.ValueAnimator
import android.os.SystemClock
import android.graphics.drawable.Drawable
import android.view.View
import android.view.ViewGroup
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.core.graphics.ColorUtils
import androidx.core.view.doOnPreDraw

/**
 * Place de la barre d'outils dans l'écran principal, sans toucher au XML :
 *
 * * barre en haut (défaut) ou en bas, au-dessus de la barre de navigation
 *   et du clavier (« Barre d'adresse en bas », [ComfortPrefs]) ; en bas,
 *   pilule de verre arrondie comme sur la maquette ;
 * * cadre de geste autour de la barre ([BarSwipeFrame]) et « Tirer pour
 *   actualiser » autour des pages ([NyxSwipeRefresh]) ;
 * * barre repliée en lisant (défilement vers le bas), rendue en remontant,
 *   en haut de page, au chargement, au clavier… Jamais repliée si la page
 *   tient dans l'écran ni pendant une saisie ([blocked]).
 *
 * Repli : une seule mise en page par bascule (la page glisse avec la
 * barre, puis la barre passe `GONE`) — rien par image.
 */
class ToolbarLayout(
    private val root: LinearLayout,
    private val toolbar: View,
    private val progress: View,
    container: FrameLayout,
    /** Repli interdit maintenant (saisie, recherche dans la page, plein écran…). */
    private val blocked: () -> Boolean,
) {
    private val context = root.context
    private val density = context.resources.displayMetrics.density
    private fun dp(v: Int) = (v * density + 0.5f).toInt()

    /** Cadre de la barre (geste horizontal → onglet voisin). */
    val bar = BarSwipeFrame(context)

    /** Cadre des pages (tirer pour actualiser). */
    val swipe = NyxSwipeRefresh(context)

    private val originalBackground: Drawable? = toolbar.background
    private var bottom = false
    private var applied = false

    /** Barre repliée par la lecture. */
    var isHidden = false
        private set
    private var accum = 0
    private var barHeight = 0
    /** Fin de la période où les défilements sont ceux de la remise en page. */
    private var settleUntil = 0L

    private fun settle() {
        settleUntil = SystemClock.uptimeMillis() + ANIM_MS + SETTLE_MS
    }

    init {
        wrap(toolbar, bar)
        wrap(container, swipe)
    }

    /** Remplace [child] par [frame] (mêmes paramètres de mise en page), [child] dedans. */
    private fun wrap(child: View, frame: ViewGroup) {
        val index = root.indexOfChild(child)
        val lp = child.layoutParams
        root.removeView(child)
        // ViewGroup : le cadre peut être un FrameLayout ou un SwipeRefreshLayout.
        frame.addView(child, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, frameChildHeight(lp)))
        root.addView(frame, index, lp)
    }

    private fun frameChildHeight(lp: ViewGroup.LayoutParams): Int =
        if (lp.height == 0) ViewGroup.LayoutParams.MATCH_PARENT else lp.height

    val isBottom: Boolean get() = bottom

    /** Position et habillage selon le réglage et la palette (idempotent). */
    fun apply() {
        val wantBottom = ComfortPrefs.bottomBar(context)
        if (!applied || wantBottom != bottom) {
            applied = true
            reset()
            bottom = wantBottom
            root.removeView(bar)
            root.removeView(progress)
            val barLp = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            val progressLp = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(2))
            if (bottom) {
                root.addView(progress, progressLp)
                root.addView(bar, barLp)
            } else {
                root.addView(bar, 0, barLp)
                root.addView(progress, 1, progressLp)
            }
        }
        style()
    }

    /** En bas : pilule de verre (marges, coins 22 dp) ; en haut : barre d'origine. */
    private fun style() {
        val lp = toolbar.layoutParams as FrameLayout.LayoutParams
        if (bottom) {
            val p = NyxTheme.of(context)
            toolbar.background = NyxTheme.rounded(context, ColorUtils.setAlphaComponent(p.surface, 0xEB), p.line, 22f)
            lp.setMargins(dp(10), dp(4), dp(10), dp(8))
        } else {
            toolbar.background = originalBackground
            lp.setMargins(0, 0, 0, 0)
        }
        toolbar.layoutParams = lp
    }

    // ── Repli en lisant ──────────────────────────────────────────────────

    /** Défilement de la page affichée (thread UI, `OnScrollChangeListener`). */
    fun onScroll(webView: View, scrollY: Int, oldScrollY: Int) {
        val dy = scrollY - oldScrollY
        // Juste après un repli ou un retour, la page change de hauteur : le
        // site se remet en page et le navigateur corrige le défilement
        // (ancrage). Ces mouvements-là ne viennent pas du doigt ; y réagir
        // relançait la bascule inverse, d'où les saccades et la page qui
        // « revient plus haut ». On les ignore le temps que tout se pose.
        if (SystemClock.uptimeMillis() < settleUntil) {
            accum = 0
            return
        }
        if (scrollY <= 0) {
            accum = 0
            reveal()
            return
        }
        if (dy > 0) {
            accum = maxOf(0, accum) + dy
            if (accum > dp(HIDE_DP) && scrollY > bar.height && canHide(webView)) hide()
        } else if (dy < 0) {
            accum = minOf(0, accum) + dy
            if (accum < -dp(SHOW_DP)) reveal()
        }
    }

    private fun canHide(webView: View): Boolean =
        ComfortPrefs.hideOnScroll(context) && !blocked() &&
            // Page plus courte que l'écran : rien à gagner.
            (webView.canScrollVertically(1) || webView.canScrollVertically(-1))

    private fun movers(): List<View> = if (bottom) listOf(bar) else listOf(bar, progress, swipe)

    private fun hide() {
        if (isHidden) return
        val h = bar.height
        if (h <= 0) return
        isHidden = true
        barHeight = h
        accum = 0
        settle()
        val shift = if (bottom) h.toFloat() else -h.toFloat()
        if (!ValueAnimator.areAnimatorsEnabled()) {
            bar.visibility = View.GONE
            return
        }
        val views = movers()
        for (v in views) {
            v.animate().cancel()
            val anim = v.animate().translationY(shift).setDuration(ANIM_MS).setInterpolator(DecelerateInterpolator())
            // Fin du glissement : une seule mise en page, la barre passe GONE.
            if (v === bar) {
                anim.withEndAction {
                    if (!isHidden) return@withEndAction
                    bar.visibility = View.GONE
                    for (m in views) m.translationY = 0f
                }
            }
            anim.start()
        }
    }

    /** Barre rendue (défilement vers le haut, chargement, clavier, onglet changé…). */
    fun reveal(animate: Boolean = true) {
        accum = 0
        if (!isHidden) return
        isHidden = false
        settle()
        val views = movers()
        for (v in views) v.animate().cancel()
        if (bar.visibility == View.VISIBLE) {
            // Repli interrompu en route : retour depuis la position actuelle.
            for (v in views) {
                if (animate && ValueAnimator.areAnimatorsEnabled()) {
                    v.animate().translationY(0f).setDuration(ANIM_MS).setInterpolator(DecelerateInterpolator()).start()
                } else {
                    v.translationY = 0f
                }
            }
            return
        }
        bar.visibility = View.VISIBLE
        if (!animate || !ValueAnimator.areAnimatorsEnabled() || barHeight <= 0) {
            for (v in views) v.translationY = 0f
            return
        }
        val shift = if (bottom) barHeight.toFloat() else -barHeight.toFloat()
        // Après la mise en page (barre revenue) : tout part de l'ancienne place.
        bar.doOnPreDraw {
            if (isHidden) return@doOnPreDraw
            for (v in views) {
                v.translationY = shift
                v.animate().translationY(0f).setDuration(ANIM_MS).setInterpolator(DecelerateInterpolator()).start()
            }
        }
    }

    /** Barre forcée visible et sans animation en cours (PiP, plein écran, écran recréé). */
    fun reset() {
        reveal(animate = false)
        for (v in movers()) {
            v.animate().cancel()
            v.translationY = 0f
        }
    }

    private companion object {
        const val HIDE_DP = 24
        // Retour de la barre : un vrai geste vers le haut, pas un petit
        // recul de la page pendant la lecture.
        const val SHOW_DP = 48
        const val SETTLE_MS = 350L
        const val ANIM_MS = 180L
    }
}
