package io.nyx.browser

import android.app.Activity
import android.content.Context
import android.content.DialogInterface
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.util.TypedValue
import android.widget.CompoundButton
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.view.ContextThemeWrapper
import androidx.appcompat.widget.SwitchCompat
import androidx.core.content.ContextCompat
import androidx.core.graphics.ColorUtils
import androidx.core.view.WindowInsetsControllerCompat
import androidx.core.widget.CompoundButtonCompat
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import com.google.android.material.button.MaterialButton
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import java.util.concurrent.CopyOnWriteArraySet

/**
 * Couleurs de l'interface Nyx, par rôle. Sans « Suivre WuOS » : exactement
 * la palette Nyx de `colors.xml` ; sinon la correspondance du contrat WuOS
 * (§2) : `bg` → fonds, `elev1` → barres, `surface` → cartes / menus /
 * feuilles, `line` → bordures, `text` / `text2` / `muted` → textes,
 * `accent` → progression, onglet actif, boutons, interrupteurs, liens,
 * `accent2` → accents secondaires, `onAccent`, `danger`.
 */
data class NyxPalette(
    /** Palette WuOS en vigueur (sinon : thème Nyx, rien n'est retouché). */
    val following: Boolean,
    /** Thème clair : icônes sombres des barres système, `prefers-color-scheme: light`. */
    val light: Boolean,
    /** Fond des écrans. */
    val bg: Int,
    /** Barres (barre d'adresse, en-têtes). */
    val bar: Int,
    /** Derrière les pages web. */
    val canvas: Int,
    val surface: Int,
    val raised: Int,
    val line: Int,
    val text: Int,
    val text2: Int,
    val muted: Int,
    /** Icônes et compteur d'onglets. */
    val icon: Int,
    /** Titres de section. */
    val section: Int,
    val accent: Int,
    val accent2: Int,
    val onAccent: Int,
    val danger: Int,
    val textFont: Typeface?,
    val digitsFont: Typeface?,
)

/**
 * Fournisseur unique du thème de l'interface : palette ([of]), contexte
 * thématisé des menus / dialogues / WebView ([ui]), habillage des widgets.
 * Les écrans le consomment ; aucune couleur n'est recopiée ailleurs.
 *
 * Suivi : [track] relit WuOS à chaque `onResume` et écoute les
 * changements uniquement pendant que l'écran est au premier plan
 * (écouteur retiré en `onPause` : aucune fuite).
 */
object NyxTheme {
    private const val PREFS = "nyx_look"
    private const val KEY_FOLLOW = "follow_wuos"

    private val listeners = CopyOnWriteArraySet<() -> Unit>()

    @Volatile private var cacheKey: Any? = null
    @Volatile private var cache: NyxPalette? = null

    /** Appelé une fois par [NyxApp] : relaie les changements de [WuLook]. */
    fun init(context: Context) {
        WuLook.addListener { notifyChanged() }
        WuLook.refresh(context)
    }

    private fun notifyChanged() {
        for (l in listeners) l()
    }

    /**
     * Écoute ponctuelle des changements de palette (thread principal), pour
     * un élément éphémère affiché par-dessus un écran (menu [NyxMenu]).
     * Toujours appairer avec [removeListener].
     */
    fun addListener(l: () -> Unit) { listeners.add(l) }

    fun removeListener(l: () -> Unit) { listeners.remove(l) }

    // ── Réglage « Suivre le thème de WuOS » (préférence locale) ──────────

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** Activé par défaut : n'a d'effet que si WuOS est installé. */
    fun followPref(context: Context): Boolean = prefs(context).getBoolean(KEY_FOLLOW, true)

    fun setFollow(context: Context, on: Boolean) {
        prefs(context).edit().putBoolean(KEY_FOLLOW, on).apply()
        notifyChanged()
    }

    /** Palette WuOS en vigueur, ou null (réglage coupé, WuOS absent / invalide). */
    fun wuState(context: Context): WuLookState? = if (followPref(context)) WuLook.state else null

    // ── Palette ──────────────────────────────────────────────────────────

    fun of(context: Context): NyxPalette {
        val state = wuState(context)
        val key: Any = state ?: Unit
        cache?.let { if (cacheKey === key) return it }
        val p = if (state == null) nyx(context) else wuos(state)
        cache = p
        cacheKey = key
        return p
    }

