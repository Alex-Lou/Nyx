package io.nyx.browser

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.net.Uri
import android.speech.RecognizerIntent
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.widget.doAfterTextChanged
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.button.MaterialButton
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanIntentResult
import com.journeyapps.barcodescanner.ScanOptions
import org.json.JSONException
import org.json.JSONObject

/**
 * Barre d'adresse : recherche vocale et scan de code QR. Deux petites
 * icônes au bout du champ, seulement quand il a le focus et qu'il est vide.
 *
 * - Micro : `RecognizerIntent.ACTION_RECOGNIZE_SPEECH` (reconnaissance
 *   hors ligne préférée) ; icône masquée si aucun service de
 *   reconnaissance n'est installé. Le texte reconnu passe par la saisie
 *   normale de la barre ([bind] : `onInput`).
 * - QR : le lecteur ZXing embarqué déjà utilisé pour l'appairage
 *   ([DevicesActivity]), aucune dépendance de plus. Rien n'est jamais
 *   ouvert d'office : un lien http(s) est d'abord montré en entier avec
 *   l'avis de NyxGuard (malveillance, hameçonnage, sosie…) puis
 *   « Ouvrir » ; un autre texte propose « Rechercher » / « Copier ».
 *
 * Instance créée en initialiseur de propriété de l'activité (les
 * `registerForActivityResult` doivent précéder `onStart`) : le
 * constructeur ne touche à AUCUNE méthode de Context ; tout le reste
 * attend [bind], appelé depuis `onCreate`.
 */
class VoiceQr(private val activity: AppCompatActivity) {

    private var address: EditText? = null
    private var onInput: ((String) -> Unit)? = null
    private var icons: LinearLayout? = null
    private var micButton: ImageButton? = null
    private var qrButton: ImageButton? = null
    private var shown = false
    /** `paddingEnd` du champ avant l'affichage des icônes. */
    private var basePaddingEnd = 0
    private var sheet: BottomSheetDialog? = null

