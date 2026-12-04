package io.nyx.browser

import android.text.InputType
import android.view.View
import android.widget.EditText
import android.widget.LinearLayout
import androidx.appcompat.app.AppCompatActivity

/**
 * Dialogues des raccourcis de l'accueil : appui long (Renommer / Déplacer /
 * Retirer), « + Ajouter » (favoris ou adresse tapée) et « Ajouter à
 * l'accueil » depuis le menu ⋮. Tout passe par [HomeShortcuts] (coffre
 * ouvert, adresses http(s) seulement).
 */
object HomeShortcutDialogs {

    /** Appui long sur le raccourci [index]. */
    fun itemMenu(activity: AppCompatActivity, index: Int) {
        if (!alive(activity)) return
        val item = HomeShortcuts.list().getOrNull(index) ?: return
        val actions = arrayOf(
            activity.getString(R.string.shortcut_rename),
            activity.getString(R.string.shortcut_move),
            activity.getString(R.string.shortcut_remove),
        )
        NyxTheme.dialog(activity)
            .setTitle(item.title)
            .setItems(actions) { _, which ->
                when (which) {
                    0 -> rename(activity, index)
                    1 -> move(activity, index)
                    2 -> if (!HomeShortcuts.remove(activity, index)) locked(activity)
                }
            }
            .show()
    }

    private fun rename(activity: AppCompatActivity, index: Int) {
        val item = HomeShortcuts.list().getOrNull(index) ?: return
        val field = textField(activity, R.string.shortcut_name_hint, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES)
        field.setText(item.title)
        field.setSelection(field.text.length)
        NyxTheme.dialog(activity)
            .setTitle(R.string.shortcut_rename)
            .setView(wrap(activity, field))
            .setPositiveButton(android.R.string.ok) { _, _ ->
                if (!HomeShortcuts.rename(activity, index, field.text.toString())) locked(activity)
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    /** Nouvelle place : « En 1re position », « En 2e position »… */
    private fun move(activity: AppCompatActivity, index: Int) {
        val list = HomeShortcuts.list()
        if (list.size < 2 || index !in list.indices) return
        val places = Array(list.size) { i ->
            activity.getString(R.string.shortcut_position, i + 1, list[i].title)
        }
        NyxTheme.dialog(activity)
            .setTitle(R.string.shortcut_move)
            .setSingleChoiceItems(places, index) { dialog, which ->
                dialog.dismiss()
                if (which != index && !HomeShortcuts.move(activity, index, which)) locked(activity)
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    /** « + Ajouter » : favoris pas encore à l'accueil, puis « Autre adresse… ». */
    fun add(activity: AppCompatActivity) {
        if (!alive(activity)) return
        if (!VaultRepo.isOpen) return locked(activity)
        if (HomeShortcuts.list().size >= HomeShortcuts.MAX) {
            NyxToast.show(activity, activity.getString(R.string.shortcut_full, HomeShortcuts.MAX))
            return
        }
        val bookmarks = VaultRepo.bookmarks()
            .filter { HomeShortcuts.cleanUrl(it.url) != null && !HomeShortcuts.contains(it.url) }
            .take(MAX_BOOKMARKS)
        if (bookmarks.isEmpty()) return addTyped(activity)
        val labels = (bookmarks.map { it.title.ifBlank { it.url } } + activity.getString(R.string.shortcut_other)).toTypedArray()
        NyxTheme.dialog(activity)
            .setTitle(R.string.shortcut_add_title)
            .setItems(labels) { _, which ->
                val b = bookmarks.getOrNull(which)
                if (b == null) addTyped(activity) else report(activity, HomeShortcuts.add(activity, b.url, b.title))
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    /** Adresse et nom tapés. */
    private fun addTyped(activity: AppCompatActivity) {
        val url = textField(activity, R.string.shortcut_url_hint, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI)
        val name = textField(activity, R.string.shortcut_name_hint, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES)
        NyxTheme.dialog(activity)
            .setTitle(R.string.shortcut_add_title)
            .setView(wrap(activity, url, name))
            .setPositiveButton(R.string.shortcut_add_ok) { _, _ ->
                // Même résolution que la barre d'adresse (« exemple.fr » → https://…).
                val typed = url.text.toString().trim()
                val resolved = if (typed.isEmpty()) "" else NyxCore.safeResolveInput(typed)
                val target = if (resolved.startsWith("http://") || resolved.startsWith("https://")) resolved else typed
                report(activity, HomeShortcuts.add(activity, target, name.text.toString()))
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    /** Menu ⋮ « Ajouter à l'accueil » : la page courante. */
    fun addPage(activity: AppCompatActivity, url: String, title: String) {
        report(activity, HomeShortcuts.add(activity, url, title))
    }

    private fun report(activity: AppCompatActivity, result: HomeShortcuts.AddResult) {
        val text = when (result) {
            HomeShortcuts.AddResult.ADDED -> activity.getString(R.string.shortcut_added)
            HomeShortcuts.AddResult.EXISTS -> activity.getString(R.string.shortcut_exists)
            HomeShortcuts.AddResult.FULL -> activity.getString(R.string.shortcut_full, HomeShortcuts.MAX)
            HomeShortcuts.AddResult.LOCKED -> activity.getString(R.string.vault_locked)
            HomeShortcuts.AddResult.INVALID -> activity.getString(R.string.shortcut_invalid)
        }
        NyxToast.show(activity, text)
    }

    private fun locked(activity: AppCompatActivity) = NyxToast.show(activity, R.string.vault_locked)

    private fun alive(activity: AppCompatActivity) = !activity.isFinishing && !activity.isDestroyed

    private fun textField(activity: AppCompatActivity, hint: Int, type: Int): EditText = EditText(activity).apply {
        setHint(hint)
        inputType = type
        setSingleLine(true)
        importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        setTextColor(NyxTheme.color(activity, R.color.nyx_text))
        setHintTextColor(NyxTheme.color(activity, R.color.nyx_dim))
    }

    private fun wrap(activity: AppCompatActivity, vararg fields: View): View {
        val pad = (20 * activity.resources.displayMetrics.density).toInt()
        return LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad / 2, pad, 0)
            for (f in fields) addView(f)
        }
    }

    private const val MAX_BOOKMARKS = 30
}
