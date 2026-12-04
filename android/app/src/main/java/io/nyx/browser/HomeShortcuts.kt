package io.nyx.browser

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.Base64
import android.util.Log
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.security.GeneralSecurityException
import java.util.Locale
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/** Un raccourci de l'accueil : nom affiché, adresse http(s), couleur de la pastille. */
data class HomeShortcut(val title: String, val url: String, val color: Int)

/**
 * Raccourcis de la page Nouvel onglet (« Raccourcis », [MAX] au plus, dans
 * l'ordre choisi).
 *
 * Source : le coffre, réglage `home_shortcuts` (JSON `{v, s:[{t,u,c}]}`),
 * synchronisé entre appareils liés comme les autres réglages. Les icônes
 * ne quittent pas l'appareil : favicon reçue par la WebView en visitant le
 * site (jamais téléchargée chez un tiers), réduite à [ICON_PX] px, PNG de
 * [MAX_ICON_BYTES] octets au plus, une par raccourci.
 *
 * Copie locale `filesDir/[MIRROR]` (liste + icônes), chiffrée par la clé
 * du Keystore comme la session d'onglets ([KeyStoreWrap]) : elle sert au
 * démarrage avant l'ouverture du coffre, au widget et au provider
 * ([ShortcutsProvider]) quand Nyx n'est pas lancé. Jamais en clair.
 *
 * État tenu sur le thread UI ; lecture / écriture du fichier sur un fil
 * dédié. Les abonnés ([addListener]) sont prévenus de chaque changement,
 * ainsi que le widget et les observateurs du provider.
 */
object HomeShortcuts {
    const val MAX = 8
    private const val TAG = "NyxShortcuts"
    private const val KEY_VAULT = "home_shortcuts"
    private const val MIRROR = "shortcuts.enc"
    private const val VERSION = 1
    private const val ICON_PX = 48
    private const val MAX_ICON_BYTES = 12 * 1024
    const val MAX_TITLE = 40
    private const val MAX_URL = 2048

    /** Couleurs des pastilles (palette Nyx), choisies d'après l'hôte. */
    private val COLORS = intArrayOf(
        0xFF9D6EF7.toInt(), 0xFFFF4FA3.toInt(), 0xFF4AF2C8.toInt(), 0xFF7AA2FF.toInt(),
        0xFFC8D6FF.toInt(), 0xFFFFD6EA.toInt(), 0xFFFFB86B.toInt(),
    )

    /** Contenu complet : liste ordonnée et icônes par hôte. */
    class Snapshot(val items: List<HomeShortcut>, val icons: Map<String, ByteArray>) {
        fun icon(item: HomeShortcut): ByteArray? = iconKey(item.url)?.let { icons[it] }
    }

    enum class AddResult { ADDED, EXISTS, FULL, LOCKED, INVALID }

    private val main = Handler(Looper.getMainLooper())
    private val io: ExecutorService = Executors.newSingleThreadExecutor { r ->
        Thread(r, "nyx-shortcuts").apply { priority = Thread.MIN_PRIORITY }
    }
    private val listeners = CopyOnWriteArraySet<() -> Unit>()

    // Lus aussi par le provider (fil binder) : références immuables, remplacées d'un bloc.
    @Volatile private var items: List<HomeShortcut> = emptyList()
    @Volatile private var icons: Map<String, ByteArray> = emptyMap()
    @Volatile private var loaded = false

    private var loading = false
    private val waiting = ArrayList<() -> Unit>()

    /** Hôtes dont l'icône a déjà été examinée depuis le lancement (une fois suffit). */
    private val iconSeen = HashSet<String>()

    fun addListener(l: () -> Unit) { listeners.add(l) }

    fun removeListener(l: () -> Unit) { listeners.remove(l) }

    /** Liste en mémoire (vide tant que la copie locale n'est pas relue). Thread UI. */
    fun list(): List<HomeShortcut> = items

    /**
     * Contenu courant pour le provider et le widget : la mémoire si elle est
     * chargée, sinon la copie locale relue (appel bloquant, hors thread UI
     * de préférence).
     */
    fun snapshot(context: Context): Snapshot =
        if (loaded) Snapshot(items, icons) else readMirror(mirror(context))

    /** Relit la copie locale une fois (fil dédié), puis [then] sur le thread UI. */
    fun load(context: Context, then: () -> Unit = {}) {
        if (loaded) {
            then()
            return
        }
        waiting.add(then)
        if (loading) return
        loading = true
        val file = mirror(context)
        io.execute {
            val m = readMirror(file)
            main.post {
                if (!loaded) {
                    items = m.items
                    icons = m.icons
                    loaded = true
                }
                loading = false
                val pending = ArrayList(waiting)
                waiting.clear()
                for (w in pending) w()
                if (m.items.isNotEmpty()) notifyChanged(context)
            }
        }
    }

