package io.nyx.browser

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.wifi.WifiManager
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * Appareils liés côté Kotlin : fils d'arrière-plan, verrou multicast Wi-Fi
 * pendant la découverte mDNS, détection du Wi-Fi, et diffusion « données
 * synchronisées » aux écrans ouverts. Toute décision passe par [NyxSync]
 * (Rust). Aucun service d'arrière-plan : synchronisation à l'ouverture /
 * au retour dans l'app (sur Wi-Fi) et à la demande.
 */
object SyncRepo {
    private const val TAG = "NyxSync"
    private const val UNAVAILABLE = "Synchronisation indisponible sur cet appareil"
    /** Pas plus d'une synchronisation automatique par minute. */
    private const val AUTO_INTERVAL_MS = 60_000L

    private val io: ExecutorService = Executors.newSingleThreadExecutor { r -> Thread(r, "nyx-sync") }
    private val pairIo: ExecutorService = Executors.newSingleThreadExecutor { r -> Thread(r, "nyx-pair") }
    private val main = Handler(Looper.getMainLooper())
    private val listeners = CopyOnWriteArraySet<(Last) -> Unit>()

    @Volatile private var lastAuto = 0L
    @Volatile private var syncing = false

    data class Device(val id: String, val name: String, val addedAt: Long, val revoked: Boolean, val me: Boolean)
    data class Last(val atMs: Long, val ok: Boolean, val message: String, val changed: Boolean)

    sealed class PairResult {
        /** Saisie du code : « Le code de l'ordinateur est-il [code] ? ». */
        data class Confirm(val code: String) : PairResult()
        data class Done(val pc: String) : PairResult()
        data class Error(val message: String) : PairResult()
        /** Ordinateur introuvable / injoignable : explications + « Réessayer ». */
        data class Unreachable(val message: String) : PairResult()
    }

    private val available: Boolean get() = NyxSync.loaded && VaultRepo.isOpen

    private fun <T> background(executor: ExecutorService, work: () -> T, done: (T) -> Unit) {
        executor.execute {
            val result = work()
            main.post { done(result) }
        }
    }

    /** Écoute des synchronisations terminées (thread UI). */
    fun addListener(l: (Last) -> Unit) { listeners.add(l) }
    fun removeListener(l: (Last) -> Unit) { listeners.remove(l) }

    // ── Réseau ───────────────────────────────────────────────────────────

    /** Réseau actif = Wi-Fi (la synchronisation est réservée au réseau local). */
    fun onWifi(context: Context): Boolean {
        val cm = context.applicationContext.getSystemService(ConnectivityManager::class.java) ?: return false
        val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return false
        return caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
    }

    /** Exécute [work] avec un verrou multicast Wi-Fi (réception mDNS). */
    private fun <T> withMulticast(context: Context, work: () -> T): T {
        val wifi = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        val lock = try {
            wifi?.createMulticastLock("nyx-sync")?.apply {
                setReferenceCounted(false)
                acquire()
            }
        } catch (e: RuntimeException) {
            Log.w(TAG, "Verrou multicast indisponible", e)
            null
        }
        try {
            return work()
        } finally {
            try {
                if (lock?.isHeld == true) lock.release()
            } catch (e: RuntimeException) {
                Log.w(TAG, "Libération du verrou multicast", e)
            }
        }
    }

    // ── Synchronisation ──────────────────────────────────────────────────

    private fun parseLast(json: String?): Last? = try {
        if (json.isNullOrEmpty()) null else JSONObject(json).let {
            Last(it.optLong("at_ms"), it.optBoolean("ok"), it.optString("message"), it.optBoolean("changed"))
        }
    } catch (e: JSONException) {
        null
    }

    /**
     * Synchronisation (fil `nyx-sync`) + journal de diagnostic : lignes
     * préparées par Rust (identifiants courts, comptes, jamais un nom
     * d'appareil) ou, sans elles, le message d'état.
     */
    private fun syncLogged(): Last? {
        val json = NyxSync.syncNow()
        try {
            val o = JSONObject(json ?: "{}")
            val lines = o.optJSONArray("journal")
            if (lines != null && lines.length() > 0) {
                for (i in 0 until lines.length()) {
                    val line = lines.optString(i)
                    if (line.startsWith("Session en échec")) NyxLog.w(NyxLog.SYNCHRO, line) else NyxLog.i(NyxLog.SYNCHRO, line)
                }
            } else if (o.optBoolean("ok")) {
                NyxLog.i(NyxLog.SYNCHRO, "Synchronisation terminée")
            } else {
                NyxLog.w(NyxLog.SYNCHRO, "Synchronisation : ${o.optString("message").ifEmpty { "échec" }}")
            }
        } catch (e: JSONException) {
            NyxLog.w(NyxLog.SYNCHRO, "Synchronisation : réponse illisible")
        }
        return parseLast(json)
    }

