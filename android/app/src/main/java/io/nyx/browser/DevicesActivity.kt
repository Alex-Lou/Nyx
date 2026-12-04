package io.nyx.browser

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.text.InputFilter
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanIntentResult
import com.journeyapps.barcodescanner.ScanOptions
import java.text.DateFormat
import java.util.Date

/**
 * « Appareils liés » : nom de ce téléphone, appareils du profil (Retirer,
 * avec confirmation), association à un ordinateur, « Synchroniser
 * maintenant » et état de la dernière synchronisation. Toute la logique est
 * en Rust ([NyxSync]).
 *
 * Association, une fenêtre par étape, « Annuler » toujours possible :
 * - QR scanné : « Connexion à l'ordinateur… » puis directement « Associé ✓ »
 *   (le QR authentifie les deux appareils, aucun code à comparer) ;
 * - « Saisir le code » (sans caméra) : code à 6 chiffres (adresse
 *   facultative), « Connexion à l'ordinateur… », puis seulement une fois la
 *   connexion chiffrée établie, au même moment que sur l'ordinateur :
 *   « Le code de l'ordinateur est-il 123 456 ? » ;
 * - ordinateur injoignable (~8 s) : explications (Wi-Fi, réseau « Privé »,
 *   pare-feu, VPN) et « Réessayer ».
 */
class DevicesActivity : AppCompatActivity() {

    private lateinit var content: LinearLayout
    private lateinit var nameField: EditText
    private lateinit var list: LinearLayout
    private lateinit var status: TextView
    /** Fenêtre de l'étape d'association affichée (une seule à la fois). */
    private var step: AlertDialog? = null
    /** Association en cours : annulée si l'écran part. */
    private var pairing = false
    /** Numéro de la tentative : la réponse d'une tentative abandonnée est ignorée. */
    private var attempt = 0
    /** Relance de la dernière tentative (« Réessayer »). */
    private var retry: (() -> Unit)? = null

    private val onSynced: (SyncRepo.Last) -> Unit = { refresh() }

    private val scan = registerForActivityResult(ScanContract()) { result: ScanIntentResult ->
        val text = result.contents
        if (text.isNullOrBlank()) return@registerForActivityResult
        startPairing(text)
    }

