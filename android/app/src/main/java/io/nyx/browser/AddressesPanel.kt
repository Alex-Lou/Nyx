package io.nyx.browser

import android.content.DialogInterface
import android.text.InputType
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.widget.SwitchCompat
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/**
 * Onglet « Adresses » de [LibraryActivity] : liste, ajout, modification,
 * suppression (synchronisées avec les appareils liés), et réglage
 * « Proposer d'enregistrer les adresses saisies ». Données et règles dans
 * le coffre (Rust, via [NyxCoffre]) ; ici, l'affichage seulement.
 */
object AddressesPanel {

    data class Address(
        val uuid: String,
        val label: String,
        val name: String,
        val street: String,
        val postalCode: String,
        val city: String,
        val country: String,
        val phone: String,
        val email: String,
    ) {
        fun title(): String = label.ifBlank { city.ifBlank { street.lineSequence().firstOrNull().orEmpty() } }

        fun summary(): String = listOf(
            street.lineSequence().firstOrNull().orEmpty(),
            listOf(postalCode, city).filter { it.isNotBlank() }.joinToString(" "),
            country,
        ).filter { it.isNotBlank() }.joinToString(", ")

        fun toJson(): String = JSONObject()
            .put("uuid", uuid)
            .put("label", label)
            .put("name", name)
            .put("street", street)
            .put("postal_code", postalCode)
            .put("city", city)
            .put("country", country)
            .put("phone", phone)
            .put("email", email)
            .toString()
    }

    private fun list(): List<Address> = try {
        val array = JSONArray(if (NyxCoffre.loaded && VaultRepo.isOpen) NyxCoffre.addressesJson() ?: "[]" else "[]")
        (0 until array.length()).map {
            val o = array.getJSONObject(it)
            Address(
                o.optString("uuid"),
                o.optString("label"),
                o.optString("name"),
                o.optString("street"),
                o.optString("postal_code"),
                o.optString("city"),
                o.optString("country"),
                o.optString("phone"),
                o.optString("email"),
            )
        }
    } catch (e: JSONException) {
        emptyList()
    }

    /** Remplit [container] (vidé par l'appelant) ; [refresh] redessine l'écran. */
    fun render(activity: AppCompatActivity, container: LinearLayout, refresh: () -> Unit) {
        if (!NyxCoffre.loaded) {
            container.addView(NyxUi.placeholder(activity, activity.getString(R.string.vault_locked)))
            return
        }
        val pad = NyxUi.dp(activity, 16)
        container.addView(
            SwitchCompat(activity).apply {
                text = activity.getString(R.string.address_offer_switch)
                textSize = 15f
                setTextColor(NyxUi.color(activity, R.color.nyx_text))
                setPadding(pad, pad / 2, pad, 0)
                isChecked = NyxCoffre.addressOfferEnabled()
                NyxTheme.tint(this, NyxTheme.of(activity))
                setOnCheckedChangeListener { _, on -> NyxCoffre.setAddressOfferEnabled(on) }
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        container.addView(TextView(activity).apply {
            text = activity.getString(R.string.address_offer_desc)
            textSize = 13f
            setTextColor(NyxUi.color(activity, R.color.nyx_dim))
            setPadding(pad, 0, pad, pad / 2)
        })
        container.addView(NyxUi.textButton(activity, activity.getString(R.string.address_add)) {
            edit(activity, null, refresh)
        }.apply { gravity = android.view.Gravity.START or android.view.Gravity.CENTER_VERTICAL })

        val items = list()
        if (items.isEmpty()) {
            container.addView(NyxUi.placeholder(activity, activity.getString(R.string.addresses_empty)))
            return
        }
        for (a in items) {
            val row = NyxUi.row(activity)
            val text = NyxUi.twoLines(activity, a.title(), a.summary())
            text.setOnClickListener { edit(activity, a, refresh) }
            row.addView(text, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            row.addView(NyxUi.textButton(activity, activity.getString(R.string.address_edit)) { edit(activity, a, refresh) })
            row.addView(NyxUi.iconButton(activity, R.drawable.ic_close, activity.getString(R.string.delete)) {
                VaultDialogs.confirm(activity, activity.getString(R.string.address_delete_confirm, a.title())) {
                    if (NyxCoffre.addressDelete(a.uuid)) refresh()
                }
            })
            container.addView(row)
        }
    }

    /** Formulaire d'ajout (`current` nul) ou de modification. */
    private fun edit(activity: AppCompatActivity, current: Address?, refresh: () -> Unit) {
        val pad = NyxUi.dp(activity, 20)
        val form = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad / 2, pad, 0)
        }
        fun field(hint: Int, value: String, type: Int, lines: Int = 1): EditText = EditText(activity).apply {
            setHint(hint)
            setText(value)
            inputType = type
            // Nyx gère ces données : pas de service d'autofill tiers ici.
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            if (lines > 1) {
                minLines = 2
                maxLines = lines
            } else {
                setSingleLine(true)
            }
            setTextColor(NyxTheme.color(activity, R.color.nyx_text))
            setHintTextColor(NyxTheme.color(activity, R.color.nyx_dim))
        }.also { form.addView(it) }

        val text = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_WORDS
        val label = field(R.string.address_label_hint, current?.label.orEmpty(), text)
        val name = field(R.string.address_name_hint, current?.name.orEmpty(), InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PERSON_NAME)
        val street = field(
            R.string.address_street_hint,
            current?.street.orEmpty(),
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_POSTAL_ADDRESS or InputType.TYPE_TEXT_FLAG_MULTI_LINE,
            lines = 4,
        )
        val postal = field(R.string.address_postal_hint, current?.postalCode.orEmpty(), InputType.TYPE_CLASS_TEXT)
        val city = field(R.string.address_city_hint, current?.city.orEmpty(), text)
        val country = field(R.string.address_country_hint, current?.country.orEmpty(), text)
        val phone = field(R.string.address_phone_hint, current?.phone.orEmpty(), InputType.TYPE_CLASS_PHONE)
        val email = field(
            R.string.address_email_hint,
            current?.email.orEmpty(),
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS,
        )
        val error = TextView(activity).apply {
            setTextColor(NyxTheme.color(activity, R.color.nyx_error))
            visibility = View.GONE
            setPadding(0, pad / 3, 0, 0)
        }
        form.addView(error)

        val dialog = NyxTheme.dialog(activity)
            .setTitle(if (current == null) R.string.address_new_title else R.string.address_edit_title)
            .setView(ScrollView(activity).apply { addView(form) })
            .setPositiveButton(R.string.address_save, null)
            .setNegativeButton(R.string.cancel, null)
            .create()
        dialog.setOnShowListener {
            dialog.getButton(DialogInterface.BUTTON_POSITIVE).setOnClickListener {
                val a = Address(
                    current?.uuid.orEmpty(),
                    label.text.toString(),
                    name.text.toString(),
                    street.text.toString(),
                    postal.text.toString(),
                    city.text.toString(),
                    country.text.toString(),
                    phone.text.toString(),
                    email.text.toString(),
                )
                val result = try {
                    JSONObject(NyxCoffre.addressSave(a.toJson()) ?: "{}")
                } catch (e: JSONException) {
                    JSONObject()
                }
                if (result.optBoolean("ok")) {
                    dialog.dismiss()
                    NyxToast.show(activity, R.string.address_saved)
                    refresh()
                } else {
                    error.text = activity.getString(R.string.address_save_failed, result.optString("error"))
                    error.visibility = View.VISIBLE
                }
            }
        }
        dialog.show()
    }
}
