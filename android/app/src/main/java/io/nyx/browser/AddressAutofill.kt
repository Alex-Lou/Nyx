package io.nyx.browser

import android.net.Uri
import android.util.Log
import android.webkit.WebView
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONException
import org.json.JSONObject

/**
 * Adresses dans les pages, comme sur PC — coquille mince au-dessus de
 * `nyx_core::address_autofill` (via [NyxCoffre]) :
 *
 * - le pont `assets/address_autofill.js` (texte fourni par Rust) est
 *   injecté en fin de chargement dans le cadre principal des pages https ;
 *   il poste `{nyx:'address', kind:'focus'|'submit', fields}` sur l'objet
 *   `nyx_address` de [WebViewCompat.addWebMessageListener] (cadre principal
 *   seulement, origine fournie par la WebView) ;
 * - focus dans un formulaire d'adresse : petit menu themé « Remplir avec :
 *   Maison — 12 rue… » ; RIEN n'est rempli sans appui sur une entrée ;
 * - envoi d'un formulaire d'adresse : « Enregistrer cette adresse ? »
 *   (Oui/Non), comme pour les mots de passe, désactivable dans
 *   Bibliothèque › Adresses.
 *
 * Jamais en navigation privée (pas d'attache), ni sans WEB_MESSAGE_LISTENER.
 */
class AddressAutofill(private val activity: AppCompatActivity) {

    private var dialog: AlertDialog? = null
    private var menu: NyxMenu? = null

    /** À appeler avant le premier chargement de la WebView (onglet normal). */
    fun attach(webView: WebView) {
        if (!NyxCoffre.loaded || !WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) return
        val listener = WebViewCompat.WebMessageListener { view, message, sourceOrigin, isMainFrame, _ ->
            val data = message.data
            if (isMainFrame && data != null) onMessage(view, data, sourceOrigin)
        }
        try {
            WebViewCompat.addWebMessageListener(webView, CHANNEL, setOf("https://*"), listener)
        } catch (e: IllegalArgumentException) {
            // Règle refusée par une WebView ancienne : pas d'adresses (le
            // filtre https est de toute façon refait côté Rust).
            Log.w(TAG, "Adresses indisponibles sur cette WebView", e)
        }
    }

    /** Chargement principal terminé : pont injecté (pages https, coffre ouvert). */
    fun onPageFinished(view: WebView, url: String?) {
        if (url == null || !url.startsWith("https://") || NewTabPage.isNewTab(url) || !VaultRepo.isOpen) return
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) return
        val js = bridge ?: return
        view.evaluateJavascript(js, null)
    }

    private val bridge: String? by lazy {
        if (NyxCoffre.loaded) NyxCoffre.addressBridge()?.takeIf { it.isNotEmpty() } else null
    }

    private fun onMessage(view: WebView, message: String, sourceOrigin: Uri) {
        if (!VaultRepo.isOpen || activity.isFinishing || activity.isDestroyed) return
        val topUrl = view.url ?: return
        val source = sourceOrigin.toString()
        val kind = try {
            JSONObject(message).optString("kind")
        } catch (e: JSONException) {
            return
        }
        when (kind) {
            "focus" -> suggest(view, source, topUrl, message)
            "submit" -> offer(source, topUrl, message)
        }
    }

    private fun suggest(view: WebView, source: String, topUrl: String, message: String) {
        val json = NyxCoffre.addressSuggest(source, topUrl, message, false).orEmpty()
        if (json.isEmpty()) return
        val items = try {
            val array = JSONObject(json).getJSONArray("suggestions")
            (0 until array.length()).map { array.getJSONObject(it).let { o -> o.getString("uuid") to o.getString("label") } }
        } catch (e: JSONException) {
            return
        }
        if (items.isEmpty()) return
        menu?.dismiss()
        val m = NyxMenu(activity, view)
        items.forEachIndexed { i, (_, label) ->
            m.add(ITEM_BASE + i, activity.getString(R.string.address_fill_with, label))
        }
        m.add(ITEM_IGNORE, R.string.address_fill_ignore)
        m.setOnItemClickListener { item ->
            val index = item.id - ITEM_BASE
            if (item.id == ITEM_IGNORE || index !in items.indices) return@setOnItemClickListener
            // Appui de l'utilisateur : remplissage, si la page n'a pas changé.
            if (view.url != topUrl || !VaultRepo.isOpen) return@setOnItemClickListener
            val js = NyxCoffre.addressFill(topUrl, message, items[index].first).orEmpty()
            if (js.isNotEmpty()) view.evaluateJavascript(js, null)
        }
        menu = m
        m.show()
    }

    private fun offer(source: String, topUrl: String, message: String) {
        val json = NyxCoffre.addressOffer(source, topUrl, message, false).orEmpty()
        if (json.isEmpty()) return
        val question = try {
            JSONObject(json).getString("question")
        } catch (e: JSONException) {
            return
        }
        dialog?.dismiss()
        var accepted = false
        val d = NyxTheme.dialog(activity)
            .setTitle(R.string.address_offer_title)
            .setMessage(question)
            .setPositiveButton(R.string.yes) { _, _ -> accepted = true }
            .setNegativeButton(R.string.no, null)
            .create()
        d.setOnDismissListener {
            if (dialog === d) dialog = null
            if (accepted && VaultRepo.isOpen && NyxCoffre.addressSaveSubmitted(topUrl, message)) {
                NyxToast.show(activity, R.string.address_offer_saved)
            }
        }
        dialog = d
        d.show()
    }

    fun release() {
        dialog?.dismiss()
        dialog = null
        menu?.dismiss()
        menu = null
    }

    private companion object {
        const val TAG = "NyxAddress"
        const val CHANNEL = "nyx_address"
        const val ITEM_BASE = 100
        const val ITEM_IGNORE = 99
    }
}
