package io.nyx.browser

import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.appcompat.app.AppCompatActivity
import androidx.core.graphics.ColorUtils
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import com.google.android.material.bottomsheet.BottomSheetBehavior
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.chip.Chip

/**
 * Feuille du bas aux couleurs de Nyx (sélecteur d'onglets, console) :
 * coins supérieurs arrondis, poignée, fond `surface` bordé de `line`,
 * barre de navigation assortie, contenu au-dessus des barres système.
 *
 * Fermée d'office à la destruction de l'écran (aucune fenêtre qui fuit).
 */
object NyxSheet {

    /**
     * Affiche [content] dans une feuille ; [expanded] : ouverte en grand
     * d'emblée ; [onDismiss] : appelé une fois à la fermeture (bouton, glissé,
     * retour, écran détruit).
     */
    fun show(
        activity: AppCompatActivity,
        content: View,
        expanded: Boolean = false,
        onDismiss: (() -> Unit)? = null,
    ): BottomSheetDialog {
        val p = NyxTheme.of(activity)
        val d = activity.resources.displayMetrics.density
        fun dp(v: Int) = (v * d + 0.5f).toInt()

        val dialog = BottomSheetDialog(NyxTheme.ui(activity))
        val column = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            background = GradientDrawable().apply {
                setColor(p.surface)
                val r = 26f * d
                cornerRadii = floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f)
                setStroke(dp(1).coerceAtLeast(1), p.line)
            }
            clipToOutline = true
        }
        // Poignée : rappelle qu'on peut glisser pour fermer.
        column.addView(
            View(activity).apply {
                background = NyxTheme.rounded(activity, ColorUtils.setAlphaComponent(p.text2, 0x66), 0, 2f)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },
            LinearLayout.LayoutParams(dp(36), dp(4)).apply {
                gravity = Gravity.CENTER_HORIZONTAL
                topMargin = dp(10)
                bottomMargin = dp(4)
            },
        )
        column.addView(content, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        ViewCompat.setOnApplyWindowInsetsListener(column) { v, insets ->
            val nav = insets.getInsets(WindowInsetsCompat.Type.navigationBars()).bottom
            v.setPadding(0, 0, 0, nav)
            insets
        }

        dialog.setContentView(column)
        dialog.setOnShowListener {
            // Le conteneur Material garde son fond carré : transparent, la colonne porte la forme.
            dialog.findViewById<FrameLayout>(com.google.android.material.R.id.design_bottom_sheet)
                ?.setBackgroundColor(Color.TRANSPARENT)
        }
        dialog.window?.let { w ->
            @Suppress("DEPRECATION")
            w.navigationBarColor = p.surface
            WindowInsetsControllerCompat(w, w.decorView).isAppearanceLightNavigationBars = p.light
        }
        if (expanded) {
            dialog.behavior.state = BottomSheetBehavior.STATE_EXPANDED
            dialog.behavior.skipCollapsed = true
        }

        val observer = object : DefaultLifecycleObserver {
            override fun onDestroy(owner: LifecycleOwner) = dialog.dismiss()
        }
        activity.lifecycle.addObserver(observer)
        dialog.setOnDismissListener {
            activity.lifecycle.removeObserver(observer)
            onDismiss?.invoke()
        }
        dialog.show()
        return dialog
    }

    /** Puce de filtre : `accent` translucide quand choisie, sinon contour `line`. */
    fun tint(chip: Chip, p: NyxPalette) {
        val states = arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf())
        chip.chipBackgroundColor = ColorStateList(states, intArrayOf(ColorUtils.setAlphaComponent(p.accent, 0x33), Color.TRANSPARENT))
        chip.chipStrokeColor = ColorStateList(states, intArrayOf(p.accent, p.line))
        chip.chipStrokeWidth = chip.resources.displayMetrics.density
        chip.setTextColor(ColorStateList(states, intArrayOf(p.accent, p.text2)))
        chip.isCheckedIconVisible = false
        chip.rippleColor = ColorStateList.valueOf(ColorUtils.setAlphaComponent(p.accent, 0x22))
        NyxTheme.font(chip, p)
    }
}
