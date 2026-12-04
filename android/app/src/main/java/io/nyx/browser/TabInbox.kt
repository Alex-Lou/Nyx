package io.nyx.browser

import android.Manifest
import android.annotation.SuppressLint
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONException
import java.lang.ref.WeakReference

/**
 * Onglets reçus d'un autre appareil (« Envoyer à un appareil ») : après
 * chaque synchronisation, les nouveaux sont signalés une fois — notification
 * « Onglet reçu de <appareil> : <titre> » (canal dédié) si Android l'autorise,
 * sinon bandeau thémé dans l'appli. Rien ne s'ouvre tout seul : « Ouvrir »
 * relance [MainActivity] avec un intent VIEW, exactement comme un lien
 * venu d'une autre appli (NyxGuard et contrôles de sécurité compris).
 *
 * POST_NOTIFICATIONS (Android 13+) n'est demandée qu'au premier envoi ou à
 * la première réception, une seule fois.
 */
object TabInbox {
    private const val CHANNEL_ID = "nyx_tabs_received"
    private const val PREFS = "nyx_coffre"
    private const val KEY_ASKED = "notif_asked"
    private const val REQUEST_CODE = 4_207

    private var host: WeakReference<AppCompatActivity>? = null
    private val listener: (SyncRepo.Last) -> Unit = { check() }

    data class Received(val id: String, val from: String, val url: String, val title: String)

    fun attach(activity: AppCompatActivity) {
        host = WeakReference(activity)
        SyncRepo.addListener(listener)
    }

    fun detach(activity: AppCompatActivity) {
        if (host?.get() === activity) {
            SyncRepo.removeListener(listener)
            host = null
        }
    }

    private fun parse(json: String?): List<Received> = try {
        val array = JSONArray(json ?: "[]")
        (0 until array.length()).map {
            val o = array.getJSONObject(it)
            Received(o.getString("id"), o.optString("from"), o.getString("url"), o.optString("title"))
        }
    } catch (e: JSONException) {
        emptyList()
    }

    /** Fin d'une synchronisation (thread UI) : nouveaux onglets reçus ? */
    private fun check() {
        val activity = host?.get() ?: return
        if (activity.isFinishing || activity.isDestroyed || !NyxCoffre.loaded || !VaultRepo.isOpen) return
        val items = parse(NyxCoffre.tabInboxUnseenJson())
        if (items.isEmpty()) return
        askPermissionOnce(activity)
        if (canNotify(activity)) {
            items.forEach { notify(activity, it) }
        } else {
            banner(activity, items, 0)
        }
    }

    /** Demande POST_NOTIFICATIONS (Android 13+) une seule fois. */
    fun askPermissionOnce(activity: AppCompatActivity) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        if (canNotify(activity)) return
        val prefs = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (prefs.getBoolean(KEY_ASKED, false)) return
        prefs.edit().putBoolean(KEY_ASKED, true).apply()
        ActivityCompat.requestPermissions(activity, arrayOf(Manifest.permission.POST_NOTIFICATIONS), REQUEST_CODE)
    }

    private fun canNotify(context: Context): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        return NotificationManagerCompat.from(context).areNotificationsEnabled()
    }

    /** Intent VIEW explicite vers [MainActivity] (même chemin qu'un lien externe). */
    private fun openIntent(context: Context, url: String): Intent =
        Intent(Intent.ACTION_VIEW, Uri.parse(url), context, MainActivity::class.java)

    private fun label(context: Context, r: Received): String =
        context.getString(R.string.tab_received, r.from.ifBlank { "Nyx" }, r.title.ifBlank { r.url })

    @SuppressLint("MissingPermission") // vérifiée par canNotify() juste avant
    private fun notify(activity: AppCompatActivity, r: Received) {
        val app = activity.applicationContext
        // L'onglet quitte la file : l'URL vit désormais dans la notification.
        val url = NyxCoffre.tabInboxTake(r.id).orEmpty()
        if (url.isEmpty()) return
        val manager = app.getSystemService(NotificationManager::class.java) ?: return
        if (manager.getNotificationChannel(CHANNEL_ID) == null) {
            manager.createNotificationChannel(
                NotificationChannel(
                    CHANNEL_ID,
                    app.getString(R.string.tab_received_channel),
                    NotificationManager.IMPORTANCE_DEFAULT,
                ).apply { description = app.getString(R.string.tab_received_channel_desc) },
            )
        }
        val requestCode = r.id.hashCode()
        val pending = PendingIntent.getActivity(
            app,
            requestCode,
            openIntent(app, url),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val text = label(app, r)
        val notification = NotificationCompat.Builder(app, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_tab_received)
            .setContentTitle(text)
            .setContentText(url)
            .setStyle(NotificationCompat.BigTextStyle().bigText(url))
            .setColor(NyxTheme.color(activity, R.color.nyx_aurora))
            .setAutoCancel(true)
            .setContentIntent(pending)
            .addAction(0, app.getString(R.string.tab_received_open), pending)
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)
            .build()
        if (!canNotify(app)) return
        try {
            NotificationManagerCompat.from(app).notify(CHANNEL_ID, requestCode, notification)
        } catch (e: SecurityException) {
            banner(activity, listOf(r.copy(url = url)), 0, taken = true)
        }
    }

    /** Bandeau thémé, un onglet après l'autre. */
    private fun banner(activity: AppCompatActivity, items: List<Received>, index: Int, taken: Boolean = false) {
        val r = items.getOrNull(index) ?: return
        if (activity.isFinishing || activity.isDestroyed) return
        NyxTheme.dialog(activity)
            .setMessage(label(activity, r))
            .setPositiveButton(R.string.tab_received_open) { _, _ ->
                val url = if (taken) r.url else NyxCoffre.tabInboxTake(r.id).orEmpty()
                if (url.isNotEmpty()) activity.startActivity(openIntent(activity, url))
            }
            .setNegativeButton(R.string.tab_received_dismiss) { _, _ ->
                if (!taken) NyxCoffre.tabInboxTake(r.id)
            }
            .setOnDismissListener { banner(activity, items, index + 1, taken) }
            .show()
    }
}
