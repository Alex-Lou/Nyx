package io.nyx.browser

import android.animation.ValueAnimator
import android.app.Activity
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.FrameLayout
import androidx.core.content.ContextCompat

/**
 * Animation d'ouverture 3D sur Android : l'écran de démarrage du système
 * ne montre que l'icône ; la scène choisie ([SplashPrefs]) est jouée juste
 * après, dans un calque plein écran posé sur l'écran principal au moment
 * où l'icône s'efface (même fond de nuit : passage sans coupure).
 *
 * Jamais un frein :
 * · démarrage à froid seulement (une fois par processus, jamais après une
 *   rotation ni un retour à l'appli) ;
 * · retiré dès que le premier onglet est prêt ([ready]), et au plus tard
 *   1,8 s + 0,3 s de fondu après son apparition ; un toucher l'efface ;
 * · animations coupées : image finale seule, brièvement ; « Aucune » :
 *   rien du tout ;
 * · à la fin, la WebView est retirée et détruite (contexte WebGL et
 *   processus de rendu rendus), minuteries annulées : aucune fuite.
 *
 * Installation neuve : la scène se joue avant l'accueil ([Onboarding],
 * qui saute alors son propre lever de rideau).
 */
class SplashOverlay private constructor(
    private val activity: Activity,
    private val choice: String,
    private val reduce: Boolean,
    private val onFinished: () -> Unit,
) {
    private val handler = Handler(Looper.getMainLooper())
    private var frame: FrameLayout? = null
    private var web: WebView? = null
    private var ending = false
    private var readyEarly = false
    private var finished = false

    /**
     * Pose le calque (sortie de l'écran de démarrage du système). `false` :
     * rien à jouer (onglet déjà prêt, WebView indisponible).
     */
    fun attach(): Boolean {
        if (finished || frame != null) return frame != null
        if (readyEarly) return finish()
        val content = activity.findViewById<ViewGroup>(android.R.id.content) ?: return finish()
        val view = try {
            SplashWeb.create(activity, choice, "full", reduce) { handler.post { remove() } }
        } catch (e: RuntimeException) {
            // WebView absente ou en cours de mise à jour : démarrage direct.
            return finish()
        }
        // Un toucher efface la scène (jamais d'attente imposée).
        val host = object : FrameLayout(activity) {
            override fun onInterceptTouchEvent(ev: MotionEvent): Boolean = true
        }
        host.setBackgroundColor(ContextCompat.getColor(activity, R.color.nyx_splash_bg))
        host.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        host.isClickable = true
        host.setOnClickListener { end() }
        host.addView(view, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        content.addView(host, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        frame = host
        web = view
        handler.postDelayed({ end() }, if (reduce) STILL_MS else SplashPrefs.DURATION_MS)
        return true
    }

    /** Premier onglet prêt : fondu tout de suite (ou rien, s'il n'est pas encore posé). */
    fun ready() {
        if (frame == null) readyEarly = true else end()
    }

    /** Écran détruit : retrait immédiat. */
    fun release() {
        remove()
    }

    private fun end() {
        val host = frame ?: return
        if (ending) return
        ending = true
        handler.removeCallbacksAndMessages(null)
        if (reduce || !ValueAnimator.areAnimatorsEnabled()) {
            remove()
            return
        }
        host.animate().alpha(0f).setDuration(SplashPrefs.FADE_MS).withEndAction { remove() }.start()
        // Filet : retiré même si l'animation n'aboutit pas (vue détachée).
        handler.postDelayed({ remove() }, SplashPrefs.FADE_MS + SAFETY_MS)
    }

    private fun remove() {
        handler.removeCallbacksAndMessages(null)
        web?.let { SplashWeb.destroy(it) }
        web = null
        frame?.let { host ->
            host.animate().cancel()
            (host.parent as? ViewGroup)?.removeView(host)
        }
        frame = null
        finish()
    }

    private fun finish(): Boolean {
        if (!finished) {
            finished = true
            onFinished()
        }
        return false
    }

    companion object {
        /** Image finale tenue quand les animations sont coupées. */
        private const val STILL_MS = 900L
        private const val SAFETY_MS = 200L

        /** Démarrage à froid déjà servi dans ce processus. */
        @Volatile private var coldStartServed = false

        /**
         * À appeler dans `onCreate` : calque à jouer (démarrage à froid,
         * choix ≠ « Aucune »), ou `null`. [onFinished] : calque retiré.
         */
        fun prepare(activity: Activity, savedInstanceState: Bundle?, onFinished: () -> Unit): SplashOverlay? {
            val cold = !coldStartServed && savedInstanceState == null
            coldStartServed = true
            if (!cold) return null
            val choice = SplashPrefs.choice(activity)
            if (choice == SplashPrefs.AUCUNE) return null
            return SplashOverlay(activity, choice, !ValueAnimator.areAnimatorsEnabled(), onFinished)
        }
    }
}