    private val voiceLauncher =
        activity.registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            if (result.resultCode != Activity.RESULT_OK) return@registerForActivityResult
            val text = result.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)
                ?.firstOrNull { it.isNotBlank() }
                ?.trim()
                ?: return@registerForActivityResult
            onInput?.invoke(text.take(MAX_TEXT))
        }

    private val scanLauncher =
        activity.registerForActivityResult(ScanContract()) { result: ScanIntentResult ->
            val text = result.contents
            if (text.isNullOrBlank()) return@registerForActivityResult
            onScanned(text)
        }

    private val cameraLauncher =
        activity.registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            if (granted) launchScan() else NyxToast.show(activity, R.string.qr_camera_denied, long = true)
        }

    /** Un service de reconnaissance vocale répond-il ? Lu une fois, au premier affichage. */
    private val canRecognize: Boolean by lazy {
        try {
            @Suppress("DEPRECATION")
            activity.packageManager.queryIntentActivities(
                Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH),
                PackageManager.MATCH_DEFAULT_ONLY,
            ).isNotEmpty()
        } catch (e: RuntimeException) {
            false
        }
    }

    private val hasCamera: Boolean by lazy {
        activity.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)
    }

    // ── Barre d'adresse ──────────────────────────────────────────────────

    /**
     * Pose les icônes au bout de [field] (`onCreate`, après la mise en place
     * des écouteurs de la barre). Le champ est glissé dans un cadre qui
     * reprend ses paramètres de mise en page, à la même place.
     */
    fun bind(field: EditText, onInput: (String) -> Unit) {
        this.onInput = onInput
        address = field
        val parent = field.parent as? ViewGroup ?: return
        val index = parent.indexOfChild(field)
        val params = field.layoutParams
        val frame = FrameLayout(activity)
        parent.removeViewAt(index)
        frame.addView(field, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        parent.addView(frame, index, params)

        val size = dp(34)
        val row = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPaddingRelative(0, 0, dp(4), 0)
            visibility = View.GONE
        }
        micButton = iconButton(R.drawable.ic_mic, R.string.cd_voice_search) { startVoice() }
        qrButton = iconButton(R.drawable.ic_qr, R.string.cd_qr_scan) { startScan() }
        row.addView(micButton, LinearLayout.LayoutParams(size, size))
        row.addView(qrButton, LinearLayout.LayoutParams(size, size))
        frame.addView(
            row,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
                Gravity.END or Gravity.CENTER_VERTICAL,
            ),
        )
        icons = row

        // Écouteur de focus existant (barre, suggestions) conservé.
        val previous = field.onFocusChangeListener
        field.setOnFocusChangeListener { v, hasFocus ->
            previous?.onFocusChange(v, hasFocus)
            refresh()
        }
        field.doAfterTextChanged { refresh() }
    }

    /** Icônes visibles : champ actif et vide (et au moins une action possible). */
    fun refresh() {
        val field = address ?: return
        val row = icons ?: return
        val wanted = field.hasFocus() && field.text.isNullOrEmpty()
        val mic = wanted && canRecognize
        val qr = wanted && hasCamera
        micButton?.visibility = if (mic) View.VISIBLE else View.GONE
        qrButton?.visibility = if (qr) View.VISIBLE else View.GONE
        val show = mic || qr
        if (show == shown) return
        shown = show
        if (show) {
            tint()
            basePaddingEnd = field.paddingEnd
            val count = (if (mic) 1 else 0) + (if (qr) 1 else 0)
            field.setPaddingRelative(field.paddingStart, field.paddingTop, dp(34) * count + dp(6), field.paddingBottom)
            row.visibility = View.VISIBLE
        } else {
            row.visibility = View.GONE
            field.setPaddingRelative(field.paddingStart, field.paddingTop, basePaddingEnd, field.paddingBottom)
        }
    }

    private fun tint() {
        val color = ColorStateList.valueOf(NyxTheme.of(activity).icon)
        micButton?.imageTintList = color
        qrButton?.imageTintList = color
    }

    private fun iconButton(icon: Int, description: Int, onClick: () -> Unit): ImageButton =
        ImageButton(activity).apply {
            setImageResource(icon)
            contentDescription = activity.getString(description)
            setBackgroundResource(android.R.color.transparent)
            scaleType = android.widget.ImageView.ScaleType.CENTER_INSIDE
            val pad = dp(7)
            setPadding(pad, pad, pad, pad)
            alpha = 0.85f
            setOnClickListener { onClick() }
        }

    private fun dp(value: Int): Int = (value * activity.resources.displayMetrics.density + 0.5f).toInt()

    // ── Micro ────────────────────────────────────────────────────────────

    /** Micro (aussi depuis le widget / la carte WuOS). */
    fun startVoice() {
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
            .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_WEB_SEARCH)
            .putExtra(RecognizerIntent.EXTRA_PROMPT, activity.getString(R.string.voice_prompt))
            .putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 1)
            // Vie privée : reconnaissance sur l'appareil quand le service le permet.
            .putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)
        try {
            voiceLauncher.launch(intent)
        } catch (e: ActivityNotFoundException) {
            micButton?.visibility = View.GONE
        }
    }

    // ── Code QR ──────────────────────────────────────────────────────────

    /** Scan QR (aussi depuis le widget / la carte WuOS) : fiche de vérification, jamais d'ouverture directe. */
    fun startScan() {
        if (ContextCompat.checkSelfPermission(activity, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            launchScan()
        } else {
            cameraLauncher.launch(Manifest.permission.CAMERA)
        }
    }

    private fun launchScan() {
        val options = ScanOptions()
            .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
            .setPrompt(activity.getString(R.string.qr_scan_prompt))
            .setBeepEnabled(false)
            .setOrientationLocked(false)
        try {
            scanLauncher.launch(options)
        } catch (e: RuntimeException) {
            NyxToast.show(activity, R.string.qr_scan_unavailable)
        }
    }

    /**
     * Contenu lu : lien http(s) (ou adresse nue que la barre ouvrirait
     * comme un site) → feuille « Lien scanné » ; sinon « Texte scanné ».
     */
    private fun onScanned(raw: String) {
        if (activity.isFinishing || activity.isDestroyed) return
        val text = raw.trim().take(MAX_TEXT)
        if (text.isEmpty()) return
        val scheme = Uri.parse(text).scheme?.lowercase()
        if ((scheme == "http" || scheme == "https") && !Uri.parse(text).host.isNullOrEmpty()) {
            showLink(text)
            return
        }
        val resolved = NyxCore.safeResolveInput(text)
        val bareSite = !text.contains(' ') && (resolved == "https://$text" || resolved == "http://$text")
        if (bareSite) showLink(resolved) else showText(text)
    }

    private fun showLink(url: String) {
        val p = NyxTheme.of(activity)
        val column = sheetColumn()
        column.addView(title(R.string.qr_url_title, p))
        column.addView(TextView(activity).apply {
            text = url
            textSize = 14f
            typeface = Typeface.MONOSPACE
            setTextColor(p.text)
            setTextIsSelectable(true)
            setPadding(0, dp(4), 0, dp(12))
        })
        val verdict = verdictOf(url)
        column.addView(TextView(activity).apply {
            text = verdict.text
            textSize = 14f
            setTextColor(
                when {
                    verdict.danger -> p.danger
                    verdict.checked -> p.accent
                    else -> p.muted
                },
            )
            NyxTheme.font(this, p, bold = verdict.danger)
            setPadding(0, 0, 0, dp(6))
        })
        column.addView(note(activity.getString(R.string.qr_never_auto), p))
        val buttons = buttonRow()
        if (!verdict.hardBlock) {
            buttons.addView(primary(R.string.qr_open, p) { open(url) })
        }
        buttons.addView(NyxUi.textButton(activity, activity.getString(R.string.qr_copy)) { copy(url) })
        buttons.addView(NyxUi.textButton(activity, activity.getString(R.string.cancel)) { sheet?.dismiss() })
        column.addView(buttons)
        show(column)
    }

    private fun showText(text: String) {
        val p = NyxTheme.of(activity)
        val column = sheetColumn()
        column.addView(title(R.string.qr_text_title, p))
        column.addView(TextView(activity).apply {
            this.text = text
            textSize = 15f
            setTextColor(p.text)
            setTextIsSelectable(true)
            NyxTheme.font(this, p)
            setPadding(0, dp(4), 0, dp(12))
        })
        val buttons = buttonRow()
        buttons.addView(primary(R.string.qr_search, p) { open(text) })
        buttons.addView(NyxUi.textButton(activity, activity.getString(R.string.qr_copy)) { copy(text) })
        buttons.addView(NyxUi.textButton(activity, activity.getString(R.string.cancel)) { sheet?.dismiss() })
        column.addView(buttons)
        show(column)
    }

    /** Avis de NyxGuard pour [url] (calculé en Rust). */
    private class Verdict(val text: String, val danger: Boolean, val checked: Boolean, val hardBlock: Boolean)

    private fun verdictOf(url: String): Verdict {
        if (!NyxCore.loaded) return Verdict(activity.getString(R.string.qr_verdict_unknown), false, false, false)
        val kind = NyxCore.guardCheckTyped(url).orEmpty()
        val host = Uri.parse(url).host.orEmpty()
        val text = when (kind) {
            "" -> return Verdict(activity.getString(R.string.qr_verdict_ok), false, true, false)
            "malware" -> activity.getString(R.string.qr_verdict_malware, host)
            "phishing" -> activity.getString(R.string.qr_verdict_phishing, host)
            "ip" -> activity.getString(R.string.qr_verdict_ip, host)
            "tld", "darkweb" -> activity.getString(R.string.qr_verdict_blocked, host)
            "lookalike" -> lookalikeText(url, host)
            else -> activity.getString(R.string.qr_verdict_other, host)
        }
        return Verdict(text, true, true, kind == "tld" || kind == "darkweb")
    }

    /** Sosie : adresse réelle (ASCII / punycode) et raison. */
    private fun lookalikeText(url: String, host: String): String {
        val info = try {
            JSONObject(NyxCore.guardAlertJson(url, "lookalike").orEmpty())
        } catch (e: JSONException) {
            JSONObject()
        }
        val out = StringBuilder(activity.getString(R.string.qr_verdict_lookalike, info.optString("unicode", host)))
        out.append("\n").append(activity.getString(R.string.qr_verdict_real, info.optString("ascii", host)))
        val why = info.optString("why")
        if (why.isNotEmpty()) out.append("\n").append(activity.getString(R.string.qr_verdict_why, why))
        return out.toString()
    }

    /** Choix de l'utilisateur : saisie normale de la barre (NyxGuard compris). */
    private fun open(input: String) {
        sheet?.dismiss()
        onInput?.invoke(input)
    }

    private fun copy(text: String) {
        val clipboard = activity.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return
        clipboard.setPrimaryClip(ClipData.newPlainText("QR", text))
        NyxToast.show(activity, R.string.qr_copied)
        sheet?.dismiss()
    }

    // ── Feuille ──────────────────────────────────────────────────────────

    private fun sheetColumn(): LinearLayout = LinearLayout(activity).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(20), dp(8), dp(20), dp(16))
    }

    private fun title(res: Int, p: NyxPalette): TextView = TextView(activity).apply {
        text = activity.getString(res)
        textSize = 18f
        setTextColor(p.text)
        NyxTheme.font(this, p, bold = true)
        setPadding(0, 0, 0, dp(6))
    }

    private fun note(text: String, p: NyxPalette): TextView = TextView(activity).apply {
        this.text = text
        textSize = 12f
        setTextColor(p.muted)
        NyxTheme.font(this, p)
        setPadding(0, 0, 0, dp(10))
    }

    private fun buttonRow(): LinearLayout = LinearLayout(activity).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL or Gravity.END
    }

    private fun primary(label: Int, p: NyxPalette, onClick: () -> Unit): MaterialButton =
        MaterialButton(activity).apply {
            text = activity.getString(label)
            cornerRadius = dp(18)
            backgroundTintList = ColorStateList.valueOf(p.accent)
            setTextColor(p.onAccent)
            NyxTheme.font(this, p)
            setOnClickListener { onClick() }
        }

    private fun show(column: LinearLayout) {
        sheet?.dismiss()
        val scroll = ScrollView(activity).apply { addView(column) }
        // Refermée d'office à la destruction de l'écran (cf. NyxSheet).
        sheet = NyxSheet.show(activity, scroll)
    }

    private companion object {
        /** Texte reconnu ou scanné : borné. */
        const val MAX_TEXT = 4096
    }
}
