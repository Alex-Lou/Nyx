package io.nyx.browser

import androidx.appcompat.app.AppCompatActivity

/**
 * Menu ⋮ › « Envoyer à… » : choix d'un appareil lié, puis l'URL et le titre
 * de la page partent par le canal chiffré de la synchronisation
 * (`nyx_sync::SyncEngine::send_tab`, via [NyxCoffre.tabSend]). Rust
 * refuse tout appareil qui n'est pas appairé et actif. Appareil
 * injoignable : l'onglet attend dans le coffre (50 au plus, 7 jours) et
 * part à la prochaine synchronisation avec lui.
 */
object SendTab {

    fun show(activity: AppCompatActivity, url: String, title: String) {
        if (!url.startsWith("https://") && !url.startsWith("http://")) {
            NyxToast.show(activity, R.string.send_tab_not_web)
            return
        }
        if (!NyxCoffre.loaded || !VaultRepo.isOpen) {
            NyxToast.show(activity, R.string.vault_locked)
            return
        }
        SyncRepo.devices { list ->
            if (activity.isFinishing || activity.isDestroyed) return@devices
            val peers = list.filter { !it.me && !it.revoked }
            if (peers.isEmpty()) {
                NyxToast.show(activity, R.string.send_tab_none, long = true)
                return@devices
            }
            val names = peers.map { it.name.ifBlank { it.id.take(8) } }
            NyxTheme.dialog(activity)
                .setTitle(R.string.send_tab_title)
                .setItems(names.toTypedArray()) { _, which ->
                    peers.getOrNull(which)?.let { send(activity, it.id, names[which], url, title) }
                }
                .setNegativeButton(R.string.cancel, null)
                .show()
        }
    }

    private fun send(activity: AppCompatActivity, deviceId: String, name: String, url: String, title: String) {
        if (!VaultRepo.isOpen) return
        val error = NyxCoffre.tabSend(deviceId, url, title).orEmpty()
        if (error.isNotEmpty()) {
            NyxToast.show(activity, activity.getString(R.string.send_tab_failed, error))
            return
        }
        // Premier envoi : c'est le moment de demander les notifications
        // (onglets reçus en retour), jamais avant.
        TabInbox.askPermissionOnce(activity)
        NyxToast.show(activity, activity.getString(R.string.send_tab_queued, name))
        if (!SyncRepo.onWifi(activity)) return
        val pending = NyxCoffre.tabOutboxCount()
        SyncRepo.syncNow(activity) {
            if (!activity.isFinishing && VaultRepo.isOpen && NyxCoffre.tabOutboxCount() < pending) {
                NyxToast.show(activity, activity.getString(R.string.send_tab_delivered, name))
            }
        }
    }
}
