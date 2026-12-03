package io.nyx.browser

import android.content.Context
import android.content.pm.PackageManager
import android.content.pm.ProviderInfo
import android.database.ContentObserver
import android.database.Cursor
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/** Palette WuOS (contrat v1, `docs/wuos-contrat.md`) : couleurs ARGB. */
data class WuPalette(
    val theme: String,
    val light: Boolean,
    val bg: Int,
    val elev1: Int,
    val elev2: Int,
    val elev3: Int,
    val surface: Int,
    val text: Int,
    val text2: Int,
    val muted: Int,
    val accent: Int,
    val accent2: Int,
    val onAccent: Int,
    val danger: Int,
    val line: Int,
    val font: String,
    val digits: String,
    /** Fin du dégradé du fond (colonne facultative `bg2` ; = [bg] si absente). */
    val bg2: Int = bg,
) {
    /**
     * Ordre de `nyx_core::theme::WuPalette::from_argb` : [WuLook.COLOR_COLUMNS]
     * puis [bg2] (14ᵉ valeur, facultative côté Rust).
     */
    fun colors(): IntArray = intArrayOf(
        bg, elev1, elev2, elev3, surface, text, text2, muted, accent, accent2, onAccent, danger, line, bg2,
    )
}

/** Police WuOS copiée dans le cache de Nyx et chargée. */
class WuFont(val file: File, val typeface: Typeface, val mime: String)

/** Dernière lecture valide du provider WuOS. */
class WuLookState(val palette: WuPalette, val textFont: WuFont?, val digitsFont: WuFont?)

/**
 * Lecture du thème du lanceur WuOS : `content://app.wuos.look/look`.
 *
 * Responsabilité unique : lire, valider et exposer [state] (null = thème
 * Nyx). Aucune décision d'affichage ici (cf. [NyxTheme]).
 *
 * Sécurité : avant toute requête, l'autorité `app.wuos.look` doit être
 * servie par le paquet `app.wuos` (sinon une autre appli pourrait la
 * déclarer et pousser couleurs ou polices) ; les polices sont plafonnées à
 * 5 Mo, leur signature TTF/OTF vérifiée, et tout échec retombe sur les
 * polices système. Lecture hors du thread UI ; écouteurs sur le thread UI.
 */
object WuLook {
    private const val TAG = "WuLook"
    const val PACKAGE = "app.wuos"
    private const val AUTHORITY = "app.wuos.look"
    private val LOOK_URI: Uri = Uri.parse("content://$AUTHORITY/look")
    private val FONT_TEXT_URI: Uri = Uri.parse("content://$AUTHORITY/font/text")
    private val FONT_DIGITS_URI: Uri = Uri.parse("content://$AUTHORITY/font/digits")
    private const val MAX_FONT = 5L * 1024 * 1024
    private const val FONT_DIR = "wuos"
    private const val PREFS = "nyx_look"
    private const val KEY_LAST = "wuos_last"

    /** Colonnes couleur obligatoires, dans l'ordre de [WuPalette.colors]. */
    val COLOR_COLUMNS = listOf(
        "bg", "elev1", "elev2", "elev3", "surface", "text", "text2", "muted",
        "accent", "accent2", "onAccent", "danger", "line",
    )

    private val io: ExecutorService = Executors.newSingleThreadExecutor { r -> Thread(r, "nyx-wuos") }
    private val main = Handler(Looper.getMainLooper())
    private val listeners = CopyOnWriteArraySet<() -> Unit>()

    /** Palette valide en cours, ou null (WuOS absent, refusé, invalide). */
    @Volatile var state: WuLookState? = null
        private set

    /** Provider WuOS authentique trouvé à la dernière lecture. */
    @Volatile var installed: Boolean = false
        private set

    @Volatile private var observing = false

    private val observer = object : ContentObserver(main) {
        override fun onChange(selfChange: Boolean) {
            appContext?.let { refresh(it) }
        }
    }
    @Volatile private var appContext: Context? = null

    /** Thread UI. */
    fun addListener(l: () -> Unit) { listeners.add(l) }
    fun removeListener(l: () -> Unit) { listeners.remove(l) }