    /**
     * Coffre ouvert (démarrage, synchronisation reçue) : la liste du coffre
     * fait foi. Coffre sans liste mais copie locale remplie (coffre recréé) :
     * la copie y est réinscrite.
     */
    fun syncFromVault(context: Context) {
        load(context) {
            if (!VaultRepo.isOpen) return@load
            val raw = NyxVault.settingGet(KEY_VAULT)
            if (raw == null) {
                if (items.isNotEmpty()) NyxVault.settingSet(KEY_VAULT, encodeList(items).toString())
                return@load
            }
            val fromVault = decodeList(raw)
            if (fromVault == items) return@load
            items = fromVault
            pruneIcons()
            persist(context)
            notifyChanged(context)
        }
    }

    // ── Modifications (coffre ouvert) ────────────────────────────────────

    fun add(context: Context, url: String, title: String): AddResult {
        val clean = cleanUrl(url) ?: return AddResult.INVALID
        if (!VaultRepo.isOpen) return AddResult.LOCKED
        if (items.any { sameUrl(it.url, clean) }) return AddResult.EXISTS
        if (items.size >= MAX) return AddResult.FULL
        val host = Uri.parse(clean).host.orEmpty().removePrefix("www.")
        val name = title.trim().ifEmpty { host.replaceFirstChar { it.titlecase(Locale.FRENCH) } }.take(MAX_TITLE)
        val color = COLORS[Math.floorMod(host.hashCode(), COLORS.size)]
        return if (commit(context, items + HomeShortcut(name, clean, color))) AddResult.ADDED else AddResult.LOCKED
    }

    fun contains(url: String): Boolean = items.any { sameUrl(it.url, url) }

    fun rename(context: Context, index: Int, title: String): Boolean {
        val old = items.getOrNull(index) ?: return false
        val name = title.trim().take(MAX_TITLE).ifEmpty { return false }
        return commit(context, items.toMutableList().also { it[index] = old.copy(title = name) })
    }

    fun move(context: Context, from: Int, to: Int): Boolean {
        if (from !in items.indices || to !in items.indices || from == to) return false
        val next = items.toMutableList()
        next.add(to, next.removeAt(from))
        return commit(context, next)
    }

    fun remove(context: Context, index: Int): Boolean {
        if (index !in items.indices) return false
        return commit(context, items.toMutableList().also { it.removeAt(index) })
    }

    private fun commit(context: Context, next: List<HomeShortcut>): Boolean {
        if (!VaultRepo.isOpen) return false
        if (!NyxVault.settingSet(KEY_VAULT, encodeList(next).toString())) return false
        items = next
        loaded = true
        pruneIcons()
        persist(context)
        notifyChanged(context)
        return true
    }

    // ── Icônes ───────────────────────────────────────────────────────────

    /**
     * Favicon reçue par un onglet normal (jamais privé) : gardée seulement si
     * la page est celle d'un raccourci, une fois par hôte et par lancement.
     */
    fun onIcon(context: Context, pageUrl: String, icon: Bitmap?) {
        if (icon == null || !loaded || icon.isRecycled || icon.width <= 0 || icon.height <= 0) return
        val key = iconKey(pageUrl) ?: return
        if (items.none { iconKey(it.url) == key } || !iconSeen.add(key)) return
        val bytes = try {
            val scaled = Bitmap.createScaledBitmap(icon, ICON_PX, ICON_PX, true)
            val out = java.io.ByteArrayOutputStream()
            scaled.compress(Bitmap.CompressFormat.PNG, 100, out)
            if (scaled !== icon) scaled.recycle()
            out.toByteArray()
        } catch (e: RuntimeException) {
            Log.w(TAG, "Icône illisible", e)
            return
        }
        if (bytes.size > MAX_ICON_BYTES || icons[key]?.contentEquals(bytes) == true) return
        icons = icons + (key to bytes)
        persist(context)
        notifyChanged(context)
    }

    /** `data:` de l'icône (la page n'accepte que `img-src data:`), `""` sinon. */
    fun iconDataUri(snapshot: Snapshot, item: HomeShortcut): String {
        val bytes = snapshot.icon(item) ?: return ""
        return "data:image/png;base64," + Base64.encodeToString(bytes, Base64.NO_WRAP)
    }

    private fun pruneIcons() {
        val keep = items.mapNotNull { iconKey(it.url) }.toSet()
        if (icons.keys.any { it !in keep }) icons = icons.filterKeys { it in keep }
    }

    /** Hôte sans `www.`, en minuscules : une icône par site. */
    fun iconKey(url: String): String? {
        val host = try {
            Uri.parse(url).host
        } catch (e: RuntimeException) {
            null
        } ?: return null
        return host.lowercase(Locale.ROOT).removePrefix("www.").ifEmpty { null }
    }

    // ── Avis de changement ───────────────────────────────────────────────

    private fun notifyChanged(context: Context) {
        for (l in listeners) l()
        val app = context.applicationContext
        try {
            app.contentResolver.notifyChange(ShortcutsProvider.SHORTCUTS_URI, null)
        } catch (e: RuntimeException) {
            Log.w(TAG, "Avis au provider impossible", e)
        }
        SearchWidget.refresh(app)
    }

