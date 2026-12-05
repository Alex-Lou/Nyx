package io.nyx.browser

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.LinearGradient
import android.graphics.Shader
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.LayerDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.core.graphics.ColorUtils
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

/**
 * Accueil de première ouverture (installation neuve seulement, cf.
 * [OnboardingState]) : petit lever de rideau « Nyx · une lumière plus
 * douce » (≈ 1,6 s, prolonge la sortie du splash ; rien d'animé si les
 * animations sont coupées), puis quatre écrans ([OnboardingSteps]) avec
 * « Suivant », « Passer » et des points.
 *
 * Tout ce qui est choisi s'applique aussitôt (ambiance de la page
 * Nouvel onglet, couleurs WuOS, barre en haut / en bas, gestes, niveau
 * NyxGuard) et reste modifiable dans les Réglages. Le coffre : sa
 * bienvenue habituelle est remplacée par le dernier écran (même logique,
 * [VaultDialogs.later] ou [VaultDialogs.createMaster]).
 *
 * Vue posée sur le contenu de l'écran principal, retirée à la fin ; Retour
 * revient à l'écran précédent.
 */
class Onboarding(private val activity: AppCompatActivity, private val host: Host) : OnboardingSteps.Choices {

    interface Host {
        /** Ambiance choisie : à poser dans la page Nouvel onglet ouverte. */
        fun themeChosen()

        /** Accueil terminé (vue retirée). */
        fun onboardingDone()
    }

    private val density = activity.resources.displayMetrics.density
    private fun dp(v: Int) = (v * density + 0.5f).toInt()
    private val animate = ValueAnimator.areAnimatorsEnabled()

    private var overlay: FrameLayout? = null
    private var stepHost: FrameLayout? = null
    private var dots: LinearLayout? = null
    private var next: TextView? = null
    private var index = 0
    private var steps: OnboardingSteps? = null

    /** Coffre à créer (premier lancement), fourni par [VaultDialogs.start]. */
    private var vaultReady: (() -> Unit)? = null
    private var vaultHandled = false
    private var finished = false

    // ── Choix (appliqués tout de suite) ──────────────────────────────────

    override var theme: String = OnboardingState.DEFAULT_THEME
        set(value) {
            field = value
            OnboardingState.setPendingTheme(activity, value)
            host.themeChosen()
        }

    override var bottomBar: Boolean
        get() = ComfortPrefs.bottomBar(activity)
        set(value) = ComfortPrefs.setBottomBar(activity, value)

    override var gestures: Boolean
        get() = ComfortPrefs.pullToRefresh(activity) && ComfortPrefs.swipeTabs(activity)
        set(value) = ComfortPrefs.setGestures(activity, value)

    override var strict: Boolean
        get() = NyxGuardAndroid.level() == NyxGuardAndroid.LEVEL_STRICT
        set(value) = NyxGuardAndroid.setLevel(if (value) NyxGuardAndroid.LEVEL_STRICT else NyxGuardAndroid.LEVEL_STANDARD)

    override var master: Boolean = false

    override val vaultOffered: Boolean get() = !vaultHandled && NyxVault.loaded

    private val back = object : OnBackPressedCallback(false) {
        override fun handleOnBackPressed() {
            if (index > 0) go(index - 1)
        }
    }

    val isShowing: Boolean get() = overlay != null

