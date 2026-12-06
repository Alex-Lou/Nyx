package io.nyx.browser

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Log
import android.view.View
import androidx.appcompat.app.AppCompatActivity
import org.json.JSONException
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.lang.ref.WeakReference
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * Mises à jour intégrées (sans magasin d'applications).
 *
 * Confiance : [NyxUpdate] (Rust) vérifie la signature Ed25519 du manifeste
 * avec la clé compilée, refuse toute version non strictement plus récente
 * et toute URL hors des Releases publiques, puis l'empreinte SHA-256 de
 * l'APK. En plus, ici : le certificat de signature de l'APK téléchargé doit
 * être EXACTEMENT celui de l'app installée, et son versionCode celui du
 * manifeste. Installation par session [PackageInstaller] (Android demande
 * toujours la confirmation de l'utilisateur).
 *
 * Vérification au démarrage / retour dans l'app (lancement, puis ≥ 15 min, réglage actif,
 * réseau disponible), hors du thread UI. Sans clé publique compilée :
 * aucun appel réseau.
 *
 * Secours WuOS (contrat §3) : ce programme reste la voie principale, car
 * lui seul vérifie manifeste signé, SHA-256 et certificat avant
 * d'installer. L'intent `app.wuos.action.UPDATE_APP` n'est proposé que
 * lorsque Nyx ne peut pas s'installer lui-même (« Installer des applis
 * inconnues » refusé pour Nyx) et que le lanceur WuOS authentique est
 * présent ([WuLook.trustedProvider]) ; Android garantit de toute façon
 * qu'une mise à jour porte le même certificat que l'app installée.
 */
object UpdateChecker {
    private const val TAG = "NyxUpdate"
    private const val MANIFEST_URL = "https://alex-lou.github.io/nyx-releases/latest.json"
    private const val SIGNATURE_URL = "https://alex-lou.github.io/nyx-releases/latest.json.sig"
    /** Doublé côté Rust : seul préfixe d'APK admis. */
    private const val RELEASE_PREFIX = "https://github.com/Alex-Lou/nyx-releases/releases/download/"
    private const val MAX_MANIFEST = 16 * 1024
    private const val MAX_SIGNATURE = 1024
    private const val MAX_APK = 300L * 1024 * 1024
    /** Retour dans l'app : au plus une vérification toutes les 15 min. Le lancement vérifie toujours. */
    private const val INTERVAL_MS = 15L * 60 * 1000
    private const val CONNECT_TIMEOUT_MS = 15_000
    private const val READ_TIMEOUT_MS = 30_000

    private const val PREFS = "nyx_update"
    private const val KEY_AUTO = "auto"
    private const val KEY_LAST = "last_check"
    /** Version à reprendre après l'autorisation « sources inconnues ». */
    private const val KEY_RESUME = "resume"
    /** Version dont l'installation a été lancée (bilan au prochain démarrage). */
    private const val KEY_INSTALLING = "installing"
    /** Délai avant de considérer une installation comme abandonnée. */
    private const val INSTALL_GRACE_MS = 20_000L
    private const val UPDATE_DIR = "update"

    const val ACTION_STATUS = "io.nyx.browser.UPDATE_STATUS"
    private const val ACTION_WUOS_UPDATE = "app.wuos.action.UPDATE_APP"

    /** Mise à jour annoncée par un manifeste vérifié. */
    data class Release(
        val version: String,
        val versionCode: Long,
        val notes: String,
        val url: String,
        val sha256: String,
        val size: Long,
    )

    sealed class State {
        object Idle : State()
        object Checking : State()
        data class Available(val release: Release) : State()
        data class Downloading(val release: Release, val percent: Int) : State()
        data class Installing(val release: Release) : State()
        data class Failed(val release: Release, val message: String) : State()
    }

    private val io: ExecutorService = Executors.newSingleThreadExecutor { r -> Thread(r, "nyx-update") }
    private val main = Handler(Looper.getMainLooper())
    private val listeners = CopyOnWriteArraySet<() -> Unit>()

