package io.nyx.browser

import android.app.Activity
import android.content.Intent
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.TextView
import java.text.DateFormat
import java.text.NumberFormat
import java.util.Date

/**
 * Section « Protection contre les pubs » des Réglages : niveau (Standard /
 * Strict = + désagréments), date des listes, « Mettre à jour les listes »,
 * compteurs (page courante, total) et sites autorisés. Préférences locales
 * ([NyxGuardAndroid]), jamais synchronisées. Relue à chaque changement
 * d'état des listes ([listener], à brancher entre onStart et onStop).
 */
class GuardSettings(private val activity: Activity, private val pageBlocked: Int) {

    private val box = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }

    val listener: () -> Unit = { render() }

    fun build(content: LinearLayout) {
        content.addView(NyxUi.section(activity, activity.getString(R.string.guard_section)))
        content.addView(box, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        render()
    }

    private fun note(text: String, color: Int = R.color.nyx_dim): TextView = TextView(activity).apply {
        this.text = text
        textSize = 13f
        setTextColor(NyxUi.color(activity, color))
        val pad = NyxUi.dp(activity, 16)
        setPadding(pad, pad / 4, pad, pad / 4)
    }

    fun render() {
        box.removeAllViews()
        val pad = NyxUi.dp(activity, 16)
        val palette = NyxTheme.of(activity)

        // Niveau.
        val level = NyxGuardAndroid.level()
        val group = RadioGroup(activity).apply { setPadding(pad, 0, pad, 0) }
        val options = listOf(
            Triple(NyxGuardAndroid.LEVEL_STANDARD, R.string.guard_level_standard, R.string.guard_level_standard_desc),
            Triple(NyxGuardAndroid.LEVEL_STRICT, R.string.guard_level_strict, R.string.guard_level_strict_desc),
        )
        for ((id, label, desc) in options) {
            group.addView(RadioButton(activity).apply {
                text = activity.getString(label) + "\n" + activity.getString(desc)
                tag = id
                this.id = View.generateViewId()
                textSize = 14f
                setTextColor(NyxUi.color(activity, R.color.nyx_text))
                NyxTheme.tint(this, palette)
                isChecked = id == level
                isEnabled = !NyxGuardAndroid.updating
            })
        }
        group.setOnCheckedChangeListener { g, checkedId ->
            val chosen = g.findViewById<RadioButton>(checkedId)?.tag as? String ?: return@setOnCheckedChangeListener
            NyxGuardAndroid.setLevel(chosen)
        }
        box.addView(group)

        // État des listes.
        val last = NyxGuardAndroid.lastUpdate()
        val error = NyxGuardAndroid.lastError()
        val status = when {
            NyxGuardAndroid.updating -> activity.getString(R.string.guard_lists_updating)
            last == 0L -> activity.getString(R.string.guard_lists_never)
            else -> activity.getString(R.string.guard_lists_date, DateFormat.getDateInstance(DateFormat.LONG).format(Date(last)))
        }
        box.addView(note(status))
        if (error.isNotEmpty() && !NyxGuardAndroid.updating) {
            box.addView(note(activity.getString(R.string.guard_lists_failed, error), R.color.nyx_error))
        }
        if (!NyxGuardAndroid.updating) {
            box.addView(NyxUi.textButton(activity, activity.getString(R.string.guard_update_now)) {
                NyxGuardAndroid.updateNow()
            }.apply { gravity = android.view.Gravity.START })
        }

        // Compteurs.
        box.addView(note(activity.getString(R.string.guard_count_page, pageBlocked), R.color.nyx_text))
        box.addView(note(activity.getString(R.string.guard_count_total, NumberFormat.getIntegerInstance().format(NyxGuardAndroid.total()))))

        // Pays bloqués (domaines nationaux) : écran dédié.
        box.addView(NyxUi.row(activity).apply {
            addView(
                NyxUi.twoLines(activity, activity.getString(R.string.countries_entry), activity.getString(R.string.countries_entry_desc)),
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            isClickable = true
            setOnClickListener { activity.startActivity(Intent(activity, BlockedCountriesActivity::class.java)) }
        })

        // Sites autorisés (« ⋮ → Autoriser ce site »).
        val allowed = NyxGuardAndroid.allowedCount()
        if (allowed > 0) {
            box.addView(NyxUi.row(activity).apply {
                addView(
                    TextView(activity).apply {
                        text = activity.getString(R.string.guard_allowed_sites, allowed)
                        textSize = 14f
                        setTextColor(NyxUi.color(activity, R.color.nyx_text))
                    },
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
                addView(NyxUi.textButton(activity, activity.getString(R.string.guard_allowed_clear)) {
                    NyxGuardAndroid.clearAllowlist()
                    render()
                })
            })
        }
    }

    companion object {
        /** Compteur « sur cette page », transmis par [MainActivity]. */
        const val EXTRA_PAGE_BLOCKED = "io.nyx.browser.extra.GUARD_PAGE_BLOCKED"
    }
}
