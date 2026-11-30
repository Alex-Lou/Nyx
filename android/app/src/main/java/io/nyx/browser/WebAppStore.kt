package io.nyx.browser

import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.util.Log
import androidx.core.content.pm.ShortcutManagerCompat
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.io.IOException

/** Appli web installée (cf. `nyx_core::webapp`). Couleurs en ARGB opaque. */
data class InstalledApp(
    val id: String,
    val name: String,
    val label: String,
    val startUrl: String,
    val scope: String,
    val origin: String,
    val themeColor: Int?,
    val backgroundColor: Int?,
)

/**
 * Applis web installées : liste JSON dans les préférences privées de l'app
 * (`nyx_webapps`), icônes PNG dans `filesDir/webapps/`. Jamais
 * synchronisées, jamais sauvegardées (`allowBackup="false"`). Thread UI.
 */
object WebAppStore {
    private const val TAG = "NyxWebApps"
    private const val PREFS = "nyx_webapps"
    private const val KEY_APPS = "apps"
    const val SHORTCUT_PREFIX = "webapp-"
    private const val URI_SCHEME = "nyx-webapp"

    /** Identifiant produit par Rust : 16 hex (jamais de chemin). */
    private val ID = Regex("^[0-9a-f]{16}$")

    fun isValidId(id: String?): Boolean = id != null && ID.matches(id)

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun all(context: Context): List<InstalledApp> {
        val raw = prefs(context).getString(KEY_APPS, null) ?: return emptyList()
        return try {
            val arr = JSONArray(raw)
            (0 until arr.length()).mapNotNull { arr.optJSONObject(it)?.let(::fromJson) }
        } catch (e: JSONException) {
            Log.w(TAG, "Liste des applis illisible", e)
            emptyList()
        }
    }

    fun get(context: Context, id: String): InstalledApp? = all(context).firstOrNull { it.id == id }

    fun put(context: Context, app: InstalledApp) {
        val apps = all(context).filterNot { it.id == app.id } + app
        save(context, apps)
    }

    private fun save(context: Context, apps: List<InstalledApp>) {
        val arr = JSONArray()
        for (a in apps) arr.put(toJson(a))
        prefs(context).edit().putString(KEY_APPS, arr.toString()).apply()
    }

    /** Retire l'appli, son icône, et désactive son raccourci épinglé. */
    fun uninstall(context: Context, id: String) {
        save(context, all(context).filterNot { it.id == id })
        iconFile(context, id)?.delete()
        try {
            ShortcutManagerCompat.disableShortcuts(
                context,
                listOf(SHORTCUT_PREFIX + id),
                context.getString(R.string.webapp_uninstalled),
            )
        } catch (e: RuntimeException) {
            // Lanceur sans raccourcis, ou raccourci inconnu : rien à faire.
            Log.w(TAG, "Raccourci non désactivé", e)
        }
    }

    /** Réinstallation : un raccourci désactivé doit être réactivé avant d'être épinglé. */
    fun reenableShortcut(context: Context, id: String) {
        try {
            context.getSystemService(ShortcutManager::class.java)?.enableShortcuts(listOf(SHORTCUT_PREFIX + id))
        } catch (e: RuntimeException) {
            Log.w(TAG, "Raccourci non réactivé", e)
        }
    }

    fun iconFile(context: Context, id: String): File? =
        if (isValidId(id)) File(File(context.filesDir, "webapps"), "$id.png") else null

    fun saveIcon(context: Context, id: String, bitmap: Bitmap) {
        val file = iconFile(context, id) ?: return
        try {
            file.parentFile?.mkdirs()
            FileOutputStream(file).use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
        } catch (e: IOException) {
            Log.w(TAG, "Icône non enregistrée", e)
        }
    }

    fun loadIcon(context: Context, id: String): Bitmap? {
        val file = iconFile(context, id)?.takeIf { it.isFile } ?: return null
        return BitmapFactory.decodeFile(file.path)
    }

    /**
     * Intent de lancement (raccourci, Réglages) : une URI distincte par appli,
     * pour que chacune soit son propre document dans les Récents.
     */
    fun launchIntent(context: Context, id: String): Intent =
        Intent(context, WebAppActivity::class.java)
            .setAction(Intent.ACTION_VIEW)
            .setData(Uri.Builder().scheme(URI_SCHEME).authority("app").appendPath(id).build())

    /** Identifiant lu dans un intent de lancement ; `null` si invalide. */
    fun idFrom(intent: Intent?): String? {
        val data = intent?.data ?: return null
        if (data.scheme != URI_SCHEME) return null
        return data.lastPathSegment?.takeIf { isValidId(it) }
    }

    private fun toJson(a: InstalledApp): JSONObject = JSONObject()
        .put("id", a.id)
        .put("name", a.name)
        .put("label", a.label)
        .put("start_url", a.startUrl)
        .put("scope", a.scope)
        .put("origin", a.origin)
        .put("theme_color", a.themeColor ?: JSONObject.NULL)
        .put("background_color", a.backgroundColor ?: JSONObject.NULL)

    /** Lit une appli (stockée, ou JSON de `NyxCore.webAppFrom*`). */
    fun fromJson(o: JSONObject): InstalledApp? {
        val id = o.optString("id")
        val start = o.optString("start_url")
        val scope = o.optString("scope")
        if (!isValidId(id) || start.isEmpty() || scope.isEmpty()) return null
        val name = o.optString("name").ifEmpty { Uri.parse(start).host.orEmpty() }
        return InstalledApp(
            id = id,
            name = name,
            label = o.optString("label").ifEmpty { o.optString("short_name").ifEmpty { name } },
            startUrl = start,
            scope = scope,
            origin = o.optString("origin"),
            themeColor = if (o.isNull("theme_color")) null else o.optInt("theme_color"),
            backgroundColor = if (o.isNull("background_color")) null else o.optInt("background_color"),
        )
    }
}
