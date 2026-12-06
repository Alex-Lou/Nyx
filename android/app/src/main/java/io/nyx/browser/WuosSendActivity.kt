package io.nyx.browser

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import androidx.appcompat.app.AppCompatActivity

/**
 * « Envoyer mes mots de passe à WuOS », lancé DEPUIS WuOS (Mots de passe ›
 * Importer) : petite bulle Nyx par-dessus WuOS, sans passer par les
 * Paramètres de Nyx.
 *
 * Contrat (action [ACTION], réponse à startActivityForResult) :
 * · envoyé : RESULT_OK + Int « added » (0 si le coffre est vide) ;
 * · échec : RESULT_CANCELED + String « error » (raison courte, jamais un
 *   mot de passe) ;
 * · « Pas maintenant » : RESULT_CANCELED sans extra.
 *
 * N'importe quelle appli peut ouvrir cette bulle, mais les mots de passe ne
 * partent que vers le vrai WuOS ([WuosPasswords.isGenuineWuos]) et
 * seulement quand la personne touche « Envoyer ».
 */
class WuosSendActivity : AppCompatActivity() {

    private var done = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState != null) return
        if (!WuosPasswords.isGenuineWuos(this)) {
            fail(getString(R.string.wuos_pw_not_genuine))
            return
        }
        // Coffre : ouvert directement, ou mot de passe principal demandé
        // (« Passer » : rien n'est envoyé, la bulle se ferme).
        val locked = getString(R.string.wuos_pw_locked)
        VaultRepo.start(this) { state ->
            if (isFinishing || isDestroyed) return@start
            when (state) {
                VaultRepo.Start.Opened -> ask()
                VaultRepo.Start.FirstLaunch -> empty()
                VaultRepo.Start.NeedPassword ->
                    VaultDialogs.unlock(this, null, onSkip = { fail(locked) }) { ask() }
                is VaultRepo.Start.DeviceKeyFailed ->
                    VaultDialogs.unlock(this, getString(R.string.vault_device_key_failed), onSkip = { fail(locked) }) { ask() }
                VaultRepo.Start.Unavailable -> fail(locked)
            }
        }
    }

    private fun ask() {
        if (isFinishing || isDestroyed) return
        val n = WuosPasswords.count()
        if (n == 0) {
            empty()
            return
        }
        NyxMessage.show(
            this,
            title = resources.getQuantityString(R.plurals.wuos_send_title, n, n),
            text = getString(R.string.wuos_send_text),
            primary = getString(R.string.wuos_send_go),
            onPrimary = { send() },
            secondary = getString(R.string.wuos_send_later),
            onSecondary = { finishWith(Activity.RESULT_CANCELED, null) },
            onClose = { if (!sending) finishWith(Activity.RESULT_CANCELED, null) },
        )
    }

    private var sending = false

    private fun send() {
        sending = true
        Thread {
            val outcome = WuosPasswords.transfer(applicationContext)
            runOnUiThread {
                when (outcome) {
                    is WuosPasswords.Outcome.Sent -> finishWith(
                        Activity.RESULT_OK,
                        Intent().putExtra(EXTRA_ADDED, outcome.added),
                    )
                    is WuosPasswords.Outcome.Failed -> fail(outcome.reason)
                }
            }
        }.start()
    }

    private fun empty() {
        NyxToast.show(this, R.string.wuos_send_empty)
        finishWith(Activity.RESULT_OK, Intent().putExtra(EXTRA_ADDED, 0))
    }

    private fun fail(reason: String) {
        finishWith(Activity.RESULT_CANCELED, Intent().putExtra(EXTRA_ERROR, reason.take(120)))
    }

    private fun finishWith(code: Int, data: Intent?) {
        if (done) return
        done = true
        setResult(code, data)
        finish()
    }

    companion object {
        const val ACTION = "io.nyx.action.SEND_PASSWORDS_TO_WUOS"
        const val EXTRA_ADDED = "added"
        const val EXTRA_ERROR = "error"
    }
}
