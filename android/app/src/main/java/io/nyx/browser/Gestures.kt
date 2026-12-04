package io.nyx.browser

import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout
import kotlin.math.abs

/**
 * Cadre posé autour de la barre d'outils : un glisser horizontal franc
 * (pas un tapotement, pas un défilement de texte) passe à l'onglet voisin.
 * Le geste est pris à la barre seulement, jamais à la page.
 *
 * La barre suit le doigt (à moitié), puis sort d'un côté et revient de
 * l'autre avec le nouvel onglet ; petit retour haptique. Sans voisin :
 * elle revient en place. Animations coupées : bascule sèche.
 */
class BarSwipeFrame(context: Context) : FrameLayout(context) {

    /** Geste permis maintenant (réglage, champ d'adresse sans focus…). */
    var allowed: () -> Boolean = { false }

    /** Onglet voisin dans la direction `+1` (suivant) ou `-1` (précédent) ? */
    var hasNeighbour: (Int) -> Boolean = { false }

    /** Passe à l'onglet voisin. */
    var onSwipe: (Int) -> Unit = {}

    private val density = resources.displayMetrics.density
    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private val minFling = ViewConfiguration.get(context).scaledMinimumFlingVelocity
    private var downX = 0f
    private var downY = 0f
    private var dragging = false
    private var tracking = false
    private var velocity: VelocityTracker? = null

    private val content: View? get() = if (childCount > 0) getChildAt(0) else null

    override fun onInterceptTouchEvent(ev: MotionEvent): Boolean = track(ev)

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(ev: MotionEvent): Boolean {
        val wasDragging = dragging
        val handled = track(ev)
        if (!wasDragging && !dragging) return handled || ev.actionMasked == MotionEvent.ACTION_DOWN && tracking
        return true
    }

    /** Suivi commun (interception et toucher direct) ; vrai dès que le geste est à nous. */
    private fun track(ev: MotionEvent): Boolean {
        when (ev.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                dragging = false
                tracking = allowed()
                if (!tracking) return false
                downX = ev.rawX
                downY = ev.rawY
                velocity?.recycle()
                velocity = VelocityTracker.obtain().also { it.addMovement(ev) }
            }
            MotionEvent.ACTION_MOVE -> {
                if (!tracking) return false
                velocity?.addMovement(ev)
                val dx = ev.rawX - downX
                val dy = ev.rawY - downY
                if (!dragging && abs(dx) > slop * 2 && abs(dx) > abs(dy) * 2) {
                    dragging = true
                    parent?.requestDisallowInterceptTouchEvent(true)
                }
                if (dragging) follow(dx)
            }
            MotionEvent.ACTION_UP -> {
                if (dragging) {
                    velocity?.addMovement(ev)
                    velocity?.computeCurrentVelocity(1000)
                    finish(ev.rawX - downX, velocity?.xVelocity ?: 0f)
                }
                reset()
                return false
            }
            MotionEvent.ACTION_CANCEL -> {
                if (dragging) settle()
                reset()
                return false
            }
        }
        return dragging
    }

    private fun reset() {
        tracking = false
        dragging = false
        velocity?.recycle()
        velocity = null
    }

    private fun follow(dx: Float) {
        val v = content ?: return
        v.translationX = dx * 0.5f
        v.alpha = 1f - (abs(dx) / width.coerceAtLeast(1)).coerceAtMost(0.4f)
    }

    private fun finish(dx: Float, vx: Float) {
        val far = abs(dx) > 72 * density
        val flung = abs(vx) > minFling * 4 && (vx < 0) == (dx < 0) && abs(dx) > 24 * density
        // Doigt vers la gauche → onglet suivant.
        val dir = if (dx < 0) 1 else -1
        if (!(far || flung) || !hasNeighbour(dir)) {
            settle()
            return
        }
        performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
        val v = content
        if (v == null || !ValueAnimator.areAnimatorsEnabled()) {
            v?.translationX = 0f
            v?.alpha = 1f
            onSwipe(dir)
            return
        }
        val shift = width * 0.25f
        v.animate().cancel()
        v.animate().translationX(-dir * shift).alpha(0f).setDuration(110L)
            .setInterpolator(DecelerateInterpolator())
            .withEndAction {
                onSwipe(dir)
                v.translationX = dir * shift
                v.animate().translationX(0f).alpha(1f).setDuration(180L)
                    .setInterpolator(DecelerateInterpolator()).start()
            }.start()
    }

    /** Retour en place. */
    private fun settle() {
        val v = content ?: return
        v.animate().cancel()
        v.animate().translationX(0f).alpha(1f).setDuration(160L).setInterpolator(DecelerateInterpolator()).start()
    }

    override fun onDetachedFromWindow() {
        content?.animate()?.cancel()
        reset()
        super.onDetachedFromWindow()
    }
}

/**
 * [SwipeRefreshLayout] qui prévient au premier contact ([onDown]) : la
 * décision « page tout en haut ? » est prise à cet instant, puis confirmée
 * par la page elle-même (cf. [PullToRefresh]).
 */