    // ── Validation et format ─────────────────────────────────────────────

    /** Adresse http(s) seulement, bornée ; `null` sinon. */
    fun cleanUrl(url: String): String? {
        val u = url.trim()
        if (u.isEmpty() || u.length > MAX_URL) return null
        val uri = Uri.parse(u)
        val scheme = uri.scheme?.lowercase(Locale.ROOT)
        if ((scheme != "http" && scheme != "https") || uri.host.isNullOrEmpty()) return null
        return u
    }

    private fun sameUrl(a: String, b: String): Boolean = a.trimEnd('/') == b.trimEnd('/')

    private fun encodeList(list: List<HomeShortcut>): JSONObject {
        val arr = JSONArray()
        for (s in list) arr.put(JSONObject().put("t", s.title).put("u", s.url).put("c", s.color))
        return JSONObject().put("v", VERSION).put("s", arr)
    }

    /** Liste relue et revalidée entrée par entrée (coffre d'un autre appareil, fichier abîmé). */
    private fun decodeList(json: String): List<HomeShortcut> = try {
        val arr = JSONObject(json).optJSONArray("s") ?: JSONArray()
        val out = ArrayList<HomeShortcut>()
        for (i in 0 until arr.length()) {
            if (out.size >= MAX) break
            val o = arr.optJSONObject(i) ?: continue
            val url = cleanUrl(o.optString("u")) ?: continue
            if (out.any { sameUrl(it.url, url) }) continue
            val title = o.optString("t").trim().take(MAX_TITLE).ifEmpty { Uri.parse(url).host.orEmpty() }
            val color = o.optInt("c", COLORS[0]) or 0xFF000000.toInt()
            out.add(HomeShortcut(title, url, color))
        }
        out
    } catch (e: JSONException) {
        Log.w(TAG, "Raccourcis illisibles", e)
        emptyList()
    }

    // ── Copie locale chiffrée ────────────────────────────────────────────

    private fun mirror(context: Context): File = File(context.applicationContext.filesDir, MIRROR)

    private fun persist(context: Context) {
        val json = encodeList(items)
        val iconsJson = JSONObject()
        for ((k, v) in icons) iconsJson.put(k, Base64.encodeToString(v, Base64.NO_WRAP))
        json.put("i", iconsJson)
        val text = json.toString()
        val target = mirror(context)
        io.execute { write(target, text) }
    }

    private fun write(target: File, json: String) {
        val tmp = File(target.path + ".tmp")
        try {
            val blob = KeyStoreWrap.wrap(json.toByteArray(Charsets.UTF_8))
            FileOutputStream(tmp).use { out ->
                out.write(blob)
                out.fd.sync()
            }
            if (!tmp.renameTo(target)) throw IOException("renommage impossible")
        } catch (e: IOException) {
            Log.w(TAG, "Raccourcis non enregistrés", e)
            tmp.delete()
        } catch (e: GeneralSecurityException) {
            // Keystore indisponible : jamais en clair.
            Log.w(TAG, "Raccourcis non chiffrables", e)
            tmp.delete()
        } catch (e: RuntimeException) {
            Log.w(TAG, "Raccourcis non enregistrés", e)
            tmp.delete()
        }
    }

    /** Fil quelconque : copie locale, vide si absente ou illisible. */
    private fun readMirror(file: File): Snapshot {
        if (!file.isFile) return Snapshot(emptyList(), emptyMap())
        return try {
            val json = String(KeyStoreWrap.unwrap(file.readBytes()), Charsets.UTF_8)
            val list = decodeList(json)
            val keep = list.mapNotNull { iconKey(it.url) }.toSet()
            val map = HashMap<String, ByteArray>()
            val obj = JSONObject(json).optJSONObject("i")
            if (obj != null) {
                for (k in obj.keys()) {
                    if (k !in keep) continue
                    val bytes = try {
                        Base64.decode(obj.optString(k), Base64.NO_WRAP)
                    } catch (e: IllegalArgumentException) {
                        continue
                    }
                    if (bytes.size in 1..MAX_ICON_BYTES) map[k] = bytes
                }
            }
            Snapshot(list, map)
        } catch (e: IOException) {
            Log.w(TAG, "Raccourcis illisibles", e)
            Snapshot(emptyList(), emptyMap())
        } catch (e: GeneralSecurityException) {
            Log.w(TAG, "Raccourcis indéchiffrables", e)
            Snapshot(emptyList(), emptyMap())
        } catch (e: JSONException) {
            Log.w(TAG, "Raccourcis illisibles", e)
            Snapshot(emptyList(), emptyMap())
        } catch (e: RuntimeException) {
            Log.w(TAG, "Raccourcis illisibles", e)
            Snapshot(emptyList(), emptyMap())
        }
    }
}
