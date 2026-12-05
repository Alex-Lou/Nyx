package io.nyx.browser

import android.animation.ValueAnimator
import android.app.Activity
import android.graphics.BitmapFactory
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import com.google.android.material.button.MaterialButton
import java.io.IOException

/**
 * Paramètres › Apparence › « Animation d'ouverture » : trois vignettes
 * (image finale de chaque scène, `assets/splash/thumb-*.jpg`) et
 * « Aucune ». Un toucher joue la scène en direct dans un petit cadre
 * (WebView fermée, [SplashWeb]) ; « Valider » enregistre ([SplashPrefs]),
 * « Annuler » garde le choix actuel. Le cadre est détruit à la fermeture
 * de l'aperçu ou de l'écran ([release]) : rien ne tourne en arrière-plan.
 */
class SplashPicker(private val activity: Activity, private val onSaved: () -> Unit) {

    private val palette = NyxTheme.of(activity)
    private fun dp(v: Int) = NyxUi.dp(activity, v)

    private val tiles = mutableListOf<View>()
    private val preview = LinearLayout(activity)
    private val frame = FrameLayout(activity)
    private val title = TextView(activity)
    private val desc = TextView(activity)
    private var web: WebView? = null
    private var chosen = ""

    /** Vue complète (titre, vignettes, aperçu replié). */
    fun build(): View {
        val p = palette
        val pad = dp(16)
        val box = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, dp(8), pad, dp(8))
        }
        box.addView(TextView(activity).apply {
            text = activity.getString(R.string.splash_title)
            textSize = 15f
            setTextColor(p.text)
            NyxTheme.font(this, p)
        })
        box.addView(TextView(activity).apply {
            text = activity.getString(R.string.splash_desc)
            textSize = 13f
            setTextColor(p.muted)
            setPadding(0, dp(2), 0, dp(10))
        })
        val row = LinearLayout(activity).apply { orientation = LinearLayout.HORIZONTAL }
        val current = SplashPrefs.choice(activity)
        for ((i, id) in SplashPrefs.ALL.withIndex()) {
            val tile = tile(id, id == current)
            tiles.add(tile)
            row.addView(
                tile,
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                    if (i > 0) marginStart = dp(8)
                },
            )
        }
        box.addView(row)
        box.addView(buildPreview(), LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(12)
        })
        return box
    }

    /** Écran quitté : aperçu arrêté, WebView détruite. */
    fun release() {
        stop()
        preview.visibility = View.GONE
    }

    private fun tile(id: String, on: Boolean): View {
        val p = palette
        val tile = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(5), dp(5), dp(5), dp(8))
            isClickable = true
            isFocusable = true
            tag = id
            setOnClickListener { open(id) }
        }
        val image = ImageView(activity).apply {
            scaleType = ImageView.ScaleType.CENTER_CROP
            background = NyxTheme.rounded(activity, activity.getColor(R.color.nyx_splash_bg), 0, 10f)
            clipToOutline = true
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        if (id != SplashPrefs.AUCUNE) {
            try {
                activity.assets.open("splash/thumb-$id.jpg").use { image.setImageBitmap(BitmapFactory.decodeStream(it)) }
            } catch (e: IOException) {
                // Vignette absente : cadre de nuit seul.
            }
        }
        tile.addView(image, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(104)))
        tile.addView(TextView(activity).apply {
            text = SplashPrefs.label(activity, id)
            textSize = 12.5f
            gravity = Gravity.CENTER
            setPadding(0, dp(6), 0, 0)
            NyxTheme.font(this, p)
        })
        style(tile, on)
        return tile
    }

    /** Vignette choisie : bordure et texte d'accent. */
    private fun style(tile: View, on: Boolean) {
        val p = palette
        tile.background = NyxTheme.rounded(activity, p.raised, if (on) p.accent else p.line, 14f, if (on) 1.5f else 1f)
        val label = (tile as LinearLayout).getChildAt(1) as TextView
        label.setTextColor(if (on) p.accent else p.muted)
        val name = SplashPrefs.label(activity, tile.tag as String)
        tile.contentDescription = if (on) activity.getString(R.string.splash_selected, name) else name
    }

    private fun buildPreview(): View {
        val p = palette
        preview.apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            visibility = View.GONE
            background = NyxTheme.rounded(activity, p.bg, p.line, 16f)
            setPadding(dp(10), dp(10), dp(12), dp(10))
        }
        frame.apply {
            background = NyxTheme.rounded(activity, activity.getColor(R.color.nyx_splash_bg), p.line, 16f)
            clipToOutline = true
            contentDescription = activity.getString(R.string.splash_replay)
        }
        preview.addView(frame, LinearLayout.LayoutParams(dp(120), dp(200)).apply { marginEnd = dp(14) })
        val side = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        title.apply {
            textSize = 16f
            setTextColor(p.text)
            NyxTheme.font(this, p)
        }
        desc.apply {
            textSize = 13f
            setTextColor(p.muted)
            setPadding(0, dp(4), 0, dp(12))
        }
        side.addView(title)
        side.addView(desc)
        val buttons = LinearLayout(activity).apply { orientation = LinearLayout.HORIZONTAL }
        buttons.addView(NyxUi.textButton(activity, activity.getString(R.string.splash_cancel)) { release() })
        buttons.addView(MaterialButton(activity).apply {
            text = activity.getString(R.string.splash_validate)
            cornerRadius = dp(18)
            backgroundTintList = android.content.res.ColorStateList.valueOf(p.accent)
            setTextColor(p.onAccent)
            NyxTheme.font(this, p)
            setOnClickListener { validate() }
        })
        side.addView(buttons)
        preview.addView(side, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        return preview
    }

    /** Aperçu de [id] : scène en direct (« Aucune » : texte seul). */
    private fun open(id: String) {
        stop()
        chosen = id
        title.text = SplashPrefs.label(activity, id)
        desc.text = SplashPrefs.description(activity, id)
        preview.visibility = View.VISIBLE
        if (id == SplashPrefs.AUCUNE) {
            frame.addView(TextView(activity).apply {
                text = SplashPrefs.description(activity, id)
                gravity = Gravity.CENTER
                textSize = 12f
                setTextColor(palette.muted)
            }, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
            return
        }
        val view = try {
            SplashWeb.create(activity, id, "preview", !ValueAnimator.areAnimatorsEnabled()) { frame.post { stop() } }
        } catch (e: RuntimeException) {
            // WebView indisponible : la vignette suffit.
            return
        }
        web = view
        frame.addView(view, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    }

    private fun validate() {
        if (chosen.isEmpty()) return
        SplashPrefs.setChoice(activity, chosen)
        for (t in tiles) style(t, t.tag == chosen)
        NyxToast.show(activity, activity.getString(R.string.splash_saved, SplashPrefs.label(activity, chosen)))
        release()
        onSaved()
    }

    private fun stop() {
        web?.let { SplashWeb.destroy(it) }
        web = null
        frame.removeAllViews()
    }
}