    private val cameraPermission =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            if (granted) launchScan() else {
                NyxToast.show(this, R.string.devices_camera_denied, long = true)
                askCode()
            }
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Pas de recréation (appairage en cours) : nouveau thème à la prochaine ouverture.
        NyxTheme.track(this) {}
        val root = NyxUi.root(this)
        root.addView(NyxUi.header(this, getString(R.string.devices_title)))
        content = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        root.addView(
            ScrollView(this).apply { addView(content) },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
        )
        setContentView(root)
        build()
    }

    override fun onStart() {
        super.onStart()
        SyncRepo.addListener(onSynced)
        refresh()
    }

    override fun onStop() {
        SyncRepo.removeListener(onSynced)
        super.onStop()
    }

    override fun onDestroy() {
        if (pairing) SyncRepo.pairCancel()
        step?.dismiss()
        step = null
        super.onDestroy()
    }

    private fun pad(): Int = NyxUi.dp(this, 16)

    private fun text(value: String, size: Float = 13f, dim: Boolean = true): TextView = TextView(this).apply {
        text = value
        textSize = size
        setTextColor(NyxUi.color(this@DevicesActivity, if (dim) R.color.nyx_dim else R.color.nyx_text))
        setPadding(pad(), NyxUi.dp(this@DevicesActivity, 4), pad(), NyxUi.dp(this@DevicesActivity, 4))
    }

    private fun build() {
        content.addView(NyxUi.section(this, getString(R.string.devices_this_device)))
        nameField = EditText(this).apply {
            setSingleLine(true)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
            imeOptions = EditorInfo.IME_ACTION_DONE
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            filters = arrayOf<InputFilter>(InputFilter.LengthFilter(64))
            background = NyxTheme.fieldBackground(context)
            setTextColor(NyxUi.color(this@DevicesActivity, R.color.nyx_text))
            setHintTextColor(NyxUi.color(this@DevicesActivity, R.color.nyx_dim))
            setHint(R.string.devices_name_hint)
            setPadding(pad(), 0, pad(), 0)
            setOnEditorActionListener { _, action, _ ->
                if (action == EditorInfo.IME_ACTION_DONE) saveName()
                false
            }
        }
        val nameRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(pad(), 0, NyxUi.dp(this@DevicesActivity, 6), 0)
        }
        nameRow.addView(nameField, LinearLayout.LayoutParams(0, NyxUi.dp(this, 44), 1f))
        nameRow.addView(NyxUi.textButton(this, getString(R.string.devices_rename)) { saveName() })
        content.addView(nameRow)

        content.addView(NyxUi.section(this, getString(R.string.devices_list)))
        list = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        content.addView(list)

        content.addView(NyxUi.section(this, getString(R.string.devices_pair_section)))
        content.addView(text(getString(R.string.devices_pair_help)))
        val pairButtons = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(NyxUi.dp(this@DevicesActivity, 6), 0, 0, 0)
        }
        pairButtons.addView(NyxUi.textButton(this, getString(R.string.devices_pair_scan)) { scanQr() })
        pairButtons.addView(NyxUi.textButton(this, getString(R.string.devices_pair_code)) { askCode() })
        content.addView(pairButtons)

        content.addView(NyxUi.section(this, getString(R.string.settings_sync)))
        status = text("")
        content.addView(status)
        content.addView(text(getString(R.string.devices_sync_help)))
        content.addView(NyxUi.textButton(this, getString(R.string.devices_sync_now)) { syncNow() }.apply {
            gravity = Gravity.START or Gravity.CENTER_VERTICAL
            setPadding(pad(), NyxUi.dp(this@DevicesActivity, 10), pad(), NyxUi.dp(this@DevicesActivity, 10))
        })
    }

    // ── Affichage ────────────────────────────────────────────────────────

    private fun refresh() {
        if (!VaultRepo.isOpen) {
            list.removeAllViews()
            list.addView(NyxUi.placeholder(this, getString(R.string.vault_locked)))
            status.text = ""
            return
        }
        SyncRepo.devices { devices -> if (!isFinishing && !isDestroyed) render(devices) }
        status.text = describe(SyncRepo.lastSync())
    }

    private fun describe(last: SyncRepo.Last?): String {
        if (last == null || last.atMs == 0L) return getString(R.string.devices_never_synced)
        val at = DateFormat.getDateTimeInstance(DateFormat.SHORT, DateFormat.SHORT).format(Date(last.atMs))
        return getString(R.string.devices_last_sync, at, last.message)
    }

    private fun render(devices: List<SyncRepo.Device>) {
        val me = devices.firstOrNull { it.me }
        if (!nameField.hasFocus()) {
            val name = me?.name.orEmpty()
            nameField.setText(if (name.isEmpty() || name == "Nyx") defaultName() else name)
        }
        list.removeAllViews()
        val others = devices.filter { !it.me && !it.revoked }
        if (others.isEmpty()) {
            list.addView(text(getString(R.string.devices_none)))
            return
        }
        val dateFormat = DateFormat.getDateInstance(DateFormat.MEDIUM)
        for (d in others) {
            val row = NyxUi.row(this)
            val added = if (d.addedAt > 0) getString(R.string.devices_added, dateFormat.format(Date(d.addedAt))) else ""
            row.addView(
                NyxUi.twoLines(this, d.name.ifEmpty { getString(R.string.devices_unnamed) }, added),
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            row.addView(NyxUi.textButton(this, getString(R.string.devices_remove)) { confirmRevoke(d) })
            list.addView(row)
        }
    }

    private fun defaultName(): String =
        listOf(Build.MANUFACTURER, Build.MODEL).filter { !it.isNullOrBlank() }.distinct().joinToString(" ")
            .replaceFirstChar { it.uppercase() }
            .ifEmpty { getString(R.string.devices_default_name) }

    private fun toast(message: String) {
        if (message.isNotEmpty()) NyxToast.show(this, message, long = true)
    }

    // ── Nom, retrait, synchronisation ────────────────────────────────────

    private fun saveName() {
        val name = nameField.text.toString().trim()
        if (name.isEmpty() || !VaultRepo.isOpen) return
        SyncRepo.rename(name) { err ->
            toast(err.ifEmpty { getString(R.string.devices_renamed) })
            nameField.clearFocus()
            refresh()
        }
    }

    private fun confirmRevoke(device: SyncRepo.Device) {
        NyxTheme.dialog(this)
            .setTitle(getString(R.string.devices_remove_title, device.name))
            .setMessage(R.string.devices_remove_message)
            .setNegativeButton(android.R.string.cancel, null)
            .setPositiveButton(R.string.devices_remove) { _, _ ->
                SyncRepo.revoke(device.id) { err ->
                    toast(err.ifEmpty { getString(R.string.devices_removed) })
                    refresh()
                }
            }
            .show()
    }

    private fun syncNow() {
        if (!VaultRepo.isOpen) return
        if (!SyncRepo.onWifi(this)) toast(getString(R.string.devices_no_wifi))
        status.text = getString(R.string.devices_syncing)
        SyncRepo.syncNow(this) { last -> toast(last.message) }
    }

    // ── Appairage ────────────────────────────────────────────────────────

    private fun scanQr() {
        if (!VaultRepo.isOpen) return
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            launchScan()
        } else {
            cameraPermission.launch(Manifest.permission.CAMERA)
        }
    }

    private fun launchScan() {
        val options = ScanOptions()
            .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
            .setPrompt(getString(R.string.devices_scan_prompt))
            .setBeepEnabled(false)
            .setOrientationLocked(false)
        try {
            scan.launch(options)
        } catch (e: RuntimeException) {
            toast(getString(R.string.devices_scan_unavailable))
            askCode()
        }
    }

    /**
     * Sans caméra : code à 6 chiffres affiché sous le QR, et, seulement si
     * l'ordinateur reste introuvable, son adresse (`192.168.1.20:47420`).
     * Une chaîne `nyxpair:…` collée passe par la voie QR.
     */
    private fun askCode(code: String = "", address: String = "") {
        if (!VaultRepo.isOpen || pairing) return
        val codeField = EditText(this).apply {
            setHint(R.string.devices_code_hint)
            inputType = InputType.TYPE_CLASS_NUMBER
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            filters = arrayOf<InputFilter>(InputFilter.LengthFilter(6))
            textSize = 24f
            letterSpacing = 0.2f
            gravity = Gravity.CENTER
            setText(code)
        }
        val addressField = EditText(this).apply {
            setHint(R.string.devices_address_hint)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI or
                InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            filters = arrayOf<InputFilter>(InputFilter.LengthFilter(64))
            setSingleLine(true)
            textSize = 14f
            setText(address)
        }
        val box = stepBox(codeField, addressField, text(getString(R.string.devices_address_help), 12f))
        val dialog = NyxTheme.dialog(this)
            .setTitle(R.string.devices_pair_code)
            .setMessage(R.string.devices_code_message)
            .setView(box)
            .setNegativeButton(android.R.string.cancel, null)
            .setPositiveButton(R.string.devices_pair_go) { _, _ ->
                val typed = codeField.text.toString().filter { it.isDigit() }
                val where = addressField.text.toString().trim()
                if (where.startsWith("nyxpair:")) startPairing(where)
                else if (typed.isNotEmpty()) startCodePairing(typed, where)
            }
            .show()
        codeField.requestFocus()
        dialog.window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE)
    }

    // ── Étapes de l'association (une fenêtre à la fois) ──────────────────

    private fun dp(value: Int): Int = NyxUi.dp(this, value)

    private fun stepBox(vararg views: View): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(20), dp(8), dp(20), 0)
        for (v in views) addView(v)
    }

    /** Remplace l'étape affichée par celle construite par [builder]. */
    private fun showStep(builder: MaterialAlertDialogBuilder) {
        step?.dismiss()
        step = builder.setCancelable(false).show()
    }

    private fun closeStep() {
        step?.dismiss()
        step = null
    }

    /** Cercle qui tourne + [message], « Annuler ». */
    private fun showWaiting(message: String) {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(24), dp(20), dp(24), dp(8))
            addView(ProgressBar(this@DevicesActivity))
            addView(TextView(this@DevicesActivity).apply {
                text = message
                textSize = 15f
                setTextColor(NyxUi.color(this@DevicesActivity, R.color.nyx_text))
                setPadding(dp(16), 0, 0, 0)
            })
        }
        showStep(
            NyxTheme.dialog(this)
                .setTitle(R.string.devices_pair_scan)
                .setView(row)
                .setNegativeButton(android.R.string.cancel) { _, _ -> cancelPairing() },
        )
    }

    private fun alive(): Boolean = !isFinishing && !isDestroyed

    private fun deviceName(): String = nameField.text.toString().trim().ifEmpty { defaultName() }

    /** « Annuler » : la tentative est abandonnée (sa réponse sera ignorée). */
    private fun cancelPairing() {
        if (!pairing) return
        pairing = false
        attempt++
        SyncRepo.pairCancel()
        closeStep()
        toast(getString(R.string.devices_pair_cancelled))
    }

    private fun begin(again: () -> Unit): Int {
        pairing = true
        attempt++
        retry = again
        showWaiting(getString(R.string.devices_connecting))
        return attempt
    }

    /** QR scanné (ou chaîne `nyxpair:…` collée). */
    private fun startPairing(offer: String) {
        if (pairing) return
        val id = begin { startPairing(offer) }
        SyncRepo.pairBegin(offer.trim(), deviceName()) { result -> onResult(id, result, null) }
    }

    /** Code saisi (et adresse facultative). */
    private fun startCodePairing(code: String, address: String) {
        if (pairing) return
        val id = begin { startCodePairing(code, address) }
        SyncRepo.pairBeginCode(this, code, address, deviceName()) { result -> onResult(id, result, code to address) }
    }

    /** [typed] : code et adresse saisis (voie sans caméra), `null` pour le QR. */
    private fun onResult(id: Int, result: SyncRepo.PairResult, typed: Pair<String, String>?) {
        if (!alive()) return
        if (id != attempt || !pairing) {
            // Tentative abandonnée : refuser une question tardive ; une
            // association aboutie malgré tout est signalée.
            when (result) {
                is SyncRepo.PairResult.Confirm -> SyncRepo.pairConfirm(false) { }
                is SyncRepo.PairResult.Done -> {
                    refresh()
                    toast(getString(R.string.devices_paired_message, result.pc))
                }
                else -> {}
            }
            return
        }
        when (result) {
            is SyncRepo.PairResult.Confirm -> askVerify(id, result.code, typed)
            is SyncRepo.PairResult.Done -> finished(result.pc)
            is SyncRepo.PairResult.Unreachable -> unreachable(typed)
            is SyncRepo.PairResult.Error -> failed(result.message, typed)
        }
    }

    /** Saisie du code : même code, même moment que sur l'ordinateur. */
    private fun askVerify(id: Int, code: String, typed: Pair<String, String>?) {
        val shown = if (code.length == 6) code.substring(0, 3) + " " + code.substring(3) else code
        val big = TextView(this).apply {
            text = shown
            textSize = 36f
            gravity = Gravity.CENTER
            letterSpacing = 0.12f
            setTextColor(NyxUi.color(this@DevicesActivity, R.color.nyx_aurora))
            NyxTheme.digits(this, NyxTheme.of(this@DevicesActivity), bold = true)
            setPadding(0, dp(12), 0, dp(8))
        }
        showStep(
            NyxTheme.dialog(this)
                .setTitle(R.string.devices_confirm_title)
                .setMessage(getString(R.string.devices_confirm_question, shown))
                .setView(stepBox(big, text(getString(R.string.devices_confirm_hint), 12f)))
                .setNegativeButton(R.string.devices_codes_differ) { _, _ -> answer(id, false, typed) }
                .setPositiveButton(R.string.devices_codes_match) { _, _ -> answer(id, true, typed) },
        )
    }

    private fun answer(id: Int, yes: Boolean, typed: Pair<String, String>?) {
        if (yes) showWaiting(getString(R.string.devices_finishing)) else closeStep()
        SyncRepo.pairConfirm(yes) { result -> onResult(id, result, typed) }
    }

    private fun finished(pc: String) {
        pairing = false
        retry = null
        refresh()
        val badge = NyxFeedback.Badge(this, true).apply {
            layoutParams = LinearLayout.LayoutParams(dp(72), dp(72)).apply {
                gravity = Gravity.CENTER_HORIZONTAL
                setMargins(0, dp(8), 0, dp(8))
            }
        }
        showStep(
            NyxTheme.dialog(this)
                .setTitle(R.string.devices_paired_title)
                .setView(stepBox(badge, text(getString(R.string.devices_paired_message, pc), 14f, dim = false)))
                .setPositiveButton(android.R.string.ok) { _, _ -> step = null },
        )
        NyxFeedback.success(content)
        // Première synchronisation tout de suite (le PC est sur ce Wi-Fi).
        status.text = getString(R.string.devices_syncing)
        SyncRepo.syncNow(this) { last -> toast(last.message) }
    }

    /** Ordinateur injoignable : explications à la place du cercle, « Réessayer ». */
    private fun unreachable(typed: Pair<String, String>?) {
        pairing = false
        NyxFeedback.failure(content)
        val again = retry
        val builder = NyxTheme.dialog(this)
            .setTitle(R.string.devices_unreachable_title)
            .setView(ScrollView(this).apply { addView(stepBox(text(getString(R.string.devices_unreachable_message), 14f, dim = false))) })
            .setNegativeButton(android.R.string.cancel) { _, _ -> step = null }
            .setPositiveButton(R.string.devices_retry) { _, _ ->
                step = null
                again?.invoke()
            }
        if (typed != null) {
            builder.setNeutralButton(R.string.devices_retype_code) { _, _ ->
                step = null
                askCode(typed.first, typed.second)
            }
        }
        showStep(builder)
    }

    private fun failed(message: String, typed: Pair<String, String>?) {
        pairing = false
        NyxFeedback.failure(content)
        val builder = NyxTheme.dialog(this)
            .setTitle(R.string.devices_pair_failed)
            .setMessage(message)
            .setPositiveButton(android.R.string.ok) { _, _ -> step = null }
        if (typed != null) {
            builder.setNeutralButton(R.string.devices_retype_code) { _, _ ->
                step = null
                askCode("", typed.second)
            }
        }
        showStep(builder)
    }
}