    /** État courant (lu et modifié sur le thread UI). */
    var state: State = State.Idle
        private set

    /** Proposition déjà faite pour cette version pendant cette session (« Plus tard »). */
    private var bannerShownFor = ""

    /** Première vérification de ce processus faite ? (lancement de Nyx) */
    private var checkedThisLaunch = false

    /** Version proposée (disponible, ou échec à réessayer), sinon null. */
    val pending: Release?
        get() = when (val s = state) {
            is State.Available -> s.release
            is State.Failed -> s.release
            else -> null
        }

    fun addListener(l: () -> Unit) { listeners.add(l) }
    fun removeListener(l: () -> Unit) { listeners.remove(l) }

    private fun setState(s: State) {
        state = s
        for (l in listeners) l()
    }

    // ── Réglages (préférences locales, jamais synchronisées) ─────────────

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** Clé publique compilée dans cette version ? */
    fun enabled(): Boolean = NyxUpdate.safeEnabled()

    fun autoCheck(context: Context): Boolean = prefs(context).getBoolean(KEY_AUTO, true)

    fun setAutoCheck(context: Context, on: Boolean) {
        prefs(context).edit().putBoolean(KEY_AUTO, on).apply()
    }

    /** Dernière vérification réussie (ms depuis l'epoch, 0 = jamais). */
    fun lastCheck(context: Context): Long = prefs(context).getLong(KEY_LAST, 0L)

    /** versionName de l'app installée (« 0.3.2 »). */
    @Suppress("DEPRECATION")
    fun currentVersion(context: Context): String = try {
        context.packageManager.getPackageInfo(context.packageName, 0).versionName ?: ""
    } catch (e: PackageManager.NameNotFoundException) {
        ""
    }

    private fun online(context: Context): Boolean {
        val cm = context.applicationContext.getSystemService(ConnectivityManager::class.java) ?: return false
        val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return false
        return caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
    }

    // ── Cycle de vie (MainActivity) ──────────────────────────────────────

    /** Démarrage / retour dans l'app. [anchor] : vue du bandeau. */
    fun onResume(activity: Activity, anchor: View) {
        if (!enabled()) return
        val s = state
        reportInstall(activity, s)
        if (s is State.Idle || s is State.Available) cleanDownloads(activity)

        // Retour des réglages « Installer des applis inconnues ».
        val resume = prefs(activity).getString(KEY_RESUME, null)
        if (resume != null && activity.packageManager.canRequestPackageInstalls()) {
            prefs(activity).edit().remove(KEY_RESUME).apply()
            when {
                s is State.Available && s.release.version == resume -> startUpdate(activity)
                s is State.Failed && s.release.version == resume -> startUpdate(activity)
                s is State.Idle -> checkNow(activity, manual = false, install = true)
            }
            return
        }

        // Horloge revenue en arrière (écart négatif) : vérification due.
        val elapsed = System.currentTimeMillis() - lastCheck(activity)
        val due = !checkedThisLaunch || elapsed < 0 || elapsed >= INTERVAL_MS
        if (s is State.Idle && autoCheck(activity) && due && online(activity)) {
            checkedThisLaunch = true
            checkNow(activity, manual = false, anchor = anchor)
        } else if (s is State.Available) {
            showBanner(activity, anchor, s.release)
        }
    }

    /**
     * Bilan d'une installation lancée avant (Android remplace l'app puis la
     * relance, ou l'utilisateur a fermé la fenêtre d'Android / de Play
     * Protect sans valider) : « Nyx est à jour » ou « pas installée ».
     * Tant que l'installateur est ouvert (état Installing), rien.
     */
    private fun reportInstall(activity: Activity, s: State) {
        if (s is State.Installing) {
            // Retour dans Nyx alors que l'installation n'a rien donné : la
            // fenêtre d'Android (ou de Play Protect) a été fermée sans
            // valider. Si l'installation est en cours, Android remplace Nyx
            // avant la fin du délai ; sinon on repasse en « Réessayer ».
            val release = s.release
            val app = activity.applicationContext
            main.postDelayed({
                if ((state as? State.Installing)?.release == release) {
                    prefs(app).edit().remove(KEY_INSTALLING).apply()
                    setState(State.Failed(release, app.getString(R.string.update_cancelled)))
                }
            }, INSTALL_GRACE_MS)
            return
        }
        if (s is State.Downloading) return
        val wanted = prefs(activity).getString(KEY_INSTALLING, null) ?: return
        prefs(activity).edit().remove(KEY_INSTALLING).apply()
        val now = currentVersion(activity)
        if (normalize(now) == normalize(wanted)) {
            NyxToast.show(activity, activity.getString(R.string.update_done, now))
        } else {
            NyxToast.show(activity, activity.getString(R.string.update_not_installed, wanted), long = true)
        }
    }

