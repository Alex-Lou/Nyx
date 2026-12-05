package io.nyx.browser

import android.app.Activity
import android.content.Intent
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.widget.SwitchCompat
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Paramètres › « Journal de diagnostic » (cf. [NyxLog]) : mode détaillé
 * (24 h, puis retour seul au mode normal), afficher, partager, effacer.
 */
object NyxLogSettings {

    fun build(activity: Activity, content: LinearLayout) {
        val pad = NyxUi.dp(activity, 16)
        content.addView(NyxUi.section(activity, activity.getString(R.string.log_title)))
        val note = TextView(activity).apply {
            textSize = 13f
            setTextColor(NyxUi.color(activity, R.color.nyx_dim))
            setPadding(pad, 0, pad, pad / 2)
        }
        fun describe() {
            val until = NyxLog.detailedUntil()
            note.text = if (until > 0L) {
                val whenText = SimpleDateFormat("dd/MM 'à' HH:mm", Locale.FRANCE).format(Date(until))
                activity.getString(R.string.log_detailed_until, whenText)
            } else {
                activity.getString(R.string.log_detailed_desc)
            }
        }
        content.addView(
            SwitchCompat(activity).apply {
                text = activity.getString(R.string.log_detailed)
                textSize = 15f
                setTextColor(NyxUi.color(activity, R.color.nyx_text))
                setPadding(pad, pad / 2, pad, 0)
                isChecked = NyxLog.detailedUntil() > 0L
                NyxTheme.tint(this, NyxTheme.of(activity))
                setOnCheckedChangeListener { _, checked ->
                    NyxLog.setDetailed(checked)
                    describe()
                }
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        describe()
        content.addView(note)
        content.addView(row(activity, R.string.log_open, R.string.log_open_desc) {
            activity.startActivity(Intent(activity, NyxLogActivity::class.java))
        })
        content.addView(row(activity, R.string.log_share_row, R.string.log_share_row_desc) {
            activity.startActivity(Intent(activity, NyxLogActivity::class.java).putExtra(NyxLogActivity.EXTRA_SHARE, true))
        })
        content.addView(row(activity, R.string.log_clear, R.string.log_clear_desc) {
            NyxTheme.dialog(activity)
                .setTitle(R.string.log_clear_title)
                .setMessage(R.string.log_clear_message)
                .setPositiveButton(R.string.log_clear) { _, _ ->
                    NyxLog.clear()
                    NyxToast.show(activity, R.string.log_cleared)
                }
                .setNegativeButton(android.R.string.cancel, null)
                .show()
        })
    }

    private fun row(activity: Activity, title: Int, subtitle: Int, onClick: () -> Unit): LinearLayout =
        NyxUi.row(activity).apply {
            isClickable = true
            isFocusable = true
            setOnClickListener { onClick() }
            addView(
                NyxUi.twoLines(activity, activity.getString(title), activity.getString(subtitle)),
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
        }
}