    /**
     * Provider `app.wuos.look` servi par `app.wuos` ? Toute autre réponse
     * (absent, autre paquet, erreur) = WuOS absent.
     */
    fun trustedProvider(context: Context): Boolean {
        val info: ProviderInfo? = try {
            val pm = context.packageManager
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                pm.resolveContentProvider(AUTHORITY, PackageManager.ComponentInfoFlags.of(0))
            } else {
                @Suppress("DEPRECATION")
                pm.resolveContentProvider(AUTHORITY, 0)
            }
        } catch (e: RuntimeException) {
            null
        }
        return info != null && info.packageName == PACKAGE
    }

    /** Relit le thème (démarrage, `onResume`, `notifyChange` de WuOS). */
    fun refresh(context: Context) {
        val app = context.applicationContext
        appContext = app
        io.execute {
            val trusted = trustedProvider(app)
            val next = if (trusted) read(app, state) else null
            if (!trusted) clearFonts(app)
            if (trusted) observe(app)
            remember(app, next?.palette)
            main.post {
                val changed = installed != trusted || !sameLook(state, next)
                installed = trusted
                state = next
                if (changed) for (l in listeners) l()
            }
        }
    }

    // ── Dernière palette connue (démarrage à froid) ──────────────────────

    /**
     * Thread UI, au lancement : reprend la dernière palette valide pour que
     * le premier écran ne s'affiche pas aux couleurs Nyx le temps de la
     * lecture. Provisoire : [refresh] la confirme ou l'efface (polices
     * rechargées à ce moment-là).
     */
    fun restore(context: Context) {
        if (state != null) return
        val json = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_LAST, null) ?: return
        val p = try {
            val o = JSONObject(json)
            val colors = o.getJSONArray("colors")
            // 13 couleurs (avant bg2) ou 14 (avec bg2).
            if (colors.length() != COLOR_COLUMNS.size && colors.length() != COLOR_COLUMNS.size + 1) return
            val c = IntArray(colors.length()) { colors.getInt(it) }
            WuPalette(
                theme = o.optString("theme"),
                light = o.optBoolean("light"),
                bg = c[0], elev1 = c[1], elev2 = c[2], elev3 = c[3], surface = c[4], text = c[5],
                text2 = c[6], muted = c[7], accent = c[8], accent2 = c[9], onAccent = c[10],
                danger = c[11], line = c[12],
                font = o.optString("font"),
                digits = o.optString("digits"),
                bg2 = c.getOrElse(COLOR_COLUMNS.size) { c[0] },
            )
        } catch (e: JSONException) {
            return
        }
        state = WuLookState(p, null, null)
        installed = true
    }

    private fun remember(app: Context, p: WuPalette?) {
        val prefs = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (p == null) {
            prefs.edit().remove(KEY_LAST).apply()
            return
        }
        val o = JSONObject()
            .put("theme", p.theme)
            .put("light", p.light)
            .put("colors", JSONArray().apply { for (c in p.colors()) put(c) })
            .put("font", p.font)
            .put("digits", p.digits)
        prefs.edit().putString(KEY_LAST, o.toString()).apply()
    }

    /** ContentObserver au niveau de l'application : un seul, jamais en double. */
    private fun observe(app: Context) {
        if (observing) return
        try {
            app.contentResolver.registerContentObserver(LOOK_URI, false, observer)
            observing = true
        } catch (e: SecurityException) {
            Log.w(TAG, "Observation refusée", e)
        }
    }

    private fun sameLook(a: WuLookState?, b: WuLookState?): Boolean =
        a?.palette == b?.palette && a?.textFont?.file == b?.textFont?.file &&
            a?.digitsFont?.file == b?.digitsFont?.file &&
            a?.textFont?.typeface === b?.textFont?.typeface && a?.digitsFont?.typeface === b?.digitsFont?.typeface

    // ── Lecture (fil d'arrière-plan) ─────────────────────────────────────

    private fun read(app: Context, previous: WuLookState?): WuLookState? {
        val palette = try {
            app.contentResolver.query(LOOK_URI, null, null, null, null)?.use { parse(it) }
        } catch (e: RuntimeException) {
            // SecurityException (hors famille), IllegalArgument, provider mort…
            Log.w(TAG, "Lecture du thème WuOS impossible", e)
            null
        } ?: return null
        // Mêmes noms de polices : fichiers déjà en cache réutilisés.
        val prevText = previous?.takeIf { it.palette.font == palette.font }?.textFont
        val prevDigits = previous?.takeIf { it.palette.digits == palette.digits }?.digitsFont
        val text = prevText ?: loadFont(app, FONT_TEXT_URI, "font-text", palette.font)
        val digits = prevDigits ?: loadFont(app, FONT_DIGITS_URI, "font-digits", palette.digits)
        return WuLookState(palette, text, digits)
    }

    /** Ligne unique ; `version` = 1 et toutes les couleurs, sinon null. */
    private fun parse(c: Cursor): WuPalette? {
        if (!c.moveToFirst()) return null
        val vi = c.getColumnIndex("version")
        if (vi < 0 || c.isNull(vi) || c.getInt(vi) != 1) return null
        val colors = IntArray(COLOR_COLUMNS.size)
        for ((i, name) in COLOR_COLUMNS.withIndex()) {
            val ci = c.getColumnIndex(name)
            if (ci < 0 || c.isNull(ci)) return null
            colors[i] = c.getLong(ci).toInt()
        }
        // Colonne facultative (contrat v1, évolution compatible) : fond uni sinon.
        val bi = c.getColumnIndex("bg2")
        val bg2 = if (bi < 0 || c.isNull(bi)) colors[0] else c.getLong(bi).toInt()
        val li = c.getColumnIndex("light")
        val light = li >= 0 && !c.isNull(li) && c.getInt(li) == 1
        fun text(name: String): String {
            val i = c.getColumnIndex(name)
            return if (i < 0 || c.isNull(i)) "" else c.getString(i).orEmpty().take(128)
        }
        return WuPalette(
            theme = text("theme"),
            light = light,
            bg = colors[0], elev1 = colors[1], elev2 = colors[2], elev3 = colors[3],
            surface = colors[4], text = colors[5], text2 = colors[6], muted = colors[7],
            accent = colors[8], accent2 = colors[9], onAccent = colors[10], danger = colors[11],
            line = colors[12],
            font = text("font"),
            digits = text("digits"),
            bg2 = bg2,
        )
    }

    /**
     * Copie la police dans `cache/wuos/<name>` (≤ 5 Mo, signature
     * TTF/OTF/TTC), puis la charge. Échec → null (police système).
     */
    private fun loadFont(app: Context, uri: Uri, name: String, declared: String): WuFont? {
        val dir = File(app.cacheDir, FONT_DIR)
        val dest = File(dir, name)
        val tmp = File(dir, "$name.tmp")
        try {
            if (!dir.isDirectory && !dir.mkdirs()) return null
            val input = app.contentResolver.openInputStream(uri) ?: return dropFont(dest)
            input.use { src ->
                FileOutputStream(tmp).use { out ->
                    val buf = ByteArray(16 * 1024)
                    var total = 0L
                    while (true) {
                        val n = src.read(buf)
                        if (n < 0) break
                        total += n
                        if (total > MAX_FONT) throw IOException("police trop volumineuse")
                        out.write(buf, 0, n)
                    }
                }
            }
            val mime = fontMime(tmp) ?: throw IOException("pas une police TTF/OTF")
            if (!tmp.renameTo(dest)) throw IOException("copie impossible")
            val typeface = Typeface.createFromFile(dest)
            return WuFont(dest, typeface, mime)
        } catch (e: Exception) {
            // IOException, SecurityException, FileNotFound (aucune police
            // déclarée), RuntimeException de Typeface (fichier refusé)…
            if (declared.isNotEmpty()) Log.w(TAG, "Police WuOS ignorée ($name)", e)
            tmp.delete()
            return dropFont(dest)
        }
    }

    private fun dropFont(dest: File): WuFont? {
        dest.delete()
        return null
    }

    private fun clearFonts(app: Context) {
        File(app.cacheDir, FONT_DIR).listFiles()?.forEach { it.delete() }
    }

    /** Signature : 0x00010000 / 'true' (TrueType), 'OTTO' (CFF), 'ttcf' (collection). */
    private fun fontMime(file: File): String? {
        val head = ByteArray(4)
        val n = file.inputStream().use { it.read(head) }
        if (n != 4) return null
        val tag = String(head, Charsets.ISO_8859_1)
        return when {
            head[0] == 0.toByte() && head[1] == 1.toByte() && head[2] == 0.toByte() && head[3] == 0.toByte() -> "font/ttf"
            tag == "true" -> "font/ttf"
            tag == "OTTO" -> "font/otf"
            tag == "ttcf" -> "font/collection"
            else -> null
        }
    }
}