class NyxSwipeRefresh(context: Context) : SwipeRefreshLayout(context) {
    var onDown: ((Float, Float) -> Unit)? = null
    var onDownDone: (() -> Unit)? = null

    override fun onInterceptTouchEvent(ev: MotionEvent): Boolean {
        if (ev.actionMasked == MotionEvent.ACTION_DOWN) {
            onDown?.invoke(ev.x, ev.y)
            val r = super.onInterceptTouchEvent(ev)
            onDownDone?.invoke()
            return r
        }
        return super.onInterceptTouchEvent(ev)
    }
}

/**
 * « Tirer pour actualiser », prudent : seulement si la WebView est tout en
 * haut ET si la page confirme (script court au premier contact) que rien
 * sous le doigt n'a défilé, ne gère pas lui-même le glisser (cartes,
 * canvas, `touch-action`), et ne demande pas `overscroll-behavior` à elle.
 * Tant que la page n'a pas répondu, le geste reste à la page : mieux vaut
 * ne pas actualiser qu'actualiser par erreur. Jamais sur la page Nouvel
 * onglet (on y fait glisser l'animation), en plein écran ou pendant la
 * saisie d'une adresse.
 */
class PullToRefresh(
    private val swipe: NyxSwipeRefresh,
    private val current: () -> BrowserTab?,
    private val blocked: () -> Boolean,
) {
    private val main = Handler(Looper.getMainLooper())
    private var token = 0
    private var downPhase = false
    private var nativeOk = false
    private var pageOk = false
    private val stop = Runnable { swipe.isRefreshing = false }

    init {
        swipe.setOnChildScrollUpCallback { _, _ -> !(nativeOk && (downPhase || pageOk)) }
        swipe.onDown = { x, y -> onDown(x, y) }
        swipe.onDownDone = { downPhase = false }
        swipe.setOnRefreshListener {
            val webView = current()?.webViewOrNull
            if (webView == null) {
                swipe.isRefreshing = false
            } else {
                webView.reload()
                main.removeCallbacks(stop)
                main.postDelayed(stop, MAX_SPIN_MS)
            }
        }
        applyPrefs()
    }

    /** Réglage et palette en vigueur. */
    fun applyPrefs() {
        swipe.isEnabled = ComfortPrefs.pullToRefresh(swipe.context)
        val p = NyxTheme.of(swipe.context)
        swipe.setColorSchemeColors(p.accent, p.accent2)
        swipe.setProgressBackgroundColorSchemeColor(p.raised)
    }

    /** Progression de l'onglet affiché : rond arrêté une fois la page chargée. */
    fun onProgress(progress: Int) {
        if (swipe.isRefreshing && progress >= 100) {
            main.removeCallbacks(stop)
            swipe.isRefreshing = false
        }
    }

    /** Écran détruit. */
    fun release() {
        main.removeCallbacks(stop)
        swipe.onDown = null
        swipe.onDownDone = null
        token++
    }

    private fun onDown(x: Float, y: Float) {
        val t = ++token
        pageOk = false
        nativeOk = false
        downPhase = true
        if (!swipe.isEnabled || blocked()) return
        val tab = current() ?: return
        val webView = tab.webViewOrNull ?: return
        if (NewTabPage.isNewTab(tab.pageUrl) || webView.scrollY > 0 || webView.canScrollVertically(-1)) return
        nativeOk = true
        webView.evaluateJavascript(String.format(java.util.Locale.ROOT, TOP_CHECK, x, y)) { result ->
            if (t == token && result == "true") pageOk = true
        }
    }

    private companion object {
        /** Rond de chargement : jamais plus de 10 s. */
        const val MAX_SPIN_MS = 10_000L

        /**
         * Page tout en haut sous le doigt ? Faux au moindre doute : document
         * ou conteneur défilé, `overscroll-behavior` demandé par la page,
         * élément qui gère le glisser lui-même.
         */
        const val TOP_CHECK = "(function(x,y){try{" +
            "var d=document,r=window.devicePixelRatio||1,s=d.scrollingElement;" +
            "if(window.scrollY>0||(s&&s.scrollTop>0))return false;" +
            "var ob=getComputedStyle(d.documentElement).overscrollBehaviorY;" +
            "if(ob&&ob!=='auto')return false;" +
            "var e=d.elementFromPoint(x/r,y/r);" +
            "for(var n=0;e&&n<40;n++,e=e.parentElement){" +
            "if(e.scrollTop>0)return false;" +
            "var t=e.tagName;if(t==='CANVAS'||t==='IFRAME'||t==='VIDEO'||t==='EMBED'||t==='OBJECT'||t==='TEXTAREA'||t==='SELECT')return false;" +
            "var c=getComputedStyle(e),ta=c.touchAction;" +
            "if(ta&&ta!=='auto'&&ta!=='manipulation'&&ta.indexOf('pan-y')<0)return false;" +
            "if(c.overscrollBehaviorY&&c.overscrollBehaviorY!=='auto'&&e.scrollHeight>e.clientHeight)return false;}" +
            "return true;}catch(_){return false;}})(%.1f,%.1f)"
    }
}
