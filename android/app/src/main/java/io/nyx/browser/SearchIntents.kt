package io.nyx.browser

import android.Manifest
import android.app.SearchManager
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.speech.RecognizerIntent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanIntentResult
import com.journeyapps.barcodescanner.ScanOptions

/**
 * Recherche lancée de l'extérieur (carte WuOS, widget, autre appli) —
 * contrat `docs/wuos-contrat.md`, v1.1 (proposition) :
 *
 * * [ACTION_SEARCH] (`io.nyx.browser.action.SEARCH`), public : [EXTRA_QUERY]
 *   facultatif (texte ou adresse) ; vide → la barre d'adresse prend le
 *   focus. [EXTRA_VOICE] = vrai → saisie vocale ; [EXTRA_QR] = vrai → scan
 *   d'un QR code (widget) ;
 * * `android.intent.action.WEB_SEARCH` (`SearchManager.QUERY`), en repli.
 *
 * Le texte reçu passe TOUJOURS par la résolution de la barre d'adresse
 * puis NyxGuard, comme s'il avait été tapé : rien n'est chargé tel quel.
 */
object SearchIntents {
    const val ACTION_SEARCH = "io.nyx.browser.action.SEARCH"
    const val EXTRA_QUERY = "io.nyx.browser.extra.QUERY"
    const val EXTRA_VOICE = "io.nyx.browser.extra.VOICE"
    const val EXTRA_QR = "io.nyx.browser.extra.QR"

    /** Texte reçu borné (une adresse ou une recherche, pas un document). */
    private const val MAX_QUERY = 2048

    /** Demande reçue : texte (vide = barre d'adresse), ou voix, ou QR. */
    data class Request(val query: String, val voice: Boolean, val qr: Boolean)

    fun parse(intent: Intent?): Request? {
        val action = intent?.action ?: return null
        if (action != ACTION_SEARCH && action != Intent.ACTION_WEB_SEARCH) return null
        return try {
            val raw = intent.getStringExtra(EXTRA_QUERY) ?: intent.getStringExtra(SearchManager.QUERY)
            val voice = action == ACTION_SEARCH && intent.getBooleanExtra(EXTRA_VOICE, false)
            val qr = action == ACTION_SEARCH && intent.getBooleanExtra(EXTRA_QR, false)
            Request(raw.orEmpty().trim().take(MAX_QUERY), voice, qr)
        } catch (e: RuntimeException) {
            // Extras illisibles (Parcelable inconnu…) : comme une demande vide.
            Request("", voice = false, qr = false)
        }
    }

    /**
     * Saisie vocale et scan de QR code de l'écran principal. À construire
     * pendant l'initialisation de l'activité (enregistrement des résultats
     * avant `onStart`) — aucun appel au Context ici.
     */
    class Launchers(private val activity: AppCompatActivity, private val onText: (String) -> Unit) {

        private val voice = activity.registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            val text = result.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()
            if (!text.isNullOrBlank()) onText(text.take(MAX_QUERY))
        }

        private val scan = activity.registerForActivityResult(ScanContract()) { result: ScanIntentResult ->
            val text = result.contents
            if (!text.isNullOrBlank()) onText(text.trim().take(MAX_QUERY))
        }

        private val camera = activity.registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            if (granted) launchScan() else NyxToast.show(activity, R.string.search_camera_denied)
        }

        fun startVoice() {
            val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_WEB_SEARCH)
                .putExtra(RecognizerIntent.EXTRA_PROMPT, activity.getString(R.string.search_voice_prompt))
            try {
                voice.launch(intent)
            } catch (e: ActivityNotFoundException) {
                NyxToast.show(activity, R.string.search_voice_unavailable)
            }
        }

        fun startQr() {
            if (ContextCompat.checkSelfPermission(activity, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                launchScan()
            } else {
                camera.launch(Manifest.permission.CAMERA)
            }
        }

        private fun launchScan() {
            val options = ScanOptions()
                .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                .setPrompt(activity.getString(R.string.search_qr_prompt))
                .setBeepEnabled(false)
                .setOrientationLocked(false)
            try {
                scan.launch(options)
            } catch (e: RuntimeException) {
                NyxToast.show(activity, R.string.search_qr_unavailable)
            }
        }
    }
}