    /**
     * [curtain] : petit lever de rideau « Nyx » ; `false` quand l'animation
     * d'ouverture 3D vient de le jouer ([SplashOverlay]).
     */
    fun show(curtain: Boolean = true) {
        if (overlay != null) return
        val content = activity.findViewById<FrameLayout>(android.R.id.content) ?: return
        OnboardingState.markSeen(activity)
        val p = NyxTheme.of(activity)
        steps = OnboardingSteps(NyxTheme.ui(activity), p, this)
        val frame = FrameLayout(activity).apply {
            background = night(p)
            isClickable = true
            isFocusable = true
        }
        overlay = frame
        content.addView(frame, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        activity.onBackPressedDispatcher.addCallback(activity, back)
        back.isEnabled = true

        val splash = splash(p)
        val main = mainColumn(p)
        frame.addView(main, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        frame.addView(splash, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        val insets: (WindowInsetsCompat) -> Unit = { w ->
            val bars = w.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
            main.setPadding(bars.left, bars.top, bars.right, bars.bottom)
        }
        ViewCompat.getRootWindowInsets(activity.window.decorView)?.let(insets)
        ViewCompat.setOnApplyWindowInsetsListener(frame) { _, w ->
            insets(w)
            w
        }
        render(0)

        // Lever de rideau : fondu entrant, pause, fondu sortant (≈ 1,6 s).
        if (!animate || !curtain) {
            frame.removeView(splash)
            return
        }
        main.alpha = 0f
        splash.alpha = 0f
        splash.animate().alpha(1f).setStartDelay(150L).setDuration(500L).setInterpolator(DecelerateInterpolator())
            .withEndAction {
                splash.animate().alpha(0f).setStartDelay(450L).setDuration(500L).setInterpolator(DecelerateInterpolator())
                    .withEndAction {
                        frame.removeView(splash)
                        main.animate().alpha(1f).setStartDelay(0L).setDuration(260L).start()
                    }.start()
            }.start()
    }

    /** Le coffre attend sa création : il sera créé à la fin de l'accueil. */
    fun attachVault(onReady: () -> Unit) {
        vaultReady = onReady
        if (finished) createVault()
    }

    // ── Construction ─────────────────────────────────────────────────────

    /** Nuit : fond `bg`, halo `accent2` en haut, plus sombre en bas. */
    private fun night(p: NyxPalette): LayerDrawable {
        val base = GradientDrawable(
            GradientDrawable.Orientation.TOP_BOTTOM,
            intArrayOf(ColorUtils.blendARGB(p.bg, p.accent2, 0.10f), p.bg, ColorUtils.blendARGB(p.bg, android.graphics.Color.BLACK, 0.25f)),
        )
        val glow = GradientDrawable().apply {
            gradientType = GradientDrawable.RADIAL_GRADIENT
            colors = intArrayOf(ColorUtils.setAlphaComponent(p.accent2, 0x33), ColorUtils.setAlphaComponent(p.accent2, 0))
            gradientRadius = 320 * density
            setGradientCenter(0.7f, 0.0f)
        }
        return LayerDrawable(arrayOf(base, glow))
    }

    private fun splash(p: NyxPalette): View = LinearLayout(activity).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        addView(wordmark(activity, p, 72f))
        addView(TextView(activity).apply {
            text = activity.getString(R.string.onb_tagline)
            textSize = 11f
            letterSpacing = 0.16f
            isAllCaps = true
            gravity = Gravity.CENTER
            setTextColor(p.muted)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(10) })
    }

    private fun mainColumn(p: NyxPalette): LinearLayout {
        val column = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        // « Passer », en haut à droite.
        val skip = TextView(activity).apply {
            text = activity.getString(R.string.onb_skip)
            textSize = 14f
            setTextColor(p.text2)
            gravity = Gravity.CENTER
            minHeight = dp(44)
            setPadding(dp(18), 0, dp(18), 0)
            isClickable = true
            isFocusable = true
            NyxTheme.font(this, p)
            setOnClickListener { finish() }
        }
        column.addView(skip, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            gravity = Gravity.END
            topMargin = dp(4)
        })
        val scroll = ScrollView(activity).apply {
            isFillViewport = true
            overScrollMode = View.OVER_SCROLL_NEVER
            isVerticalScrollBarEnabled = false
        }
        val hostFrame = FrameLayout(activity).apply { setPadding(dp(28), dp(12), dp(28), dp(12)) }
        scroll.addView(hostFrame, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        stepHost = hostFrame
        column.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        val bottom = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(28), dp(8), dp(20), dp(20))
        }
        val dotRow = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        }
        dots = dotRow
        bottom.addView(dotRow, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        val button = TextView(activity).apply {
            textSize = 15f
            gravity = Gravity.CENTER
            minHeight = dp(50)
            minWidth = dp(140)
            setPadding(dp(26), 0, dp(26), 0)
            setTextColor(p.onAccent)
            typeface = Typeface.DEFAULT_BOLD
            NyxTheme.font(this, p, bold = true)
            background = GradientDrawable(GradientDrawable.Orientation.LEFT_RIGHT, intArrayOf(p.accent2, p.accent)).apply {
                cornerRadius = 25 * density
            }
            isClickable = true
            isFocusable = true
            setOnClickListener { if (index >= (steps?.count ?: 1) - 1) finish() else go(index + 1) }
        }
        next = button
        bottom.addView(button)
        column.addView(bottom)
        return column
    }

