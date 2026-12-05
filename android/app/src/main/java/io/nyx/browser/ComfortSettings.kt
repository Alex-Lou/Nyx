package io.nyx.browser

import android.app.Activity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.TextView
import androidx.appcompat.widget.SwitchCompat

/**
 * Sections « Barre d'adresse », « Gestes » (Paramètres › Navigation) et
 * « Raccourcis de l'accueil » (Paramètres › Apparence) des Réglages
 * ([ComfortPrefs], préférences locales). Chaque changement s'applique
 * aussitôt : l'écran principal écoute [ComfortPrefs].
 */
object ComfortSettings {

    /** Barre d'adresse en bas, repliée en lisant. */
    fun buildToolbar(activity: Activity, content: LinearLayout) {
        content.addView(NyxUi.section(activity, activity.getString(R.string.settings_toolbar)))
        switch(activity, content, R.string.settings_bottom_bar, ComfortPrefs.bottomBar(activity)) {
            ComfortPrefs.setBottomBar(activity, it)
        }
        note(activity, content, R.string.settings_bottom_bar_desc)
        switch(activity, content, R.string.settings_hide_on_scroll, ComfortPrefs.hideOnScroll(activity)) {
            ComfortPrefs.setHideOnScroll(activity, it)
        }
        note(activity, content, R.string.settings_hide_on_scroll_desc)
    }

    /** Tirer pour actualiser, glisser pour changer d'onglet. */
    fun buildGestures(activity: Activity, content: LinearLayout) {
        content.addView(NyxUi.section(activity, activity.getString(R.string.settings_gestures)))
        switch(activity, content, R.string.settings_pull_refresh, ComfortPrefs.pullToRefresh(activity)) {
            ComfortPrefs.setPullToRefresh(activity, it)
        }
        note(activity, content, R.string.settings_pull_refresh_desc)
        switch(activity, content, R.string.settings_swipe_tabs, ComfortPrefs.swipeTabs(activity)) {
            ComfortPrefs.setSwipeTabs(activity, it)
        }
        note(activity, content, R.string.settings_swipe_tabs_desc)
    }

    /** Raccourcis de la page Nouvel onglet : mode d'affichage. */
    fun buildShortcuts(activity: Activity, content: LinearLayout) {
        content.addView(NyxUi.section(activity, activity.getString(R.string.settings_shortcuts)))
        val pad = NyxUi.dp(activity, 16)
        val palette = NyxTheme.of(activity)
        val current = ComfortPrefs.shortcutsMode(activity)
        val group = RadioGroup(activity).apply { setPadding(pad, 0, pad, 0) }
        val options = listOf(
            ComfortPrefs.MODE_DISCRET to R.string.settings_shortcuts_discret,
            ComfortPrefs.MODE_FOCUS to R.string.settings_shortcuts_focus,
            ComfortPrefs.MODE_OFF to R.string.settings_shortcuts_off,
        )
        for ((mode, label) in options) {
            group.addView(RadioButton(activity).apply {
                text = activity.getString(label)
                tag = mode
                id = View.generateViewId()
                textSize = 15f
                setTextColor(NyxUi.color(activity, R.color.nyx_text))
                NyxTheme.tint(this, palette)
                isChecked = mode == current
            })
        }
        group.setOnCheckedChangeListener { g, checkedId ->
            val mode = g.findViewById<RadioButton>(checkedId)?.tag as? String ?: return@setOnCheckedChangeListener
            ComfortPrefs.setShortcutsMode(activity, mode)
        }
        content.addView(group)
        note(activity, content, R.string.settings_shortcuts_desc)
    }

    private fun switch(activity: Activity, content: LinearLayout, label: Int, checked: Boolean, onChange: (Boolean) -> Unit) {
        val pad = NyxUi.dp(activity, 16)
        content.addView(
            SwitchCompat(activity).apply {
                text = activity.getString(label)
                textSize = 15f
                setTextColor(NyxUi.color(activity, R.color.nyx_text))
                setPadding(pad, pad / 2, pad, 0)
                isChecked = checked
                NyxTheme.tint(this, NyxTheme.of(activity))
                setOnCheckedChangeListener { _, on -> onChange(on) }
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
    }

    private fun note(activity: Activity, content: LinearLayout, text: Int) {
        val pad = NyxUi.dp(activity, 16)
        content.addView(TextView(activity).apply {
            this.text = activity.getString(text)
            textSize = 13f
            setTextColor(NyxUi.color(activity, R.color.nyx_dim))
            setPadding(pad, 0, pad, pad / 2)
        })
    }
}