    private fun normalize(v: String): String = v.trim().removePrefix("v").removePrefix("V")

    // ── Vérification ─────────────────────────────────────────────────────

    /**
     * Lit et vérifie le manifeste. [manual] : résultat annoncé même si à
     * jour ; [install] : enchaîne sur la mise à jour si disponible.
     */
    fun checkNow(activity: Activity, manual: Boolean, install: Boolean = false, anchor: View? = null) {
        if (!enabled() || state is State.Checking || state is State.Downloading || state is State.Installing) return
        val app = activity.applicationContext
        val current = currentVersion(app)
        setState(State.Checking)
        io.execute {
            // Toute exception reste dans ce fil (jamais de plantage de l'app).
            val result: Result<Release?> = try {
                Result.success(fetchManifest(current))
            } catch (e: IOException) {
                Result.failure(e)
            } catch (e: JSONException) {
                Result.failure(IOException("réponse illisible", e))
            } catch (e: RuntimeException) {
                Result.failure(IOException(e.message ?: "erreur inattendue", e))
            }
            main.post {
                result.onSuccess { release ->
                    prefs(app).edit().putLong(KEY_LAST, System.currentTimeMillis()).apply()
                    NyxLog.i(NyxLog.MISES_A_JOUR, if (release == null) "Vérification : à jour ($current)" else "Vérification : ${release.version} disponible")
                    if (release == null) {
                        setState(State.Idle)
                        if (manual) toast(app, app.getString(R.string.update_up_to_date, current))
                    } else {
                        setState(State.Available(release))
                        if (install && !activity.isFinishing) startUpdate(activity)
                        else if (anchor != null) showBanner(activity, anchor, release)
                        else if (manual) toast(app, app.getString(R.string.update_available, release.version))
                    }
                }.onFailure { e ->
                    setState(State.Idle)
                    Log.w(TAG, "Vérification impossible", e)
                    NyxLog.w(NyxLog.MISES_A_JOUR, "Vérification impossible : ${e.message ?: e.javaClass.simpleName}")
                    if (manual) {
                        failNotice(activity, R.string.msg_update_check_title, R.string.msg_update_check_text, e.message ?: e.javaClass.simpleName)
                    }
                }
            }
        }
    }

    /** Fil d'arrière-plan. `null` = à jour. */
    private fun fetchManifest(current: String): Release? {
        val manifest = httpGet(MANIFEST_URL, MAX_MANIFEST)
        val sig = String(httpGet(SIGNATURE_URL, MAX_SIGNATURE), Charsets.US_ASCII)
        val json = JSONObject(NyxUpdate.verify(manifest, sig, current) ?: throw IOException("vérification impossible"))
        if (!json.optBoolean("ok", false)) {
            val error = json.optString("error", "manifeste refusé")
            Log.w(TAG, "Mise à jour refusée : $error")
            throw IOException(error)
        }
        if (!json.optBoolean("newer", false)) return null
        val m = json.getJSONObject("manifest")
        val android = m.getJSONObject("android")
        val release = Release(
            version = m.getString("version"),
            versionCode = m.getLong("version_code"),
            notes = m.optString("notes", ""),
            url = android.getString("url"),
            sha256 = android.getString("sha256"),
            size = android.getLong("size"),
        )
        if (!release.url.startsWith(RELEASE_PREFIX) || release.size <= 0 || release.size > MAX_APK) {
            throw IOException("manifeste refusé")
        }
        return release
    }