    // ── Navigation ───────────────────────────────────────────────────────

    private fun go(target: Int) {
        val frame = stepHost ?: return
        val old = frame.getChildAt(0)
        if (old == null || !animate) {
            render(target)
            return
        }
        val forward = target > index
        old.animate().cancel()
        old.animate().alpha(0f).translationX(if (forward) -dp(24).toFloat() else dp(24).toFloat()).setDuration(120L)
            .withEndAction {
                render(target)
                frame.getChildAt(0)?.let { v ->
                    v.alpha = 0f
                    v.translationX = if (forward) dp(24).toFloat() else -dp(24).toFloat()
                    v.animate().alpha(1f).translationX(0f).setDuration(220L).setInterpolator(DecelerateInterpolator()).start()
                }
            }.start()
    }

    private fun render(target: Int) {
        val frame = stepHost ?: return
        val s = steps ?: return
        index = target.coerceIn(0, s.count - 1)
        frame.removeAllViews()
        frame.addView(s.build(index), FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER_VERTICAL))
        val p = NyxTheme.of(activity)
        dots?.let { row ->
            row.removeAllViews()
            for (i in 0 until s.count) {
                val on = i == index
                row.addView(View(activity).apply {
                    background = NyxTheme.rounded(activity, if (on) p.accent else ColorUtils.setAlphaComponent(p.text, 0x40), 0, 3f)
                }, LinearLayout.LayoutParams(dp(if (on) 18 else 6), dp(6)).apply { marginEnd = dp(6) })
            }
        }
        next?.text = activity.getString(if (index == s.count - 1) R.string.onb_go else R.string.onb_next)
        frame.announceForAccessibility(activity.getString(R.string.onb_step, index + 1, s.count))
    }

    // ── Fin ──────────────────────────────────────────────────────────────

    /** « C'est parti » ou « Passer » : coffre créé, vue retirée, accueil. */
    private fun finish() {
        if (finished) return
        finished = true
        back.isEnabled = false
        back.remove()
        val frame = overlay
        overlay = null
        stepHost = null
        dots = null
        next = null
        steps = null
        if (frame != null) {
            frame.animate().cancel()
            if (animate) {
                frame.animate().alpha(0f).setDuration(240L).withEndAction { (frame.parent as? ViewGroup)?.removeView(frame) }.start()
            } else {
                (frame.parent as? ViewGroup)?.removeView(frame)
            }
        }
        host.onboardingDone()
        if (vaultReady != null) createVault()
    }

    /** Coffre du premier lancement : mot de passe principal si choisi, sinon clé d'appareil. */
    private fun createVault() {
        val ready = vaultReady ?: return
        if (vaultHandled || activity.isFinishing || activity.isDestroyed) return
        vaultHandled = true
        if (master) {
            VaultDialogs.createMaster(activity, ready, onCancel = { VaultDialogs.later(activity, ready) })
        } else {
            VaultDialogs.later(activity, ready)
        }
    }

    /** Écran détruit en cours d'accueil : rien ne reste accroché. */
    fun release() {
        back.remove()
        overlay?.animate()?.cancel()
        overlay = null
    }

    companion object {
        /** « Nyx » fin, espacé, en dégradé (blanc → étoile → nébuleuse). */
        fun wordmark(context: Context, p: NyxPalette, sizeSp: Float): TextView = TextView(context).apply {
            text = context.getString(R.string.app_name)
            textSize = sizeSp
            letterSpacing = 0.14f
            gravity = Gravity.CENTER
            includeFontPadding = false
            typeface = Typeface.create("sans-serif-thin", Typeface.NORMAL)
            setTextColor(p.text)
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            addOnLayoutChangeListener { v, l, _, r, _, _, _, _, _ ->
                val tv = v as TextView
                val w = (r - l).toFloat()
                if (w <= 0f || tv.paint.shader != null) return@addOnLayoutChangeListener
                val hi = if (p.light) p.text else android.graphics.Color.WHITE
                tv.paint.shader = LinearGradient(
                    w * 0.3f, 0f, w * 0.7f, tv.height.toFloat(),
                    intArrayOf(hi, if (p.following) p.accent else context.getColor(R.color.nyx_star), p.accent2),
                    null, Shader.TileMode.CLAMP,
                )
                tv.invalidate()
            }
        }
    }
}