    /** Dernière synchronisation connue (persistée dans le coffre). */
    fun lastSync(): Last? = if (available) parseLast(NyxSync.lastSync()) else null

    /** « Synchroniser maintenant ». `done` sur le thread UI. */
    fun syncNow(context: Context, done: (Last) -> Unit) {
        if (!available) return done(Last(System.currentTimeMillis(), false, UNAVAILABLE, false))
        val app = context.applicationContext
        syncing = true
        background(io, {
            val last = withMulticast(app) { syncLogged() }
            last ?: Last(System.currentTimeMillis(), false, "Synchronisation impossible", false)
        }) { last ->
            syncing = false
            for (l in listeners) l(last)
            done(last)
        }
    }

    /**
     * Synchronisation automatique (ouverture / retour dans l'app) : sur
     * Wi-Fi seulement, s'il existe au moins un appareil lié, au plus une
     * fois par minute. Silencieuse.
     */
    fun autoSync(context: Context) {
        if (!available || syncing || !onWifi(context)) return
        val now = SystemClock.elapsedRealtime()
        if (lastAuto != 0L && now - lastAuto < AUTO_INTERVAL_MS) return
        lastAuto = now
        val app = context.applicationContext
        background(io, {
            if (devicesNow().none { !it.me && !it.revoked }) null
            else withMulticast(app) { syncLogged() }
        }) { last ->
            if (last != null) for (l in listeners) l(last)
        }
    }

    // ── Appareils ────────────────────────────────────────────────────────

    private fun devicesNow(): List<Device> = try {
        val array = JSONArray(if (available) NyxSync.devicesJson() ?: "[]" else "[]")
        (0 until array.length()).map {
            val o = array.getJSONObject(it)
            Device(o.getString("id"), o.optString("name"), o.optLong("addedAt"), o.optBoolean("revoked"), o.optBoolean("me"))
        }
    } catch (e: JSONException) {
        Log.w(TAG, "Liste des appareils illisible", e)
        emptyList()
    }

    fun devices(done: (List<Device>) -> Unit) = background(io, { devicesNow() }, done)

    fun rename(name: String, done: (String) -> Unit) {
        if (!available) return done(UNAVAILABLE)
        background(io, { NyxSync.setDeviceName(name).orEmpty() }, done)
    }

    fun revoke(id: String, done: (String) -> Unit) {
        if (!available) return done(UNAVAILABLE)
        background(io, { NyxSync.revoke(id).orEmpty() }, done)
    }

    // ── Appairage ────────────────────────────────────────────────────────

    private fun parsePair(json: String?): PairResult = try {
        val o = JSONObject(json ?: "{}")
        when (o.optString("state")) {
            "confirm" -> PairResult.Confirm(o.optString("code"))
            "done" -> PairResult.Done(o.optString("pc")).also { NyxLog.i(NyxLog.SYNCHRO, "Appairage réussi") }
            "unreachable" -> PairResult.Unreachable(o.optString("message"))
            "pending" -> PairResult.Error("L'ordinateur ne répond plus. Recommencez l'association.")
            else -> PairResult.Error(o.optString("message").ifEmpty { "Association impossible" })
        }
    } catch (e: JSONException) {
        PairResult.Error("Association impossible")
    }

    /** QR scanné : connexion au PC et association, sans code à comparer. */
    fun pairBegin(offer: String, deviceName: String, done: (PairResult) -> Unit) {
        if (!available) return done(PairResult.Error(UNAVAILABLE))
        background(pairIo, { parsePair(NyxSync.pairBegin(offer, deviceName)) }, done)
    }

    /**
     * Code saisi : recherche du PC (mDNS, verrou multicast) ou [address]
     * tapée, handshake, puis rend le code de vérification (ou l'erreur).
     */
    fun pairBeginCode(context: Context, code: String, address: String, deviceName: String, done: (PairResult) -> Unit) {
        if (!available) return done(PairResult.Error(UNAVAILABLE))
        val app = context.applicationContext
        background(pairIo, {
            withMulticast(app) { parsePair(NyxSync.pairBeginCode(code, address, deviceName)) }
        }, done)
    }

    /** Réponse de l'utilisateur au code de vérification, rend le résultat final. */
    fun pairConfirm(yes: Boolean, done: (PairResult) -> Unit) {
        if (!NyxSync.loaded) return done(PairResult.Error(UNAVAILABLE))
        background(pairIo, { parsePair(NyxSync.pairConfirm(yes)) }, done)
    }

    /** Écran quitté pendant l'appairage : refus (non bloquant). */
    fun pairCancel() {
        if (NyxSync.loaded) NyxSync.pairCancel()
    }
}