    private fun nyx(context: Context): NyxPalette {
        fun c(id: Int) = ContextCompat.getColor(context, id)
        return NyxPalette(
            following = false,
            light = false,
            bg = c(R.color.nyx_deep),
            bar = c(R.color.nyx_deep),
            canvas = c(R.color.nyx_void),
            surface = c(R.color.nyx_surface),
            raised = c(R.color.nyx_raised),
            line = c(R.color.nyx_border),
            text = c(R.color.nyx_text),
            text2 = c(R.color.nyx_dim),
            muted = c(R.color.nyx_dim),
            icon = c(R.color.nyx_star),
            section = c(R.color.nyx_moon),
            accent = c(R.color.nyx_aurora),
            accent2 = c(R.color.nyx_nebula),
            onAccent = c(R.color.nyx_void),
            danger = c(R.color.nyx_error),
            textFont = null,
            digitsFont = null,
        )
    }

    private fun wuos(s: WuLookState): NyxPalette {
        val w = s.palette
        return NyxPalette(
            following = true,
            light = w.light,
            bg = w.bg,
            bar = w.elev1,
            canvas = w.bg,
            surface = w.surface,
            raised = w.elev2,
            line = w.line,
            text = w.text,
            text2 = w.text2,
            muted = w.muted,
            icon = w.text,
            section = w.accent2,
            accent = w.accent,
            accent2 = w.accent2,
            onAccent = w.onAccent,
            danger = w.danger,
            textFont = s.textFont?.typeface,
            digitsFont = s.digitsFont?.typeface,
        )
    }

    /**
     * Couleur d'une ressource Nyx selon la palette en vigueur (les écrans
     * historiques passent par ici via [NyxUi.color]). Hors WuOS : la
     * ressource elle-même.
     */
    fun color(context: Context, id: Int): Int {
        val p = of(context)
        return when (id) {
            R.color.nyx_void -> p.canvas
            R.color.nyx_deep -> p.bar
            R.color.nyx_surface -> p.surface
            R.color.nyx_raised -> p.raised
            R.color.nyx_border -> p.line
            R.color.nyx_star -> p.icon
            R.color.nyx_moon -> p.section
            R.color.nyx_nebula -> p.accent2
            R.color.nyx_aurora -> p.accent
            R.color.nyx_text -> p.text
            R.color.nyx_dim -> p.text2
            R.color.nyx_error -> p.danger
            else -> {
                val raw = ContextCompat.getColor(context, id)
                when {
                    !p.following -> raw
                    id == R.color.code_tag -> p.accent2
                    id == R.color.code_attr -> p.accent
                    id == R.color.code_comment -> p.muted
                    // Ambre pensé pour fond sombre : rapproché du texte en clair.
                    p.light -> ColorUtils.blendARGB(raw, p.text, 0.45f)
                    else -> raw
                }
            }
        }
    }

    // ── Thème Android (menus, dialogues, WebView) ────────────────────────

