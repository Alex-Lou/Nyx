package io.nyx.browser

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.widget.SwitchCompat
import androidx.core.graphics.ColorUtils

/**
 * Les quatre écrans de l'accueil de première ouverture ([Onboarding]) :
 * Bienvenue, Ambiance, Prise en main, Protection. Chaque choix est appliqué
 * tout de suite ([Choices]) et reste modifiable dans les Réglages.
 * Vues simples, aucune animation coûteuse.
 */
class OnboardingSteps(private val context: Context, private val p: NyxPalette, private val choices: Choices) {

    /** État des choix et ce qu'ils déclenchent (fournis par [Onboarding]). */
    interface Choices {
        var theme: String
        var bottomBar: Boolean
        var gestures: Boolean
        var strict: Boolean
        var master: Boolean
        val vaultOffered: Boolean
    }

    private val density = context.resources.displayMetrics.density
    private fun dp(v: Int) = (v * density + 0.5f).toInt()

    val count = 4

    fun build(index: Int): View = when (index) {
        0 -> welcome()
        1 -> ambiance()
        2 -> handling()
        else -> protection()
    }

    // ── 1. Bienvenue ─────────────────────────────────────────────────────

    private fun welcome(): View = column().apply {
        gravity = Gravity.CENTER_HORIZONTAL
        addView(Onboarding.wordmark(context, p, 64f))
        addView(title(R.string.onb_welcome_title), lp(top = 28))
        addView(body(R.string.onb_welcome_body), lp(top = 10))
        val points = column()
        for (res in intArrayOf(R.string.onb_welcome_point1, R.string.onb_welcome_point2, R.string.onb_welcome_point3)) {
            points.addView(bullet(res), lp(top = 10))
        }
        addView(points, lp(top = 18))
    }

    // ── 2. Ambiance ──────────────────────────────────────────────────────

    private fun ambiance(): View = column().apply {
        addView(title(R.string.onb_ambiance_title))
        addView(body(R.string.onb_ambiance_body), lp(top = 8))
        val grid = column()
        val cards = ArrayList<View>()
        val themes = OnboardingState.THEMES
        for (row in themes.chunked(3)) {
            val line = LinearLayout(context).apply { orientation = LinearLayout.HORIZONTAL }
            for (id in row) {
                val card = themeCard(id)
                cards.add(card)
                card.setOnClickListener {
                    choices.theme = id
                    for (c in cards) styleThemeCard(c, c.tag == choices.theme)
                }
                line.addView(card, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    setMargins(dp(5), dp(5), dp(5), dp(5))
                })
            }
            grid.addView(line)
        }
        for (c in cards) styleThemeCard(c, c.tag == choices.theme)
        addView(grid, lp(top = 16))

