package io.nyx.browser

import android.content.ContentProvider
import android.content.ContentValues
import android.content.UriMatcher
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.provider.BaseColumns

/**
 * Raccourcis de l'accueil pour WuOS (carte « Nyx » de son écran d'accueil),
 * en lecture seule — contrat `docs/wuos-contrat.md`, v1.1 (proposition).
 *
 * Protégé par la permission `io.nyx.browser.permission.READ_SHORTCUTS`,
 * niveau `signature` : seules les applis signées par la même clé que Nyx
 * peuvent lire. Exporté pour cela seulement ; aucune écriture.
 *
 * * `content://io.nyx.browser.shortcuts/shortcuts` : `_id`, `title`,
 *   `url`, `color` (ARGB), `icon` (PNG ≤ 12 Ko, ou `null`), dans l'ordre ;
 * * `content://io.nyx.browser.shortcuts/last_tab` : au plus une ligne,
 *   `title`, `url` du dernier onglet normal (jamais un onglet privé).
 *
 * Rien d'autre : ni historique, ni mots de passe, ni favoris. Chaque
 * changement est annoncé par `ContentResolver.notifyChange` sur l'URI
 * concernée ([SHORTCUTS_URI], [LAST_TAB_URI]).
 */
class ShortcutsProvider : ContentProvider() {

    // Aucun travail au démarrage du processus (le provider naît avant NyxApp).
    override fun onCreate(): Boolean = true

    override fun query(
        uri: Uri,
        projection: Array<out String>?,
        selection: String?,
        selectionArgs: Array<out String>?,
        sortOrder: String?,
    ): Cursor? {
        val context = context ?: return null
        return when (matcher.match(uri)) {
            MATCH_SHORTCUTS -> {
                val snap = HomeShortcuts.snapshot(context)
                val cursor = MatrixCursor(SHORTCUT_COLUMNS, snap.items.size)
                snap.items.forEachIndexed { i, s ->
                    cursor.addRow(arrayOf<Any?>(i.toLong(), s.title, s.url, s.color, snap.icon(s)))
                }
                cursor.setNotificationUri(context.contentResolver, SHORTCUTS_URI)
                cursor
            }
            MATCH_LAST_TAB -> {
                val cursor = MatrixCursor(LAST_TAB_COLUMNS, 1)
                TabSession.readActive(context)?.let { cursor.addRow(arrayOf<Any?>(0L, it.title, it.url)) }
                cursor.setNotificationUri(context.contentResolver, LAST_TAB_URI)
                cursor
            }
            else -> null
        }
    }

    override fun getType(uri: Uri): String? = when (matcher.match(uri)) {
        MATCH_SHORTCUTS -> "vnd.android.cursor.dir/vnd.$AUTHORITY.shortcut"
        MATCH_LAST_TAB -> "vnd.android.cursor.item/vnd.$AUTHORITY.tab"
        else -> null
    }

    // Lecture seule.
    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int = 0

    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Int = 0

    companion object {
        const val AUTHORITY = "io.nyx.browser.shortcuts"
        const val PERMISSION = "io.nyx.browser.permission.READ_SHORTCUTS"
        val SHORTCUTS_URI: Uri = Uri.parse("content://$AUTHORITY/shortcuts")
        val LAST_TAB_URI: Uri = Uri.parse("content://$AUTHORITY/last_tab")

        const val COL_TITLE = "title"
        const val COL_URL = "url"
        const val COL_COLOR = "color"
        const val COL_ICON = "icon"

        private val SHORTCUT_COLUMNS = arrayOf(BaseColumns._ID, COL_TITLE, COL_URL, COL_COLOR, COL_ICON)
        private val LAST_TAB_COLUMNS = arrayOf(BaseColumns._ID, COL_TITLE, COL_URL)

        private const val MATCH_SHORTCUTS = 1
        private const val MATCH_LAST_TAB = 2
        private val matcher = UriMatcher(UriMatcher.NO_MATCH).apply {
            addURI(AUTHORITY, "shortcuts", MATCH_SHORTCUTS)
            addURI(AUTHORITY, "last_tab", MATCH_LAST_TAB)
        }
    }
}
