package io.nyx.browser

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.graphics.ColorUtils
import androidx.core.widget.NestedScrollView
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.button.MaterialButton

/**
 * Bulle de Nyx (même maquette que sur PC) quand quelque chose cloche :
 * logo lune + vague, un titre (ce qui s'est passé), une phrase qui
 * rassure ou dit quoi faire, un gros bouton principal, et — s'il y a un
 * détail technique — « Détails pour les techs » REPLIÉ par défaut (texte
 * en police mono, « Copier le rapport » dans le presse-papiers).
 *
 * Feuille du bas [NyxSheet] aux couleurs de la palette (Nyx ou WuOS).
 * Une action choisie est lancée APRÈS la fermeture ; fermée autrement
 * (glissée, retour), [onClose] est appelé. Aucun envoi réseau.
 */
object NyxMessage {

    /**
     * Affiche la bulle. [more] : seconde phrase facultative ; [secondary] :
     * bouton secondaire facultatif ; [details] : rapport technique (null ou
     * vide : pas de section). `null` si l'écran se ferme déjà.
     */
    fun show(
        activity: AppCompatActivity,
        title: CharSequence,
        text: CharSequence,
        primary: CharSequence = activity.getString(R.string.msg_continue),
        onPrimary: () -> Unit = {},
        more: CharSequence? = null,
        secondary: CharSequence? = null,
        onSecondary: () -> Unit = {},
        details: String? = null,
        onClose: () -> Unit = {},
    ): BottomSheetDialog? {
        if (activity.isFinishing || activity.isDestroyed) return null
        val p = NyxTheme.of(activity)
        val d = activity.resources.displayMetrics.density
        fun dp(v: Int) = (v * d + 0.5f).toInt()

        val column = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(24), dp(10), dp(24), dp(20))
        }
        column.addView(
            ImageView(activity).apply {
                setImageResource(if (p.light) R.drawable.nyx_message_logo_light else R.drawable.nyx_message_logo)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },
            LinearLayout.LayoutParams(dp(44), dp(44)),
        )
        column.addView(
            TextView(activity).apply {
                this.text = title
                textSize = 22f
                setTextColor(p.text)
                typeface = Typeface.create("sans-serif-light", Typeface.NORMAL)
                NyxTheme.font(this, p)
                setLineSpacing(0f, 1.1f)
            },
            wrap().apply { topMargin = dp(10); bottomMargin = dp(6) },
        )
        column.addView(body(activity, text, p), wrap())
        if (!more.isNullOrEmpty()) column.addView(body(activity, more, p), wrap().apply { topMargin = dp(4) })

        // Action choisie : lancée une fois la feuille fermée.
        var chosen: (() -> Unit)? = null
        var dialog: BottomSheetDialog? = null
        val buttons = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        buttons.addView(
            pill(activity, primary, p, main = true) {
                chosen = onPrimary
                dialog?.dismiss()
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        if (!secondary.isNullOrEmpty()) {
            buttons.addView(
                pill(activity, secondary, p, main = false) {
                    chosen = onSecondary
                    dialog?.dismiss()
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                    .apply { marginStart = dp(10) },
            )
        }
        column.addView(buttons, wrap().apply { topMargin = dp(18) })
        if (!details.isNullOrBlank()) column.addView(techSection(activity, details, p), wrap().apply { topMargin = dp(14) })

        val scroll = NestedScrollView(activity).apply { addView(column) }
        dialog = NyxSheet.show(activity, scroll, expanded = true) {
            val action = chosen
            chosen = null
            if (action != null) action() else onClose()
        }
        return dialog
    }

    private fun wrap() = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)

    private fun body(context: Context, value: CharSequence, p: NyxPalette): TextView = TextView(context).apply {
        text = value
        textSize = 15f
        setTextColor(p.text2)
        NyxTheme.font(this, p)
        setLineSpacing(0f, 1.15f)
    }

    /** Bouton pilule : principal plein `accent`, secondaire bordé de `line`. */
    private fun pill(context: Context, label: CharSequence, p: NyxPalette, main: Boolean, onClick: () -> Unit): MaterialButton =
        MaterialButton(context).apply {
            val d = context.resources.displayMetrics.density
            text = label
            setAllCaps(false)
            textSize = 15f
            minHeight = (48 * d).toInt()
            cornerRadius = (24 * d).toInt()
            setPadding((20 * d).toInt(), 0, (20 * d).toInt(), 0)
            if (main) {
                backgroundTintList = ColorStateList.valueOf(p.accent)
                setTextColor(p.onAccent)
            } else {
                backgroundTintList = ColorStateList.valueOf(Color.TRANSPARENT)
                strokeColor = ColorStateList.valueOf(p.line)
                strokeWidth = d.toInt().coerceAtLeast(1)
                setTextColor(p.text)
            }
            rippleColor = ColorStateList.valueOf(ColorUtils.setAlphaComponent(if (main) p.onAccent else p.accent, 0x22))
            NyxTheme.font(this, p, bold = true)
            setOnClickListener { onClick() }
        }

    /** « Détails pour les techs » : replié ; rapport mono + « Copier le rapport ». */
    private fun techSection(activity: AppCompatActivity, details: String, p: NyxPalette): LinearLayout {
        val d = activity.resources.displayMetrics.density
        fun dp(v: Int) = (v * d + 0.5f).toInt()
        val box = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        // Filet de séparation (comme la maquette).
        box.addView(
            View(activity).apply {
                setBackgroundColor(p.line)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1).coerceAtLeast(1)),
        )
        val label = activity.getString(R.string.msg_details)
        val header = TextView(activity).apply {
            textSize = 14f
            setTextColor(p.text2)
            NyxTheme.font(this, p)
            gravity = Gravity.CENTER_VERTICAL
            minHeight = dp(44)
            isClickable = true
            isFocusable = true
        }
        val report = TextView(activity).apply {
            text = details
            textSize = 12.5f
            typeface = Typeface.MONOSPACE
            setTextColor(ColorUtils.blendARGB(p.text, p.text2, 0.25f))
            setTextIsSelectable(true)
            setLineSpacing(0f, 1.15f)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            background = NyxTheme.rounded(activity, ColorUtils.blendARGB(p.surface, Color.BLACK, if (p.light) 0.06f else 0.35f), p.line, 10f)
        }
        val copy = TextView(activity).apply {
            text = activity.getString(R.string.msg_copy)
            textSize = 13f
            setTextColor(p.accent)
            NyxTheme.font(this, p)
            gravity = Gravity.CENTER_VERTICAL
            minHeight = dp(44)
            isClickable = true
            isFocusable = true
            setOnClickListener {
                val done = try {
                    val cm = activity.getSystemService(ClipboardManager::class.java)
                    if (cm != null) {
                        cm.setPrimaryClip(ClipData.newPlainText(activity.getString(R.string.msg_clip_label), details))
                        true
                    } else {
                        false
                    }
                } catch (e: RuntimeException) {
                    false
                }
                text = activity.getString(if (done) R.string.msg_copied else R.string.msg_copy_failed)
                if (done) NyxFeedback.success(this) else NyxFeedback.failure(this)
            }
        }
        val body = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            addView(report, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(copy, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        fun render() {
            val open = body.visibility == View.VISIBLE
            header.text = (if (open) "⌄  " else "›  ") + label
            header.contentDescription = label + ", " +
                activity.getString(if (open) R.string.msg_details_open else R.string.msg_details_closed)
        }
        header.setOnClickListener {
            body.visibility = if (body.visibility == View.VISIBLE) View.GONE else View.VISIBLE
            render()
        }
        render()
        box.addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(6) })
        box.addView(body, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        return box
    }
}
