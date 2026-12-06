package io.nyx.browser

import android.app.Activity
import android.app.role.RoleManager
import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity

/**
 * Famille WuOS : actions lancées par le guide d'installation de WuOS
 * (startActivityForResult), invisibles (fenêtre transparente), réservées au
 * VRAI WuOS (appelant `app.wuos` signé du certificat des releases WuOS).
 *
 * · [ACTION_BECOME_DEFAULT] : fenêtre d'Android « Définir Nyx comme
 *   navigateur par défaut ? ». RESULT_OK si Nyx tient le rôle ensuite,
 *   RESULT_CANCELED sinon ; Android < 10 : RESULT_CANCELED sans rien ouvrir.
 * · [ACTION_GIVE_PASSWORDS] : coffre de Nyx envoyé à WuOS (rien n'est
 *   écrasé chez lui). RESULT_OK + Int [EXTRA_ADDED] (0 si rien), ou
 *   RESULT_CANCELED + String [EXTRA_ERROR] (raison courte, jamais un mot
 *   de passe). Mot de passe principal demandé si le coffre en a un.
 */
class WuosBridgeActivity : AppCompatActivity() {

    private var done = false

    private val roleLauncher =
        registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
            finishWith(if (DefaultBrowser.isDefault(this)) Activity.RESULT_OK else Activity.RESULT_CANCELED, null)
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState != null) return
        if (callingPackage != WuosPasswords.WUOS_PACKAGE || !WuosPasswords.isGenuineWuos(this)) {
            finishWith(Activity.RESULT_CANCELED, Intent().putExtra(EXTRA_ERROR, "appelant non autorisé"))
            return
        }
        when (intent?.action) {
            ACTION_BECOME_DEFAULT -> becomeDefault()
            ACTION_GIVE_PASSWORDS -> givePasswords()
            else -> finishWith(Activity.RESULT_CANCELED, null)
        }
    }

    private fun becomeDefault() {
        if (DefaultBrowser.isDefault(this)) return finishWith(Activity.RESULT_OK, null)
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return finishWith(Activity.RESULT_CANCELED, null)
        val roles = getSystemService(RoleManager::class.java)
        if (roles == null || !roles.isRoleAvailable(RoleManager.ROLE_BROWSER)) {
            return finishWith(Activity.RESULT_CANCELED, null)
        }
        DefaultBrowser.markAsked(this)
        runCatching { roleLauncher.launch(roles.createRequestRoleIntent(RoleManager.ROLE_BROWSER)) }
            .onFailure { finishWith(Activity.RESULT_CANCELED, null) }
    }

    private fun givePasswords() {
        val locked = getString(R.string.wuos_pw_locked)
        VaultRepo.start(this) { state ->
            if (isFinishing || isDestroyed) return@start
            when (state) {
                VaultRepo.Start.Opened -> send()
                VaultRepo.Start.FirstLaunch -> finishWith(Activity.RESULT_OK, Intent().putExtra(EXTRA_ADDED, 0))
                VaultRepo.Start.NeedPassword ->
                    VaultDialogs.unlock(this, null, onSkip = { fail(locked) }) { send() }
                is VaultRepo.Start.DeviceKeyFailed ->
                    VaultDialogs.unlock(this, getString(R.string.vault_device_key_failed), onSkip = { fail(locked) }) { send() }
                VaultRepo.Start.Unavailable -> fail(locked)
            }
        }
    }

    private fun send() {
        if (WuosPasswords.count() == 0) return finishWith(Activity.RESULT_OK, Intent().putExtra(EXTRA_ADDED, 0))
        Thread {
            val outcome = WuosPasswords.transfer(applicationContext)
            runOnUiThread {
                when (outcome) {
                    is WuosPasswords.Outcome.Sent ->
                        finishWith(Activity.RESULT_OK, Intent().putExtra(EXTRA_ADDED, outcome.added))
                    is WuosPasswords.Outcome.Failed -> fail(outcome.reason)
                }
            }
        }.apply { name = "nyx-wuos-give" }.start()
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
        const val ACTION_BECOME_DEFAULT = "io.nyx.browser.action.BECOME_DEFAULT_BROWSER"
        const val ACTION_GIVE_PASSWORDS = "io.nyx.browser.action.GIVE_PASSWORDS_TO_WUOS"
        const val EXTRA_ADDED = "added"
        const val EXTRA_ERROR = "error"
    }
}