    private fun isLightTheme(context: Context): Boolean {
        val attr = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            android.R.attr.isLightTheme
        } else {
            androidx.appcompat.R.attr.isLightTheme
        }
        val tv = TypedValue()
        return context.theme.resolveAttribute(attr, tv, true) && tv.data != 0
    }

    /**
     * Contexte des menus, dialogues, feuilles et WebView : clair ou sombre
     * selon WuOS au moment de l'appel (y compris après un changement de
     * thème pendant que l'écran vit). Hors WuOS : [context] tel quel.
     */
    fun ui(context: Context): Context {
        val p = of(context)
        if (!p.following && !isLightTheme(context)) return context
        val overlay = if (p.following && p.light) R.style.ThemeOverlay_Nyx_Light else R.style.ThemeOverlay_Nyx_Dark
        return ContextThemeWrapper(context, overlay)
    }

    /**
     * Dialogue aux couleurs de la palette, Nyx comme WuOS (fond `surface`
     * bordé de `line`, boutons `accent`) : jamais le gris Material d'origine.
     * Erreurs et plantages : [NyxMessage] (bulle, détails repliés).
     */
    fun dialog(context: Context): MaterialAlertDialogBuilder = ThemedDialogBuilder(ui(context), of(context))

    private class ThemedDialogBuilder(context: Context, private val p: NyxPalette) :
        MaterialAlertDialogBuilder(context) {
        init {
            setBackground(rounded(context, p.surface, p.line, 28f))
        }

        override fun create(): AlertDialog {
            val dialog = super.create()
            // Création immédiate : les boutons existent avant show().
            dialog.create()
            for (which in intArrayOf(DialogInterface.BUTTON_POSITIVE, DialogInterface.BUTTON_NEGATIVE, DialogInterface.BUTTON_NEUTRAL)) {
                dialog.getButton(which)?.setTextColor(p.accent)
            }
            return dialog
        }
    }

    // ── Habillage ────────────────────────────────────────────────────────

    /** Rectangle arrondi plein, bordure facultative ([strokeColor] 0 = aucune). */
    fun rounded(context: Context, fill: Int, strokeColor: Int, radiusDp: Float, strokeDp: Float = 1f): GradientDrawable {
        val d = context.resources.displayMetrics.density
        return GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            setColor(fill)
            cornerRadius = radiusDp * d
            if (strokeColor != 0) setStroke((strokeDp * d).toInt().coerceAtLeast(1), strokeColor)
        }
    }

    /** Champ de saisie (barre d'adresse, recherche) : `surface` bordé de `line`. */
    fun fieldBackground(context: Context, p: NyxPalette = of(context)): GradientDrawable =
        rounded(context, p.surface, p.line, 20f)

    /** Barres système et fond de fenêtre. Hors WuOS : réglages Nyx d'origine. */
    fun applyWindow(activity: Activity, p: NyxPalette = of(activity)) {
        val window = activity.window
        window.setBackgroundDrawable(ColorDrawable(p.canvas))
        WindowInsetsControllerCompat(window, window.decorView).apply {
            isAppearanceLightStatusBars = p.light
            isAppearanceLightNavigationBars = p.light
        }
    }

    /** Police du texte WuOS (sinon inchangée). */
    fun font(view: TextView, p: NyxPalette, bold: Boolean = false) {
        val face = p.textFont ?: return
        view.typeface = Typeface.create(face, if (bold) Typeface.BOLD else Typeface.NORMAL)
    }

    /** Police des chiffres WuOS (sinon inchangée). */
    fun digits(view: TextView, p: NyxPalette, bold: Boolean = false) {
        val face = p.digitsFont ?: p.textFont ?: return
        view.typeface = Typeface.create(face, if (bold) Typeface.BOLD else Typeface.NORMAL)
    }

    private fun checkedList(on: Int, off: Int) = ColorStateList(
        arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
        intArrayOf(on, off),
    )

    /** Interrupteur : `accent` quand actif. Hors WuOS : style du thème. */
    fun tint(switch: SwitchCompat, p: NyxPalette) {
        if (!p.following) return
        switch.thumbTintList = checkedList(p.accent, p.text2)
        switch.trackTintList = checkedList(ColorUtils.setAlphaComponent(p.accent, 0x80), p.line)
    }

    /** Bouton radio / case : `accent` quand coché. */
    fun tint(button: CompoundButton, p: NyxPalette) {
        if (!p.following) return
        CompoundButtonCompat.setButtonTintList(button, checkedList(p.accent, p.text2))
    }

    /** Bouton plein : `accent`, texte `onAccent`. */
    fun tint(button: MaterialButton, p: NyxPalette) {
        if (!p.following) return
        button.backgroundTintList = ColorStateList.valueOf(p.accent)
        button.setTextColor(p.onAccent)
    }

    // ── Suivi par écran ──────────────────────────────────────────────────

    /**
     * À appeler dans `onCreate`, après `super.onCreate` et avant
     * `setContentView`. Applique le thème clair si besoin, puis à chaque
     * retour au premier plan relit WuOS ; si la palette a changé (WuOS, ou
     * le réglage), [onChange] — par défaut l'écran est recréé.
     */
    fun track(activity: androidx.activity.ComponentActivity, onChange: (() -> Unit)? = null) {
        val first = of(activity)
        if (first.following && first.light) activity.theme.applyStyle(R.style.ThemeOverlay_Nyx_Light, true)
        activity.lifecycle.addObserver(Tracker(activity, first, onChange))
    }

    private class Tracker(
        private val activity: androidx.activity.ComponentActivity,
        private var applied: NyxPalette,
        private val onChange: (() -> Unit)?,
    ) : DefaultLifecycleObserver {
        private val listener: () -> Unit = { check() }

        private fun check() {
            val now = of(activity)
            if (now == applied) return
            applied = now
            val handler = onChange
            if (handler != null) handler() else activity.recreate()
        }

        override fun onResume(owner: LifecycleOwner) {
            listeners.add(listener)
            WuLook.refresh(activity)
            check()
        }

        override fun onPause(owner: LifecycleOwner) {
            listeners.remove(listener)
        }

        override fun onDestroy(owner: LifecycleOwner) {
            listeners.remove(listener)
            owner.lifecycle.removeObserver(this)
        }
    }
}