        // Couleurs : WuOS si installé (interrupteur), sinon celles de Nyx.
        if (WuLook.installed) {
            addView(
                SwitchCompat(context).apply {
                    text = context.getString(R.string.onb_follow_wuos)
                    textSize = 15f
                    setTextColor(p.text)
                    isChecked = NyxTheme.followPref(context)
                    NyxTheme.tint(this, p)
                    NyxTheme.font(this, p)
                    setOnCheckedChangeListener { _, on -> NyxTheme.setFollow(context, on) }
                },
                lp(top = 18),
            )
        } else {
            addView(note(R.string.onb_nyx_colors), lp(top = 18))
        }
    }

    private fun themeCard(id: String): View {
        val box = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(6), dp(6), dp(6), dp(8))
            tag = id
            isClickable = true
            isFocusable = true
        }
        val swatch = SquareFrame(context).apply {
            background = GradientDrawable().apply {
                gradientType = GradientDrawable.RADIAL_GRADIENT
                colors = swatchColors(id)
                gradientRadius = 60 * density
                setGradientCenter(0.5f, 0.62f)
                cornerRadius = 12 * density
            }
        }
        box.addView(swatch, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        box.addView(TextView(context).apply {
            text = context.getString(themeName(id))
            textSize = 12.5f
            gravity = Gravity.CENTER
            maxLines = 1
            setTextColor(p.text)
            NyxTheme.font(this, p)
        }, lp(top = 6))
        box.contentDescription = context.getString(themeName(id))
        return box
    }

    private fun styleThemeCard(card: View, on: Boolean) {
        card.background = if (on) {
            NyxTheme.rounded(context, ColorUtils.setAlphaComponent(p.accent, 0x1F), p.accent, 16f, 1.5f)
        } else {
            NyxTheme.rounded(context, ColorUtils.setAlphaComponent(p.text, 0x08), p.line, 16f)
        }
        card.isSelected = on
    }

    private fun themeName(id: String): Int = when (id) {
        "meduses" -> R.string.onb_theme_meduses
        "nebula" -> R.string.onb_theme_nebula
        "aurora" -> R.string.onb_theme_aurora
        "solaire" -> R.string.onb_theme_solaire
        "rose" -> R.string.onb_theme_rose
        else -> R.string.onb_theme_vortex
    }

    /** Croquis de l'ambiance : un halo de ses couleurs sur la nuit. */
    private fun swatchColors(id: String): IntArray {
        val night = Color.parseColor("#05070B")
        val pair = when (id) {
            "meduses" -> intArrayOf(Color.parseColor("#FF84BF"), Color.parseColor("#9D6EF7"))
            "nebula" -> intArrayOf(Color.parseColor("#C8B4FF"), Color.parseColor("#6A3FD0"))
            "aurora" -> intArrayOf(Color.parseColor("#7DFFD9"), Color.parseColor("#1F7A8C"))
            "solaire" -> intArrayOf(Color.parseColor("#FFE29A"), Color.parseColor("#E0712E"))
            "rose" -> intArrayOf(Color.parseColor("#FFD6EA"), Color.parseColor("#C2387A"))
            else -> intArrayOf(Color.parseColor("#9FFFE5"), Color.parseColor("#7AA2FF"))
        }
        return intArrayOf(pair[0], pair[1], night)
    }

    // ── 3. Prise en main ─────────────────────────────────────────────────

    private fun handling(): View = column().apply {
        addView(title(R.string.onb_handling_title))
        addView(body(R.string.onb_handling_body), lp(top = 8))
        val row = LinearLayout(context).apply { orientation = LinearLayout.HORIZONTAL }
        val top = barCard(bottom = false)
        val bottom = barCard(bottom = true)
        val refresh = {
            styleChoice(top, !choices.bottomBar)
            styleChoice(bottom, choices.bottomBar)
        }
        top.setOnClickListener {
            choices.bottomBar = false
            refresh()
        }
        bottom.setOnClickListener {
            choices.bottomBar = true
            refresh()
        }
        refresh()
        row.addView(top, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
        row.addView(bottom, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(6) })
        addView(row, lp(top = 18))
        addView(
            SwitchCompat(context).apply {
                text = context.getString(R.string.onb_gestures)
                textSize = 15f
                setTextColor(p.text)
                isChecked = choices.gestures
                NyxTheme.tint(this, p)
                NyxTheme.font(this, p)
                setOnCheckedChangeListener { _, on -> choices.gestures = on }
            },
            lp(top = 22),
        )
        addView(note(R.string.onb_gestures_desc), lp(top = 4))
    }

    /** Petit téléphone avec la barre en haut ou en bas. */
    private fun barCard(bottom: Boolean): View {
        val box = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(10), dp(12), dp(10), dp(12))
            isClickable = true
            isFocusable = true
            contentDescription = context.getString(if (bottom) R.string.onb_bar_bottom else R.string.onb_bar_top)
        }
        val phone = FrameLayout(context).apply {
            background = NyxTheme.rounded(context, ColorUtils.blendARGB(p.bg, Color.BLACK, 0.3f), p.line, 12f)
        }
        val bar = View(context).apply {
            background = NyxTheme.rounded(context, ColorUtils.setAlphaComponent(p.text, 0x30), 0, 5f)
        }
        phone.addView(bar, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(10), if (bottom) Gravity.BOTTOM else Gravity.TOP).apply {
            setMargins(dp(8), dp(10), dp(8), dp(10))
        })
        for (i in 0 until 3) {
            val line = View(context).apply { background = NyxTheme.rounded(context, ColorUtils.setAlphaComponent(p.text, 0x18), 0, 2f) }
            phone.addView(line, FrameLayout.LayoutParams(dp(if (i == 1) 34 else 46), dp(4), Gravity.TOP or Gravity.START).apply {
                setMargins(dp(10), dp(if (bottom) 14 + i * 10 else 30 + i * 10), 0, 0)
            })
        }
        box.addView(phone, LinearLayout.LayoutParams(dp(70), dp(112)))
        box.addView(TextView(context).apply {
            text = context.getString(if (bottom) R.string.onb_bar_bottom else R.string.onb_bar_top)
            textSize = 13.5f
            gravity = Gravity.CENTER
            setTextColor(p.text)
            NyxTheme.font(this, p)
        }, lp(top = 10))
        return box
    }

    // ── 4. Protection ────────────────────────────────────────────────────

    private fun protection(): View = column().apply {
        addView(title(R.string.onb_protection_title))
        addView(body(R.string.onb_protection_body), lp(top = 8))
        val standard = choiceCard(R.string.guard_level_standard, R.string.guard_level_standard_desc)
        val strict = choiceCard(R.string.guard_level_strict, R.string.guard_level_strict_desc)
        val refreshGuard = {
            styleChoice(standard, !choices.strict)
            styleChoice(strict, choices.strict)
        }
        standard.setOnClickListener {
            choices.strict = false
            refreshGuard()
        }
        strict.setOnClickListener {
            choices.strict = true
            refreshGuard()
        }
        refreshGuard()
        addView(standard, lp(top = 16))
        addView(strict, lp(top = 8))
        addView(note(R.string.onb_countries), lp(top = 8))

        if (choices.vaultOffered) {
            addView(subtitle(R.string.onb_master_title), lp(top = 22))
            addView(note(R.string.onb_master_body), lp(top = 4))
            val row = LinearLayout(context).apply { orientation = LinearLayout.HORIZONTAL }
            val later = pill(R.string.vault_later)
            val now = pill(R.string.onb_master_now)
            val refreshMaster = {
                styleChoice(later, !choices.master)
                styleChoice(now, choices.master)
            }
            later.setOnClickListener {
                choices.master = false
                refreshMaster()
            }
            now.setOnClickListener {
                choices.master = true
                refreshMaster()
            }
            refreshMaster()
            row.addView(later, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
            row.addView(now, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1.4f).apply { marginStart = dp(6) })
            addView(row, lp(top = 10))
        }
    }

    // ── Briques ──────────────────────────────────────────────────────────

    private fun column() = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }

    private fun lp(top: Int = 0) =
        LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(top) }

    private fun title(res: Int) = TextView(context).apply {
        text = context.getString(res)
        textSize = 28f
        setTextColor(p.text)
        typeface = Typeface.create("sans-serif-light", Typeface.NORMAL)
        NyxTheme.font(this, p)
    }

    private fun subtitle(res: Int) = TextView(context).apply {
        text = context.getString(res)
        textSize = 16f
        setTextColor(p.text)
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        NyxTheme.font(this, p, bold = true)
    }

    private fun body(res: Int) = TextView(context).apply {
        text = context.getString(res)
        textSize = 15.5f
        setTextColor(p.text2)
        setLineSpacing(0f, 1.25f)
        NyxTheme.font(this, p)
    }

    private fun note(res: Int) = TextView(context).apply {
        text = context.getString(res)
        textSize = 13f
        setTextColor(p.muted)
        setLineSpacing(0f, 1.2f)
        NyxTheme.font(this, p)
    }

    private fun bullet(res: Int) = TextView(context).apply {
        text = context.getString(res)
        textSize = 15f
        setTextColor(p.text)
        compoundDrawablePadding = dp(12)
        val dot = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(p.accent)
            setSize(dp(7), dp(7))
        }
        setCompoundDrawablesRelativeWithIntrinsicBounds(dot, null, null, null)
        gravity = Gravity.CENTER_VERTICAL
        NyxTheme.font(this, p)
    }

    private fun choiceCard(title: Int, desc: Int): View = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(16), dp(12), dp(16), dp(12))
        isClickable = true
        isFocusable = true
        addView(TextView(context).apply {
            text = context.getString(title)
            textSize = 16f
            setTextColor(p.text)
            NyxTheme.font(this, p, bold = true)
        })
        addView(TextView(context).apply {
            text = context.getString(desc)
            textSize = 13f
            setTextColor(p.text2)
            NyxTheme.font(this, p)
        }, lp(top = 2))
        contentDescription = context.getString(title) + ". " + context.getString(desc)
    }

    private fun pill(res: Int) = TextView(context).apply {
        text = context.getString(res)
        textSize = 14f
        gravity = Gravity.CENTER
        minHeight = dp(46)
        setPadding(dp(10), 0, dp(10), 0)
        setTextColor(p.text)
        isClickable = true
        isFocusable = true
        NyxTheme.font(this, p)
    }

    /** Choix retenu : bordé d'`accent` sur un voile d'`accent`. */
    private fun styleChoice(view: View, on: Boolean) {
        view.isSelected = on
        view.background = if (on) {
            NyxTheme.rounded(context, ColorUtils.setAlphaComponent(p.accent, 0x1F), p.accent, 16f, 1.5f)
        } else {
            NyxTheme.rounded(context, ColorUtils.setAlphaComponent(p.text, 0x08), p.line, 16f)
        }
    }

    /** Cadre carré (vignette d'ambiance). */
    private class SquareFrame(context: Context) : FrameLayout(context) {
        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            super.onMeasure(widthMeasureSpec, widthMeasureSpec)
        }
    }
}
