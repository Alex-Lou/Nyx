package io.nyx.browser

import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.InputType
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.CheckBox
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import com.google.android.material.button.MaterialButton
import org.json.JSONException
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * Réglages › « Sauvegarde du coffre » : export d'un fichier chiffré
 * `nyx-sauvegarde-AAAA-MM-JJ.nyxbak` (Storage Access Framework,
 * `ACTION_CREATE_DOCUMENT`) et restauration (`ACTION_OPEN_DOCUMENT`).
 *
 * Tout le chiffrement est en Rust (`vault::backup` : Argon2id +
 * XChaCha20-Poly1305), sur un fil d'arrière-plan. L'export chiffre d'abord,
 * PUIS demande où enregistrer : seuls des octets déjà chiffrés attendent
 * en mémoire, la phrase de passe est oubliée (champs vidés) dès l'appel.
 * La restauration fusionne avec la règle de la synchronisation (rien de
 * plus récent n'est écrasé) et affiche le bilan.
 */
class BackupActivity : AppCompatActivity() {

    private lateinit var content: LinearLayout
    private lateinit var history: CheckBox
    private lateinit var passphrase: EditText
    private lateinit var confirm: EditText
    private lateinit var exportButton: MaterialButton
    private lateinit var restoreButton: MaterialButton
    private lateinit var status: TextView

    private val io: ExecutorService = Executors.newSingleThreadExecutor { r -> Thread(r, "nyx-backup") }
    private val main = Handler(Looper.getMainLooper())

    /** Sauvegarde chiffrée en attente du choix de l'emplacement. */
    private var pendingExport: ByteArray? = null
    private var busy = false

    private val createDocument =
        registerForActivityResult(ActivityResultContracts.CreateDocument(MIME)) { uri -> onExportTarget(uri) }

    private val openDocument =
        registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri -> onRestoreSource(uri) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        NyxTheme.track(this)
        val root = NyxUi.root(this)
        root.addView(NyxUi.header(this, getString(R.string.backup_title)))
        content = NyxUi.MaxWidthLinearLayout(this, resources.getDimensionPixelSize(R.dimen.content_max_width)).apply {
            orientation = LinearLayout.VERTICAL
        }
        root.addView(
            ScrollView(this).apply {
                addView(
                    content,
                    FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT,
                        Gravity.CENTER_HORIZONTAL,
                    ),
                )
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
        )
        setContentView(root)
        build()
    }

    override fun onStart() {
        super.onStart()
        refresh()
        if (!busy && !(NyxCoffre.loaded && VaultRepo.isOpen)) VaultDialogs.unlock(this, null) { refresh() }
    }

    override fun onDestroy() {
        pendingExport = null
        io.shutdown()
        super.onDestroy()
    }

    private fun note(text: String, color: Int = R.color.nyx_dim): TextView = TextView(this).apply {
        this.text = text
        textSize = 14f
        setTextColor(NyxUi.color(this@BackupActivity, color))
        val pad = NyxUi.dp(this@BackupActivity, 16)
        setPadding(pad, pad / 2, pad, pad / 2)
    }

    private fun secretField(hint: Int): EditText = EditText(this).apply {
        setHint(hint)
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
        importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        setSingleLine(true)
        background = NyxTheme.fieldBackground(this@BackupActivity)
        setTextColor(NyxUi.color(this@BackupActivity, R.color.nyx_text))
        setHintTextColor(NyxUi.color(this@BackupActivity, R.color.nyx_dim))
        val pad = NyxUi.dp(this@BackupActivity, 14)
        setPadding(pad, 0, pad, 0)
    }

    private fun fieldParams(): LinearLayout.LayoutParams =
        LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, NyxUi.dp(this, 48)).apply {
            val m = NyxUi.dp(this@BackupActivity, 16)
            setMargins(m, m / 3, m, m / 3)
        }

    private fun button(label: Int, onClick: () -> Unit): MaterialButton = MaterialButton(this).apply {
        text = getString(label)
        isAllCaps = false
        NyxTheme.tint(this, NyxTheme.of(this@BackupActivity))
        setOnClickListener { onClick() }
    }

    private fun buttonParams(): LinearLayout.LayoutParams =
        LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            val m = NyxUi.dp(this@BackupActivity, 16)
            setMargins(m, m / 2, m, m / 2)
        }

    private fun build() {
        content.addView(note(getString(R.string.backup_intro)))
        content.addView(note(getString(R.string.backup_warning), R.color.nyx_error))

        content.addView(NyxUi.section(this, getString(R.string.backup_export_section)))
        history = CheckBox(this).apply {
            text = getString(R.string.backup_include_history)
            setTextColor(NyxUi.color(this@BackupActivity, R.color.nyx_text))
            NyxTheme.tint(this, NyxTheme.of(this@BackupActivity))
            val pad = NyxUi.dp(this@BackupActivity, 12)
            setPadding(pad, 0, pad, 0)
        }
        content.addView(history, buttonParams())
        passphrase = secretField(R.string.backup_passphrase_hint)
        content.addView(passphrase, fieldParams())
        confirm = secretField(R.string.backup_confirm_hint)
        content.addView(confirm, fieldParams())
        exportButton = button(R.string.backup_export) { startExport() }
        content.addView(exportButton, buttonParams())

        content.addView(NyxUi.section(this, getString(R.string.backup_restore_section)))
        content.addView(note(getString(R.string.backup_restore_desc)))
        restoreButton = button(R.string.backup_restore) { if (!busy) openDocument.launch(arrayOf("*/*")) }
        content.addView(restoreButton, buttonParams())

        status = note("")
        content.addView(status)
    }

    private fun refresh() {
        val open = NyxCoffre.loaded && VaultRepo.isOpen
        exportButton.isEnabled = open && !busy
        restoreButton.isEnabled = open && !busy
        passphrase.isEnabled = open && !busy
        confirm.isEnabled = open && !busy
        if (!open && !busy) setStatus(getString(R.string.vault_locked), R.color.nyx_dim)
    }

    private fun setStatus(text: String, color: Int = R.color.nyx_dim) {
        status.text = text
        status.setTextColor(NyxUi.color(this, color))
    }

    private fun setBusy(on: Boolean, message: String = "") {
        busy = on
        setStatus(message)
        refresh()
    }

    private fun <T> background(work: () -> T, done: (T) -> Unit) {
        io.execute {
            val result = work()
            main.post { if (!isFinishing && !isDestroyed) done(result) }
        }
    }

    // ── Export ───────────────────────────────────────────────────────────

    private fun startExport() {
        if (busy || !VaultRepo.isOpen) return
        val p = passphrase.text.toString()
        val c = confirm.text.toString()
        val error = NyxCoffre.backupCheck(p, c).orEmpty()
        if (error.isNotEmpty()) {
            setStatus(error, R.color.nyx_error)
            return
        }
        // Les champs sont vidés tout de suite : la phrase de passe ne vit
        // plus que le temps du chiffrement.
        passphrase.text.clear()
        confirm.text.clear()
        val withHistory = history.isChecked
        setBusy(true, getString(R.string.backup_exporting))
        background({ NyxCoffre.backupExport(p, c, withHistory) }) { bytes ->
            setBusy(false)
            if (bytes == null) {
                setStatus(getString(R.string.backup_export_failed), R.color.nyx_error)
                return@background
            }
            pendingExport = bytes
            createDocument.launch(NyxCoffre.backupFileName() ?: "nyx-sauvegarde.nyxbak")
        }
    }

    private fun onExportTarget(uri: Uri?) {
        val bytes = pendingExport
        pendingExport = null
        if (uri == null) return
        if (bytes == null) {
            setStatus(getString(R.string.backup_lost), R.color.nyx_error)
            return
        }
        val resolver = contentResolver
        setBusy(true, getString(R.string.backup_exporting))
        background({
            try {
                resolver.openOutputStream(uri, "wt")?.use { it.write(bytes) } != null
            } catch (e: IOException) {
                Log.w(TAG, "Écriture de la sauvegarde", e)
                false
            } catch (e: SecurityException) {
                Log.w(TAG, "Écriture de la sauvegarde refusée", e)
                false
            }
        }) { ok ->
            setBusy(false)
            if (ok) {
                val name = uri.lastPathSegment?.substringAfterLast('/') ?: NyxCoffre.backupFileName().orEmpty()
                setStatus(getString(R.string.backup_exported, name))
                NyxToast.show(this, getString(R.string.backup_exported, name))
            } else {
                setStatus(getString(R.string.backup_write_failed), R.color.nyx_error)
            }
        }
    }

    // ── Restauration ─────────────────────────────────────────────────────

    private fun onRestoreSource(uri: Uri?) {
        if (uri == null || busy) return
        val resolver = contentResolver
        setBusy(true)
        background({
            try {
                resolver.openInputStream(uri)?.use { input ->
                    val out = ByteArrayOutputStream()
                    val buf = ByteArray(64 * 1024)
                    var total = 0L
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        total += n
                        if (total > MAX_FILE_BYTES) return@use TOO_LARGE
                        out.write(buf, 0, n)
                    }
                    out.toByteArray()
                }
            } catch (e: IOException) {
                Log.w(TAG, "Lecture de la sauvegarde", e)
                null
            } catch (e: SecurityException) {
                Log.w(TAG, "Lecture de la sauvegarde refusée", e)
                null
            }
        }) { data ->
            setBusy(false)
            when {
                data == null -> setStatus(getString(R.string.backup_read_failed), R.color.nyx_error)
                data === TOO_LARGE -> setStatus(getString(R.string.backup_too_large), R.color.nyx_error)
                else -> askRestorePassphrase(data)
            }
        }
    }

    private fun askRestorePassphrase(data: ByteArray) {
        val pad = NyxUi.dp(this, 20)
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad / 2, pad, 0)
        }
        box.addView(TextView(this).apply {
            text = getString(R.string.backup_warning)
            setTextColor(NyxUi.color(this@BackupActivity, R.color.nyx_dim))
            setPadding(0, 0, 0, pad / 2)
        })
        val field = EditText(this).apply {
            setHint(R.string.backup_passphrase_hint)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            setSingleLine(true)
            setTextColor(NyxUi.color(this@BackupActivity, R.color.nyx_text))
            setHintTextColor(NyxUi.color(this@BackupActivity, R.color.nyx_dim))
        }
        box.addView(field)
        NyxTheme.dialog(this)
            .setTitle(R.string.backup_restore_title)
            .setView(box)
            .setPositiveButton(R.string.backup_restore) { _, _ ->
                val p = field.text.toString()
                field.text.clear()
                restore(data, p)
            }
            .setNegativeButton(R.string.cancel) { _, _ -> field.text.clear() }
            .show()
    }

    private fun restore(data: ByteArray, p: String) {
        if (busy || !VaultRepo.isOpen) return
        setBusy(true, getString(R.string.backup_restoring))
        background({ NyxCoffre.backupRestore(data, p) }) { json ->
            setBusy(false)
            val (ok, message) = try {
                val o = JSONObject(json ?: "{}")
                o.optBoolean("ok") to o.optString("message")
            } catch (e: JSONException) {
                false to ""
            }
            val text = message.ifEmpty { getString(R.string.backup_read_failed) }
            setStatus(text, if (ok) R.color.nyx_dim else R.color.nyx_error)
            NyxTheme.dialog(this)
                .setTitle(R.string.backup_result_title)
                .setMessage(text)
                .setPositiveButton(android.R.string.ok, null)
                .show()
        }
    }

    private companion object {
        const val TAG = "NyxBackup"
        const val MIME = "application/octet-stream"
        /** = `vault::backup::MAX_FILE_BYTES` (256 Mio). */
        const val MAX_FILE_BYTES = 256L * 1024 * 1024
        /** Marqueur « fichier trop gros » (comparé par identité). */
        val TOO_LARGE = ByteArray(0)
    }
}
