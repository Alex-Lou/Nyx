package io.nyx.browser

import android.content.ComponentName
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.autofill.AutofillManager

/**
 * WuOS, coffre de mots de passe de tout le téléphone.
 *
 * · Saisie automatique : Nyx ne laisse le service de saisie d'Android
 *   remplir ses pages QUE si ce service est WuOS (jamais Google ni un
 *   autre) — [webViewAutofillMode].
 * · Transfert : une fois, sur demande, les mots de passe du coffre de Nyx
 *   sont envoyés à WuOS par son fournisseur `app.wuos.passwords`, qui
 *   n'accepte que le vrai Nyx. Le CSV n'existe qu'en mémoire, le temps de
 *   l'appel : jamais écrit sur le disque, jamais journalisé.
 */
object WuosPasswords {
    private const val WUOS = "app.wuos"
    private val PROVIDER: Uri = Uri.parse("content://app.wuos.passwords")
    /** Limite annoncée par WuOS pour un import. */
    private const val MAX_CSV_BYTES = 512 * 1024

    /** Le service de saisie automatique choisi dans Android est-il WuOS ? */
    fun isAutofillService(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) return false
        val service: ComponentName? = runCatching {
            context.getSystemService(AutofillManager::class.java)?.autofillServiceComponentName
        }.getOrNull()
        return service?.packageName == WUOS
    }

    /** Réglage de la WebView des pages : WuOS seul peut remplir. */
    fun webViewAutofillMode(context: Context): Int =
        if (isAutofillService(context)) View.IMPORTANT_FOR_AUTOFILL_AUTO
        else View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS

    /** WuOS installé et assez récent pour recevoir les mots de passe ? */
    fun canReceive(context: Context): Boolean = runCatching {
        (context.contentResolver.call(PROVIDER, "ping", null, null)?.getInt("v", 0) ?: 0) >= 1
    }.getOrDefault(false)

    /** Résultat d'un transfert : nombre ajouté, ou raison (rien n'a changé). */
    sealed class Outcome {
        data class Sent(val added: Int, val total: Int) : Outcome()
        data class Failed(val reason: String) : Outcome()
    }

    /** À appeler hors du fil principal (lecture du coffre + appel à WuOS). */
    fun transfer(context: Context): Outcome {
        if (!VaultRepo.isOpen) return Outcome.Failed(context.getString(R.string.wuos_pw_locked))
        val logins = VaultRepo.logins()
        if (logins.isEmpty()) return Outcome.Failed(context.getString(R.string.wuos_pw_empty))
        val csv = StringBuilder("name,url,username,password,note\n")
        for (login in logins) {
            val password = NyxVault.passwordReveal(login.domain, login.id) ?: continue
            val url = if (login.domain.contains("://")) login.domain else "https://${login.domain}"
            csv.append(field(login.domain)).append(',')
                .append(field(url)).append(',')
                .append(field(login.username)).append(',')
                .append(field(password)).append(',')
                .append(field("")).append('\n')
        }
        if (csv.toString().toByteArray(Charsets.UTF_8).size > MAX_CSV_BYTES) {
            return Outcome.Failed(context.getString(R.string.wuos_pw_too_big))
        }
        val reply = runCatching {
            context.contentResolver.call(PROVIDER, "import", null, Bundle().apply { putString("csv", csv.toString()) })
        }
        csv.setLength(0)
        val bundle = reply.getOrNull()
            ?: return Outcome.Failed(context.getString(R.string.wuos_pw_unreachable))
        bundle.getString("error")?.let { return Outcome.Failed(it) }
        return Outcome.Sent(bundle.getInt("added", 0), logins.size)
    }

    /** Champ CSV entre guillemets (RFC 4180 : guillemet doublé). */
    private fun field(value: String): String = "\"" + value.replace("\"", "\"\"") + "\""
}