    private fun open(url: String): HttpURLConnection {
        val conn = URL(url).openConnection() as HttpURLConnection
        conn.connectTimeout = CONNECT_TIMEOUT_MS
        conn.readTimeout = READ_TIMEOUT_MS
        conn.instanceFollowRedirects = true
        conn.useCaches = false
        conn.setRequestProperty("User-Agent", "Nyx-Updater")
        conn.setRequestProperty("Accept-Encoding", "identity")
        val code = conn.responseCode
        // HttpURLConnection ne suit jamais une redirection https → http.
        if (code != HttpURLConnection.HTTP_OK || conn.url.protocol != "https") {
            conn.disconnect()
            throw IOException("réponse HTTP $code")
        }
        return conn
    }

    /** GET plafonné à [max] octets (au-delà : erreur). */
    private fun httpGet(url: String, max: Int): ByteArray {
        val conn = open(url)
        val out = ByteArrayOutputStream()
        try {
            if (conn.contentLengthLong > max) throw IOException("réponse trop volumineuse")
            conn.inputStream.use { input ->
                val buf = ByteArray(8192)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    if (out.size() + n > max) throw IOException("réponse trop volumineuse")
                    out.write(buf, 0, n)
                }
            }
        } finally {
            conn.disconnect()
        }
        return out.toByteArray()
    }

    // ── Bandeau ──────────────────────────────────────────────────────────

    /**
     * Proposition bien visible (fenêtre au centre) : version, nouveautés,
     * « Mettre à jour » / « Plus tard ». Une fois par version et par session.
     */
    @Suppress("UNUSED_PARAMETER") // ancre gardée : appelants inchangés
    private fun showBanner(activity: Activity, anchor: View, release: Release) {
        if (bannerShownFor == release.version || activity.isFinishing || activity.isDestroyed) return
        bannerShownFor = release.version
        val notes = release.notes.lineSequence()
            .map { it.trim() }
            .filter { it.isNotEmpty() && !it.startsWith("Façonné") && !it.startsWith("Co-Authored") && !it.startsWith("Claude-Session") }
            .joinToString("\n")
            .removePrefix("release: ")
            .take(400)
        val message = if (notes.isEmpty()) activity.getString(R.string.update_dialog_message, currentVersion(activity))
        else activity.getString(R.string.update_dialog_message_notes, currentVersion(activity), notes)
        // Bulle Nyx (même design que les autres messages), sinon dialogue thémé.
        if (activity is AppCompatActivity) {
            NyxMessage.show(
                activity,
                title = activity.getString(R.string.update_dialog_title, release.version),
                text = message,
                primary = activity.getString(R.string.update_install),
                onPrimary = { startUpdate(activity) },
                secondary = activity.getString(R.string.update_later),
            )
            return
        }
        NyxTheme.dialog(activity)
            .setTitle(activity.getString(R.string.update_dialog_title, release.version))
            .setMessage(message)
            .setPositiveButton(R.string.update_install) { _, _ -> startUpdate(activity) }
            .setNegativeButton(R.string.update_later, null)
            .show()
    }

    // ── Téléchargement, vérifications, installation ──────────────────────

    /** « Mettre à jour » : autorisation, téléchargement, vérifications, installation. */
    fun startUpdate(activity: Activity) {
        val release = when (val s = state) {
            is State.Available -> s.release
            is State.Failed -> s.release
            else -> return
        }
        if (!activity.packageManager.canRequestPackageInstalls()) {
            askInstallPermission(activity, release)
            return
        }
        val app = activity.applicationContext
        setState(State.Downloading(release, 0))
        toast(app, app.getString(R.string.update_downloading, release.version, 0))
        // Écran d'origine, sans le retenir pendant le téléchargement.
        val screen = WeakReference(activity)
        io.execute {
            val error = try {
                val apk = download(app, release)
                verifyApk(app, apk, release)
                NyxLog.i(NyxLog.MISES_A_JOUR, "Nyx ${release.version} téléchargé et vérifié (${apk.length()} octets) : installation")
                prefs(app).edit().putString(KEY_INSTALLING, release.version).apply()
                main.post { setState(State.Installing(release)) }
                install(app, apk, release)
                null
            } catch (e: IOException) {
                Log.w(TAG, "Mise à jour impossible", e)
                cleanDownloads(app)
                e.message ?: "erreur inconnue"
            } catch (e: RuntimeException) {
                // SecurityException (installation refusée), réponse inattendue…
                Log.w(TAG, "Installation refusée", e)
                cleanDownloads(app)
                e.message ?: "installation refusée"
            }
            if (error != null) {
                NyxLog.e(NyxLog.MISES_A_JOUR, "Mise à jour vers ${release.version} en échec : $error")
                main.post {
                    setState(State.Failed(release, error))
                    failNotice(screen.get(), R.string.msg_update_failed_title, R.string.msg_update_failed_text, error, app)
                }
            }
        }
    }

    private fun askInstallPermission(activity: Activity, release: Release) {
        val openSettings = {
            prefs(activity).edit().putString(KEY_RESUME, release.version).apply()
            try {
                activity.startActivity(
                    Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}")),
                )
            } catch (e: android.content.ActivityNotFoundException) {
                prefs(activity).edit().remove(KEY_RESUME).apply()
                failNotice(activity, R.string.msg_update_failed_title, R.string.msg_update_failed_text, e.message ?: e.javaClass.simpleName)
            }
        }
        if (activity is AppCompatActivity) {
            val viaWuos = WuLook.trustedProvider(activity)
            NyxMessage.show(
                activity,
                title = activity.getString(R.string.update_permission_title),
                text = activity.getString(R.string.update_permission_message),
                primary = activity.getString(R.string.update_permission_open),
                onPrimary = { openSettings() },
                secondary = activity.getString(if (viaWuos) R.string.update_via_wuos else R.string.cancel),
                onSecondary = { if (viaWuos) updateViaWuos(activity) },
            )
            return
        }
        NyxTheme.dialog(activity)
            .setTitle(R.string.update_permission_title)
            .setMessage(R.string.update_permission_message)
            .setPositiveButton(R.string.update_permission_open) { _, _ ->
                prefs(activity).edit().putString(KEY_RESUME, release.version).apply()
                try {
                    activity.startActivity(
                        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}")),
                    )
                } catch (e: android.content.ActivityNotFoundException) {
                    prefs(activity).edit().remove(KEY_RESUME).apply()
                    failNotice(activity, R.string.msg_update_failed_title, R.string.msg_update_failed_text, e.message ?: e.javaClass.simpleName)
                }
            }
            .setNegativeButton(R.string.cancel, null)
            .apply {
                if (WuLook.trustedProvider(activity)) {
                    setNeutralButton(R.string.update_via_wuos) { _, _ -> updateViaWuos(activity) }
                }
            }
            .show()
    }

    /** Secours : WuOS télécharge `Nyx.apk` et demande « Mettre à jour ? ». */
    private fun updateViaWuos(activity: Activity) {
        val intent = Intent(ACTION_WUOS_UPDATE)
            .setPackage(WuLook.PACKAGE)
            .putExtra("package", activity.packageName)
        try {
            activity.startActivity(intent)
        } catch (e: android.content.ActivityNotFoundException) {
            toast(activity, activity.getString(R.string.update_wuos_missing))
        } catch (e: SecurityException) {
            toast(activity, activity.getString(R.string.update_wuos_missing))
        }
    }

    private fun downloadDir(context: Context) = File(context.cacheDir, UPDATE_DIR)

    /** Supprime les APK téléchargés (jamais pendant une installation). */
    private fun cleanDownloads(context: Context) {
        downloadDir(context).listFiles()?.forEach { it.delete() }
    }

    /** Fil d'arrière-plan : téléchargement en flux, taille bornée. */
    private fun download(context: Context, release: Release): File {
        val dir = downloadDir(context)
        if (!dir.isDirectory && !dir.mkdirs()) throw IOException("cache indisponible")
        val apk = File(dir, "Nyx-${release.versionCode}.apk")
        val conn = open(release.url)
        try {
            val length = conn.contentLengthLong
            if (length >= 0 && length != release.size) throw IOException("taille inattendue")
            var received = 0L
            var shown = 0
            conn.inputStream.use { input ->
                FileOutputStream(apk).use { out ->
                    val buf = ByteArray(64 * 1024)
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        received += n
                        if (received > release.size) throw IOException("fichier plus gros qu'annoncé")
                        out.write(buf, 0, n)
                        val pct = (received * 100 / release.size).toInt()
                        if (pct != shown) {
                            shown = pct
                            main.post { if (state is State.Downloading) setState(State.Downloading(release, pct)) }
                        }
                    }
                    out.fd.sync()
                }
            }
        } catch (e: IOException) {
            apk.delete()
            throw e
        } finally {
            conn.disconnect()
        }
        return apk
    }

    /**
     * Empreinte (Rust) + certificat de signature identique à l'app installée
     * + même paquet + versionCode du manifeste, strictement supérieur.
     */
    private fun verifyApk(context: Context, apk: File, release: Release) {
        if (!NyxUpdate.verifyFile(apk.absolutePath, release.sha256, release.size)) {
            throw IOException(context.getString(R.string.update_bad_hash))
        }
        val pm = context.packageManager
        val archive = archiveInfo(pm, apk.absolutePath) ?: throw IOException("APK illisible")
        val installed = installedInfo(pm, context.packageName) ?: throw IOException("app installée introuvable")
        if (archive.packageName != context.packageName) throw IOException("APK d'une autre application")
        if (versionCode(archive) != release.versionCode || versionCode(archive) <= versionCode(installed)) {
            throw IOException("numéro de version inattendu")
        }
        val expected = signerDigests(installed)
        val actual = signerDigests(archive)
        if (expected.isEmpty() || expected != actual) {
            throw IOException(context.getString(R.string.update_bad_signer))
        }
    }

    @Suppress("DEPRECATION")
    private fun versionCode(info: PackageInfo): Long =
        if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()

    @Suppress("DEPRECATION")
    private fun archiveInfo(pm: PackageManager, path: String): PackageInfo? {
        if (Build.VERSION.SDK_INT >= 28) {
            val info = pm.getPackageArchiveInfo(path, PackageManager.GET_SIGNING_CERTIFICATES)
            if (info?.signingInfo != null) return info
        }
        return pm.getPackageArchiveInfo(path, PackageManager.GET_SIGNATURES)
    }

    @Suppress("DEPRECATION")
    private fun installedInfo(pm: PackageManager, name: String): PackageInfo? = try {
        if (Build.VERSION.SDK_INT >= 28) {
            pm.getPackageInfo(name, PackageManager.GET_SIGNING_CERTIFICATES)
        } else {
            pm.getPackageInfo(name, PackageManager.GET_SIGNATURES)
        }
    } catch (e: PackageManager.NameNotFoundException) {
        null
    }

    /** SHA-256 de chaque certificat signataire (ensemble vide = inconnu). */
    @Suppress("DEPRECATION")
    private fun signerDigests(info: PackageInfo): Set<String> {
        val signatures = if (Build.VERSION.SDK_INT >= 28 && info.signingInfo != null) {
            info.signingInfo?.apkContentsSigners
        } else {
            info.signatures
        } ?: return emptySet()
        return signatures.map { sig ->
            MessageDigest.getInstance("SHA-256").digest(sig.toByteArray()).joinToString("") { "%02x".format(it) }
        }.toSet()
    }

    /**
     * Session [PackageInstaller]. Les octets écrits dans la session sont
     * re-hachés pendant la copie : seul l'APK vérifié peut être installé.
     */
    private fun install(context: Context, apk: File, release: Release) {
        val installer = context.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
        params.setAppPackageName(context.packageName)
        params.setSize(release.size)
        val id = installer.createSession(params)
        val session = installer.openSession(id)
        try {
            val digest = MessageDigest.getInstance("SHA-256")
            FileInputStream(apk).use { input: InputStream ->
                session.openWrite("nyx.apk", 0, release.size).use { out ->
                    val buf = ByteArray(64 * 1024)
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        digest.update(buf, 0, n)
                        out.write(buf, 0, n)
                    }
                    session.fsync(out)
                }
            }
            val hex = digest.digest().joinToString("") { "%02x".format(it) }
            if (!hex.equals(release.sha256, ignoreCase = true)) {
                throw IOException(context.getString(R.string.update_bad_hash))
            }
            val intent = Intent(context, UpdateReceiver::class.java).setAction(ACTION_STATUS)
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
            val pending = PendingIntent.getBroadcast(context, id, intent, flags)
            session.commit(pending.intentSender)
        } catch (e: IOException) {
            abandon(session)
            throw e
        } catch (e: RuntimeException) {
            abandon(session)
            throw IOException(e.message ?: "installation impossible", e)
        } finally {
            session.close()
        }
    }

    private fun abandon(session: PackageInstaller.Session) {
        try {
            session.abandon()
        } catch (e: RuntimeException) {
            Log.w(TAG, "Session d'installation déjà close", e)
        }
    }

    /** Résultat final de l'installateur (succès : l'app est remplacée). */
    internal fun onInstallResult(context: Context, success: Boolean, message: String) {
        main.post {
            val release = (state as? State.Installing)?.release
            cleanDownloads(context)
            if (success) NyxLog.i(NyxLog.MISES_A_JOUR, "Installation réussie") else NyxLog.e(NyxLog.MISES_A_JOUR, "Installation refusée : $message")
            if (success) {
                setState(State.Idle)
            } else if (release != null) {
                prefs(context).edit().remove(KEY_INSTALLING).apply()
                setState(State.Failed(release, message))
                failNotice(null, R.string.msg_update_failed_title, R.string.msg_update_failed_text, message, context)
            }
        }
    }

    /** Petit message de Nyx (pilule sur l'écran vivant, sinon toast du système). */
    private fun toast(context: Context, text: String) {
        NyxToast.show(context, text, long = true)
    }

    /**
     * Échec dit simplement : bulle de Nyx (détail technique replié) si
     * l'écran est là, sinon petit message sans jargon ([fallback] : contexte
     * de secours). Le détail reste dans le journal (NyxLog).
     */
    private fun failNotice(activity: Activity?, title: Int, text: Int, detail: String, fallback: Context? = null) {
        val screen = activity as? AppCompatActivity
        if (screen != null && !screen.isFinishing && !screen.isDestroyed) {
            NyxMessage.show(
                screen,
                title = screen.getString(title),
                text = screen.getString(text),
                primary = screen.getString(R.string.msg_ok),
                details = detail,
            )
            return
        }
        val context = activity ?: fallback ?: return
        toast(context.applicationContext, context.getString(title) + ". " + context.getString(text))
    }
}

/**
 * Statut de la session [PackageInstaller] (PendingIntent explicite de Nyx ;
 * receveur non exporté). Confirmation demandée par Android → on l'affiche.
 */
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != UpdateChecker.ACTION_STATUS) return
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val confirm = confirmIntent(intent)
                if (confirm == null) {
                    UpdateChecker.onInstallResult(context, false, "confirmation indisponible")
                    return
                }
                confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                try {
                    context.startActivity(confirm)
                } catch (e: RuntimeException) {
                    UpdateChecker.onInstallResult(context, false, e.message ?: "confirmation impossible")
                }
            }
            PackageInstaller.STATUS_SUCCESS -> UpdateChecker.onInstallResult(context, true, "")
            else -> {
                val message = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
                    ?: if (status == PackageInstaller.STATUS_FAILURE_ABORTED) "installation annulée" else "échec ($status)"
                UpdateChecker.onInstallResult(context, false, message)
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun confirmIntent(intent: Intent): Intent? =
        if (Build.VERSION.SDK_INT >= 33) {
            intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
        } else {
            intent.getParcelableExtra(Intent.EXTRA_INTENT)
        }
}
