package io.nyx.browser

import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.CheckBox
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/**
 * Réglages › Pays bloqués : domaines nationaux (ccTLD, IDN compris) rangés
 * par région, repliables ; un drapeau par pays et une case par domaine.
 * Liste et décisions en Rust (`nyx_core::tld_block`, présélection du
 * propriétaire) ; préférence locale ([NyxGuardAndroid], jamais
 * synchronisée). Chaque case s'applique tout de suite, partout.
 */
class BlockedCountriesActivity : AppCompatActivity() {

    private lateinit var content: LinearLayout

    /** Régions dépliées (gardées le temps de l'écran). */
    private val open = mutableSetOf<String>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        NyxTheme.track(this)
        val root = NyxUi.root(this)
        root.addView(NyxUi.header(this, getString(R.string.countries_title)))
        content = NyxUi.MaxWidthLinearLayout(this, resources.getDimensionPixelSize(R.dimen.content_max_width)).apply {
            orientation = LinearLayout.VERTICAL
        }
        root.addView(
            ScrollView(this).apply {
                addView(
                    content,
                    FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                        Gravity.CENTER_HORIZONTAL,
                    ),
                )
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
        )
        setContentView(root)
        render()
    }

    private fun note(text: String): TextView = TextView(this).apply {
        this.text = text
        textSize = 13f
        setTextColor(NyxUi.color(this@BlockedCountriesActivity, R.color.nyx_dim))
        val pad = NyxUi.dp(this@BlockedCountriesActivity, 16)
        setPadding(pad, pad / 2, pad, pad / 2)
    }

    private fun render() {
        content.removeAllViews()
        content.addView(note(getString(R.string.countries_intro)))
        content.addView(note(getString(R.string.countries_darkweb)))
        content.addView(note(getString(R.string.countries_limits)))
        val regions = try {
            JSONArray(NyxGuardAndroid.countries())
        } catch (e: JSONException) {
            JSONArray()
        }
        for (r in 0 until regions.length()) {
            val region = regions.optJSONObject(r) ?: continue
            addRegion(region)
        }
        content.addView(NyxUi.textButton(this, getString(R.string.countries_reset)) {
            NyxGuardAndroid.resetBlockedTlds()
            render()
        }.apply { gravity = Gravity.START })
    }

    /** En-tête de région (compte des domaines bloqués) + pays, repliables. */
    private fun addRegion(region: JSONObject) {
        val name = region.optString("region")
        val countries = region.optJSONArray("countries") ?: JSONArray()
        var blocked = 0
        for (c in 0 until countries.length()) {
            val tlds = countries.optJSONObject(c)?.optJSONArray("tlds") ?: continue
            for (t in 0 until tlds.length()) if (tlds.optJSONObject(t)?.optBoolean("on") == true) blocked++
        }
        val list = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = if (name in open) View.VISIBLE else View.GONE
        }
        val header = NyxUi.section(this, (if (name in open) "▾ " else "▸ ") + getString(R.string.countries_region, name, blocked))
        header.isClickable = true
        header.setOnClickListener {
            if (name in open) open -= name else open += name
            list.visibility = if (name in open) View.VISIBLE else View.GONE
            header.text = (if (name in open) "▾ " else "▸ ") + getString(R.string.countries_region, name, blocked)
        }
        content.addView(header)
        for (c in 0 until countries.length()) {
            val country = countries.optJSONObject(c) ?: continue
            list.addView(countryRow(country))
        }
        content.addView(list)
    }

    /** Drapeau + nom, puis une case par domaine du pays. */
    private fun countryRow(country: JSONObject): View {
        val row = NyxUi.row(this)
        row.addView(
            TextView(this).apply {
                text = country.optString("flag") + "  " + country.optString("name")
                textSize = 15f
                setTextColor(NyxUi.color(this@BlockedCountriesActivity, R.color.nyx_text))
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        val tlds = country.optJSONArray("tlds") ?: JSONArray()
        val palette = NyxTheme.of(this)
        for (t in 0 until tlds.length()) {
            val tld = tlds.optJSONObject(t) ?: continue
            val code = tld.optString("tld")
            row.addView(CheckBox(this).apply {
                text = tld.optString("label")
                textSize = 14f
                isChecked = tld.optBoolean("on")
                setTextColor(NyxUi.color(this@BlockedCountriesActivity, R.color.nyx_text))
                NyxTheme.tint(this, palette)
                setOnCheckedChangeListener { _, checked -> NyxGuardAndroid.setBlockedTld(code, checked) }
            })
        }
        return row
    }
}
