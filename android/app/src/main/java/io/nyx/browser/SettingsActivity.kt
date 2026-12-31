package io.nyx.browser

import android.content.Intent
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.widget.SwitchCompat
import com.google.android.material.button.MaterialButton
import java.text.NumberFormat
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Réglages Android, persistés dans le coffre (clé `app_settings`, même
 * format que Windows et le desktop) : moteur de recherche, page d'accueil,
 * bloqueur, enregistrement des mots de passe, mot de passe principal,
 * accès aux appareils liés ([DevicesActivity]). Hors coffre (préférences
 * locales, jamais synchronisées) : Version ordinateur par défaut et
 * applis web installées ([WebAppStore]), mises à jour intégrées
 * ([UpdateChecker]), animation d'ouverture ([SplashPrefs]).
 * Chaque changement est enregistré aussitôt ; Rust l'applique à la barre
 * d'adresse et au bloqueur.
 *
 * Rangement : catégories repliables ([ReglagesAccordion], identifiants de
 * `nyx_core::reglages`), « Mises à jour » en tête et la carte « Mettre à
 * jour » au-dessus de tout ; recherche en haut ([ReglagesSearch]). Chaque
 * réglage de l'index est relié à sa vue par [anchor] (vérifié par un test
 * Rust).
 */
class SettingsActivity : AppCompatActivity() {

    /** Dialogue système « navigateur par défaut » : statut relu au retour. */
    private val defaultBrowserLauncher =
        registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { refreshDefaultBrowser() }
    private var defaultBrowserNote: TextView? = null
    private var defaultBrowserButton: TextView? = null

    private lateinit var content: LinearLayout
    private lateinit var scroll: ScrollView
    private var applying = false

    private lateinit var engines: RadioGroup
    private lateinit var home: EditText
    private lateinit var adblock: SwitchCompat
    private lateinit var savePasswords: SwitchCompat
    private lateinit var suggestRemote: SwitchCompat
    private lateinit var restoreTabs: SwitchCompat
    private lateinit var desktopDefault: SwitchCompat
    private lateinit var videoPip: SwitchCompat
    private lateinit var lecteur: SwitchCompat
    private lateinit var lecteurUnhide: TextView
    private lateinit var guard: GuardSettings
    private lateinit var accordion: ReglagesAccordion
    private lateinit var search: ReglagesSearch
    private lateinit var picker: SplashPicker

    /** Réglage de l'index (`nyx_core::reglages`) → sa vue. */
    private val anchors = LinkedHashMap<String, View>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Palette changée (WuOS ou réglage ci-dessous) : écran recréé.
        NyxTheme.track(this)
        val root = NyxUi.root(this)
        root.addView(NyxUi.header(this, getString(R.string.settings_title)))
        // Tablette : colonne centrée, largeur bornée (pas de lignes étirées).
        val maxWidth = resources.getDimensionPixelSize(R.dimen.content_max_width)
        content = NyxUi.MaxWidthLinearLayout(this, maxWidth).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, 0, 0, NyxUi.dp(this@SettingsActivity, 24))
        }
        scroll = ScrollView(this).apply {
            addView(
                content,
                FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                    Gravity.CENTER_HORIZONTAL,
                ),
            )
        }
        build()
        // Lien venu de WuOS (« Mots de passe ») : droit au coffre.
        if (intent?.action == ACTION_OPEN_PASSWORD_SETTINGS) {
            scroll.post { search.jump("coffre.capture", "coffre") }
        }
        // Recherche : hors défilement, toujours visible sous l'en-tête.
        root.addView(FrameLayout(this).apply {
            addView(
                NyxUi.MaxWidthLinearLayout(this@SettingsActivity, maxWidth).apply { addView(search.bar, matchWrap()) },
                FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER_HORIZONTAL),
            )
        })
        root.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        setContentView(root)
    }

    /** Réglages reçus d'un autre appareil : écran relu. */
    private val onSynced: (SyncRepo.Last) -> Unit = { if (it.changed) refresh() }

    /** Vérification / téléchargement de mise à jour : section relue. */
    private val onUpdate: () -> Unit = {
        renderAbout()
        refreshSummaries()
    }

    /** Listes, niveau, compteur NyxGuard : résumé relu. */
    private val onGuard: () -> Unit = { refreshSummaries() }

    override fun onStart() {
        super.onStart()
        SyncRepo.addListener(onSynced)
        NyxGuardAndroid.addListener(guard.listener)
        NyxGuardAndroid.addListener(onGuard)
        UpdateChecker.addListener(onUpdate)
        refresh()
        search.refresh()
    }

    override fun onStop() {
        SyncRepo.removeListener(onSynced)
        NyxGuardAndroid.removeListener(guard.listener)
        NyxGuardAndroid.removeListener(onGuard)
        UpdateChecker.removeListener(onUpdate)
        // Aperçu de l'animation : WebView détruite dès que l'écran est caché.
        picker.release()
        super.onStop()
    }

    override fun onDestroy() {
        search.release()
        picker.release()
        super.onDestroy()
    }

    override fun onPause() {
        saveHome()
        super.onPause()
    }

    private fun matchWrap() =
        LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)

    /** Relie [view] aux réglages [ids] de l'index (recherche). */
    private fun <V : View> anchor(view: V, vararg ids: String): V {
        for (id in ids) anchors[id] = view
        return view
    }

    /** Bloc vertical relié à [ids], ajouté à [parent]. */
    private fun block(parent: LinearLayout, vararg ids: String): LinearLayout {
        val box = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        parent.addView(anchor(box, *ids), matchWrap())
        return box
    }

    private fun build() {
        // Carte « Mettre à jour » : hors catégories, au-dessus de tout,
        // seulement quand une version attend.
        content.addView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            tag = UPDATE_TOP_TAG
            visibility = View.GONE
        })
        accordion = ReglagesAccordion(this, content)
        search = ReglagesSearch(this, accordion, anchors, scroll, content)
        picker = SplashPicker(this) { refreshSummaries() }
        content.addView(search.results, matchWrap().apply {
            val m = NyxUi.dp(this@SettingsActivity, 12)
            setMargins(m, 0, m, m / 2)
        })

        buildUpdates(accordion.add("maj", R.string.reglages_cat_maj, R.drawable.ic_reglages_maj))
        buildAppearance(accordion.add("apparence", R.string.reglages_cat_apparence, R.drawable.ic_reglages_apparence))
        buildNavigation(accordion.add("navigation", R.string.reglages_cat_navigation, R.drawable.ic_reglages_navigation))
        buildPrivacy(accordion.add("confidentialite", R.string.reglages_cat_confidentialite, R.drawable.ic_reglages_confidentialite))
        buildVault(accordion.add("coffre", R.string.reglages_cat_coffre, R.drawable.ic_reglages_coffre))

        val devices = accordion.add("appareils", R.string.reglages_cat_appareils, R.drawable.ic_reglages_appareils)
        devices.addView(anchor(
            linkRow(R.string.settings_linked_devices, R.string.settings_linked_devices_desc) {
                startActivity(Intent(this, DevicesActivity::class.java))
            },
            "appareils.lies",
        ))

        val downloads = accordion.add("telechargements", R.string.reglages_cat_telechargements, R.drawable.ic_reglages_telechargements)
        downloads.addView(anchor(
            linkRow(R.string.reglages_downloads_row, R.string.reglages_downloads_row_desc) {
                startActivity(Intent(this, DownloadsActivity::class.java))
            },
            "telechargements.liste",
        ))

        // Journal de diagnostic : mode détaillé, afficher, partager, effacer.
        NyxLogSettings.build(this, block(accordion.add("aide", R.string.reglages_cat_aide, R.drawable.ic_reglages_aide), "aide.journal"))

        val about = accordion.add("apropos", R.string.reglages_cat_apropos, R.drawable.ic_reglages_apropos)
        about.addView(anchor(
            NyxUi.row(this).apply {
                addView(
                    NyxUi.twoLines(this@SettingsActivity, getString(R.string.settings_version), UpdateChecker.currentVersion(this@SettingsActivity)),
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
            },
            "apropos.version",
        ))
        about.addView(noteView(getString(R.string.reglages_about_tagline)))

        // Mise à jour en attente : « Mises à jour » ouverte d'office.
        accordion.restore(forced = if (updatePending()) "maj" else null)
    }

    /** Vérification automatique, état, « Vérifier maintenant » (renderAbout). */
    private fun buildUpdates(body: LinearLayout) {
        body.addView(anchor(
            LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                tag = ABOUT_TAG
            },
            "maj.auto", "maj.etat",
        ))
    }

    /** Animation d'ouverture, WuOS, sites assombris, raccourcis de l'accueil. */
    private fun buildAppearance(body: LinearLayout) {
        body.addView(anchor(picker.build(), "apparence.splash"))
        val pad = NyxUi.dp(this, 16)
        val installed = WuLook.installed
        val wuos = block(body, "apparence.wuos")
        wuos.addView(
            SwitchCompat(this).apply {
                text = getString(R.string.settings_follow_wuos)
                textSize = 15f
                setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_text))
                setPadding(pad, pad / 2, pad, 0)
                isEnabled = installed
                isChecked = installed && NyxTheme.followPref(this@SettingsActivity)
                NyxTheme.tint(this, NyxTheme.of(this@SettingsActivity))
                setOnCheckedChangeListener { _, checked ->
                    if (installed) NyxTheme.setFollow(this@SettingsActivity, checked)
                }
            },
            matchWrap(),
        )
        val theme = NyxTheme.wuState(this)?.palette?.theme.orEmpty()
        val desc = when {
            !installed -> getString(R.string.settings_follow_wuos_absent)
            theme.isNotEmpty() -> getString(R.string.settings_follow_wuos_named, theme)
            else -> getString(R.string.settings_follow_wuos_desc)
        }
        wuos.addView(noteView(desc))
        body.addView(anchor(SiteDarkening.settingsView(this), "apparence.sombre"))
        ComfortSettings.buildShortcuts(this, block(body, "apparence.raccourcis"))
    }

    /** Moteur, accueil, onglets, version ordinateur, vidéo, barre, gestes, données, applis web. */
    private fun buildNavigation(body: LinearLayout) {
        val pad = NyxUi.dp(this, 16)
        val defaultBox = block(body, "navigation.defaut")
        defaultBox.addView(NyxUi.section(this, getString(R.string.settings_default_browser)))
        defaultBrowserNote = noteView("").also { defaultBox.addView(it) }
        defaultBrowserButton = NyxUi.textButton(this, getString(R.string.settings_default_browser_set)) {
            runCatching { defaultBrowserLauncher.launch(DefaultBrowser.requestIntent(this)) }
                .onFailure { runCatching { startActivity(android.content.Intent(android.provider.Settings.ACTION_SETTINGS)) } }
        }.also { defaultBox.addView(it) }
        refreshDefaultBrowser()
        val engineBox = block(body, "navigation.moteur")
        engineBox.addView(NyxUi.section(this, getString(R.string.settings_search)))
        engines = RadioGroup(this).apply {
            setPadding(pad, 0, pad, 0)
            for ((id, label) in ENGINES) {
                addView(RadioButton(this@SettingsActivity).apply {
                    text = label
                    tag = id
                    this.id = View.generateViewId()
                    setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_text))
                    NyxTheme.tint(this, NyxTheme.of(this@SettingsActivity))
                })
            }
            setOnCheckedChangeListener { _, _ ->
                save()
                refreshSummaries()
            }
        }
        engineBox.addView(engines)

        val homeBox = block(body, "navigation.accueil")
        homeBox.addView(NyxUi.section(this, getString(R.string.settings_home)))
        home = EditText(this).apply {
            setHint(R.string.settings_home_hint)
            setSingleLine(true)
            inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_VARIATION_URI
            imeOptions = EditorInfo.IME_ACTION_DONE
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            background = NyxTheme.fieldBackground(context)
            setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_text))
            setHintTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_dim))
            setPadding(pad, 0, pad, 0)
            setOnEditorActionListener { _, action, _ ->
                if (action == EditorInfo.IME_ACTION_DONE) saveHome()
                false
            }
            setOnFocusChangeListener { _, focused -> if (!focused) saveHome() }
        }
        homeBox.addView(
            home,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, NyxUi.dp(this, 44)).apply {
                setMargins(pad, 0, pad, pad / 2)
            },
        )

        // « Retrouver ses onglets » (TabSession) : actif par défaut.
        val tabsBox = block(body, "navigation.onglets")
        restoreTabs = switchView(R.string.settings_restore_tabs) { checked ->
            TabSession.setEnabled(this, checked)
            refreshSummaries()
        }
        tabsBox.addView(restoreTabs, matchWrap())
        tabsBox.addView(noteView(getString(R.string.settings_restore_tabs_desc)))

        val desktopBox = block(body, "navigation.ordinateur")
        desktopDefault = switchView(R.string.settings_desktop_default) { checked -> DesktopMode.setDefault(this, checked) }
        desktopBox.addView(desktopDefault, matchWrap())
        desktopBox.addView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            tag = DESKTOP_TAG
        })

        val pipBox = block(body, "navigation.pip")
        videoPip = switchView(R.string.settings_video_pip) { checked -> VideoPip.setEnabled(this, checked) }
        pipBox.addView(videoPip, matchWrap())
        pipBox.addView(noteView(getString(R.string.settings_video_pip_desc)))

        // Lecteur Nyx (cf. LecteurNyx) : actif par défaut ; sites masqués d'un glissement.
        val lecteurBox = block(body, "navigation.lecteur")
        lecteur = switchView(R.string.settings_lecteur) { checked -> LecteurNyx.setEnabled(this, checked) }
        lecteurBox.addView(lecteur, matchWrap())
        lecteurBox.addView(noteView(getString(R.string.settings_lecteur_desc)))
        lecteurUnhide = NyxUi.textButton(this, "") {
            LecteurNyx.clearHidden(this)
            renderLecteurHidden()
            NyxToast.show(this, R.string.settings_lecteur_unhidden)
        }
        lecteurBox.addView(lecteurUnhide)

        // Confort : barre d'adresse et gestes (ComfortSettings).
        ComfortSettings.buildToolbar(this, block(body, "navigation.barre"))
        ComfortSettings.buildGestures(this, block(body, "navigation.gestes"))
        // Économie de données : images au toucher (cf. DataSaver).
        body.addView(anchor(DataSaver.settingsView(this), "navigation.economie"))

        val appsBox = block(body, "navigation.applis")
        appsBox.addView(NyxUi.section(this, getString(R.string.settings_webapps)))
        appsBox.addView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            tag = APPS_TAG
        })
    }

    /** NyxGuard, pays bloqués, protections toujours actives, suggestions. */
    private fun buildPrivacy(body: LinearLayout) {
        adblock = switchView(R.string.settings_adblock) { _ ->
            save()
            refreshSummaries()
        }
        body.addView(anchor(adblock, "confidentialite.nyxguard"), matchWrap())
        // NyxGuard : niveau, listes, compteurs, pays bloqués, sites autorisés.
        guard = GuardSettings(this, intent.getIntExtra(GuardSettings.EXTRA_PAGE_BLOCKED, 0))
        guard.build(block(body, "confidentialite.niveau", "confidentialite.sites", "confidentialite.pays"))
        body.addView(anchor(noteView(getString(R.string.reglages_always_on)), "confidentialite.toujours"))
        // Suggestions DuckDuckGo (préférence locale, coupée par défaut).
        val suggestBox = block(body, "confidentialite.suggestions")
        suggestRemote = switchView(R.string.settings_suggest_remote) { checked -> Suggestions.setRemoteEnabled(this, checked) }
        suggestBox.addView(suggestRemote, matchWrap())
        suggestBox.addView(noteView(getString(R.string.settings_suggest_remote_desc)))
    }

    /** Mot de passe principal, capture, mots de passe, adresses, sauvegarde, import. */
    private fun buildVault(body: LinearLayout) {
        val masterBox = block(body, "coffre.principal")
        masterBox.addView(NyxUi.section(this, getString(R.string.settings_master)))
        masterBox.addView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            tag = MASTER_TAG
        })
        savePasswords = switchView(R.string.settings_save_passwords) { _ -> save() }
        body.addView(anchor(savePasswords, "coffre.capture"), matchWrap())
        body.addView(anchor(
            linkRow(R.string.reglages_passwords_row, R.string.reglages_passwords_row_desc) {
                openLibrary(LibraryActivity.MODE_PASSWORDS)
            },
            "coffre.liste",
        ))
        if (WuosPasswords.canReceive(this)) {
            body.addView(anchor(
                linkRow(R.string.wuos_pw_row, R.string.wuos_pw_row_desc) { sendPasswordsToWuos() },
                "coffre.wuos",
            ))
        }
        body.addView(anchor(
            linkRow(R.string.reglages_addresses_row, R.string.reglages_addresses_row_desc) {
                openLibrary(LibraryActivity.MODE_ADDRESSES)
            },
            "coffre.adresses",
        ))
        // Sauvegarde du coffre (cf. BackupActivity).
        body.addView(anchor(
            linkRow(R.string.backup_export, R.string.backup_settings_desc) {
                startActivity(Intent(this, BackupActivity::class.java))
            },
            "coffre.sauvegarde",
        ))
        body.addView(anchor(
            linkRow(R.string.settings_import_passwords, R.string.settings_import_passwords_desc) {
                startActivity(Intent(this, PasswordImportActivity::class.java))
            },
            "coffre.import",
        ))
    }

    private fun openLibrary(mode: String) {
        startActivity(Intent(this, LibraryActivity::class.java).putExtra(LibraryActivity.EXTRA_MODE, mode))
    }

    /** Rangée cliquable deux lignes (ouvre un écran). */
    private fun linkRow(title: Int, subtitle: Int, onClick: () -> Unit): LinearLayout = NyxUi.row(this).apply {
        isClickable = true
        isFocusable = true
        setOnClickListener { onClick() }
        addView(
            NyxUi.twoLines(this@SettingsActivity, getString(title), getString(subtitle)),
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
    }

    /** Interrupteur ; [onChange] ignoré pendant [refresh]. */
    private fun switchView(label: Int, onChange: (Boolean) -> Unit): SwitchCompat = SwitchCompat(this).apply {
        text = getString(label)
        textSize = 15f
        setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_text))
        val pad = NyxUi.dp(this@SettingsActivity, 16)
        setPadding(pad, pad / 2, pad, pad / 2)
        NyxTheme.tint(this, NyxTheme.of(this@SettingsActivity))
        setOnCheckedChangeListener { _, checked -> if (!applying) onChange(checked) }
    }

    /** « Afficher à nouveau la pastille » : seulement s'il y a des sites masqués. */
    private fun renderLecteurHidden() {
        val n = LecteurNyx.hiddenCount(this)
        lecteurUnhide.visibility = if (n > 0) View.VISIBLE else View.GONE
        if (n > 0) lecteurUnhide.text = resources.getQuantityString(R.plurals.settings_lecteur_hidden, n, n)
    }

    /** Statut « navigateur par défaut » (relu au retour des Réglages Android). */
    private fun refreshDefaultBrowser() {
        val isDefault = DefaultBrowser.isDefault(this)
        defaultBrowserNote?.text = getString(
            if (isDefault) R.string.settings_default_browser_yes else R.string.settings_default_browser_no,
        )
        defaultBrowserButton?.visibility = if (isDefault) View.GONE else View.VISIBLE
    }

    override fun onResume() {
        super.onResume()
        refreshDefaultBrowser()
    }

    /** Explication atténuée sous un réglage. */
    private fun noteView(text: String): TextView = TextView(this).apply {
        this.text = text
        textSize = 13f
        setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_dim))
        val pad = NyxUi.dp(this@SettingsActivity, 16)
        setPadding(pad, 0, pad, pad / 2)
    }

    /** Recharge l'écran depuis le coffre. */
    private fun refresh() {
        val open = VaultRepo.isOpen
        val s = VaultRepo.settings()
        applying = true
        for (i in 0 until engines.childCount) {
            val b = engines.getChildAt(i) as RadioButton
            b.isChecked = b.tag == s.engine
            b.isEnabled = open
        }
        home.setText(if (s.home.startsWith("nyx://")) "" else s.home)
        home.isEnabled = open
        adblock.isChecked = s.adblock
        adblock.isEnabled = open
        savePasswords.isChecked = s.savePasswords
        savePasswords.isEnabled = open
        restoreTabs.isChecked = TabSession.enabled(this)
        suggestRemote.isChecked = Suggestions.remoteEnabled(this)
        desktopDefault.isChecked = DesktopMode.defaultOn(this)
        videoPip.isChecked = VideoPip.enabled(this)
        lecteur.isChecked = LecteurNyx.enabled(this)
        applying = false
        renderLecteurHidden()
        renderMaster(open, s.master)
        renderDesktop()
        renderApps()
        renderAbout()
        refreshSummaries()
    }

    // ── Résumés des catégories ───────────────────────────────────────────

    private fun refreshSummaries() {
        val version = UpdateChecker.currentVersion(this)
        val open = VaultRepo.isOpen
        val s = VaultRepo.settings()
        val update = UpdateChecker.state
        accordion.setSummary("maj", when {
            !UpdateChecker.enabled() -> getString(R.string.reglages_sum_maj_off, version)
            update is UpdateChecker.State.Available -> getString(R.string.reglages_sum_maj_available, update.release.version)
            UpdateChecker.autoCheck(this) -> getString(R.string.reglages_sum_maj_auto, version)
            else -> getString(R.string.reglages_sum_maj_manual, version)
        })
        val colors = getString(if (NyxTheme.of(this).following) R.string.reglages_sum_wuos else R.string.reglages_sum_nyx)
        accordion.setSummary("apparence", getString(R.string.reglages_sum_apparence, SplashPrefs.label(this, SplashPrefs.choice(this)), colors))
        val engine = ENGINES.firstOrNull { it.first == s.engine }?.second ?: ENGINES[0].second
        accordion.setSummary(
            "navigation",
            getString(if (TabSession.enabled(this)) R.string.reglages_sum_navigation_restore else R.string.reglages_sum_navigation_home, engine),
        )
        val level = getString(
            if (NyxGuardAndroid.level() == NyxGuardAndroid.LEVEL_STRICT) R.string.reglages_sum_guard_strict else R.string.reglages_sum_guard_standard,
        )
        accordion.setSummary(
            "confidentialite",
            if (open && !s.adblock) {
                getString(R.string.reglages_sum_guard_off)
            } else {
                getString(R.string.reglages_sum_guard, level, NumberFormat.getIntegerInstance().format(NyxGuardAndroid.total()))
            },
        )
        accordion.setSummary("coffre", if (!open) {
            getString(R.string.reglages_sum_coffre_locked)
        } else {
            val count = VaultRepo.logins().size
            val logins = resources.getQuantityString(R.plurals.reglages_sum_logins, count, count)
            getString(if (s.master) R.string.reglages_sum_coffre_master else R.string.reglages_sum_coffre_device, logins)
        })
        accordion.setSummary("appareils", getString(R.string.reglages_sum_appareils))
        accordion.setSummary("telechargements", getString(R.string.reglages_sum_telechargements))
        val until = NyxLog.detailedUntil()
        accordion.setSummary(
            "aide",
            if (until > 0L) {
                getString(R.string.reglages_sum_aide_detailed, SimpleDateFormat("dd/MM 'à' HH:mm", Locale.FRANCE).format(Date(until)))
            } else {
                getString(R.string.reglages_sum_aide_normal)
            },
        )
        accordion.setSummary("apropos", getString(R.string.reglages_sum_apropos, version))
    }

    private fun updatePending(): Boolean = UpdateChecker.enabled() && when (UpdateChecker.state) {
        is UpdateChecker.State.Available, is UpdateChecker.State.Failed,
        is UpdateChecker.State.Downloading, is UpdateChecker.State.Installing -> true
        else -> false
    }

    /**
     * Carte du haut : « Nyx vX est disponible » + « Mettre à jour » (ou la
     * progression), seulement quand une mise à jour attend.
     */
    private fun renderUpdateTop() {
        val box = content.findViewWithTag<LinearLayout>(UPDATE_TOP_TAG) ?: return
        box.removeAllViews()
        val s = UpdateChecker.state
        val text = when (s) {
            is UpdateChecker.State.Available -> getString(R.string.update_available, s.release.version)
            is UpdateChecker.State.Failed -> getString(R.string.menu_update_retry, s.release.version)
            is UpdateChecker.State.Downloading -> getString(R.string.update_downloading, s.release.version, s.percent)
            is UpdateChecker.State.Installing -> getString(R.string.update_installing, s.release.version)
            else -> null
        }
        if (text == null || !UpdateChecker.enabled()) {
            box.visibility = View.GONE
            return
        }
        val p = NyxTheme.of(this)
        val pad = NyxUi.dp(this, 16)
        box.visibility = View.VISIBLE
        val card = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = NyxTheme.rounded(this@SettingsActivity, p.raised, p.line, 18f)
            setPadding(pad, NyxUi.dp(this@SettingsActivity, 12), NyxUi.dp(this@SettingsActivity, 10), NyxUi.dp(this@SettingsActivity, 12))
        }
        card.addView(
            ImageView(this).apply {
                setImageResource(R.drawable.ic_update_alert)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            },
            LinearLayout.LayoutParams(NyxUi.dp(this, 22), NyxUi.dp(this, 22)).apply { marginEnd = NyxUi.dp(this@SettingsActivity, 12) },
        )
        card.addView(
            TextView(this).apply {
                this.text = text
                textSize = 15f
                setTextColor(p.text)
                NyxTheme.font(this, p)
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        if (s is UpdateChecker.State.Available || s is UpdateChecker.State.Failed) {
            card.addView(MaterialButton(this).apply {
                this.text = getString(R.string.update_install)
                cornerRadius = NyxUi.dp(this@SettingsActivity, 18)
                backgroundTintList = android.content.res.ColorStateList.valueOf(p.accent)
                setTextColor(p.onAccent)
                NyxTheme.font(this, p)
                setOnClickListener { UpdateChecker.startUpdate(this@SettingsActivity) }
            })
        }
        box.addView(
            card,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                setMargins(NyxUi.dp(this@SettingsActivity, 12), NyxUi.dp(this@SettingsActivity, 4), NyxUi.dp(this@SettingsActivity, 12), NyxUi.dp(this@SettingsActivity, 8))
            },
        )
    }

    /** « Vérifier les mises à jour », état, « Vérifier maintenant » (la version est dans « À propos »). */
    private fun renderAbout() {
        renderUpdateTop()
        val box = content.findViewWithTag<LinearLayout>(ABOUT_TAG) ?: return
        box.removeAllViews()
        val pad = NyxUi.dp(this, 16)
        val note: (String) -> TextView = { text ->
            TextView(this).apply {
                this.text = text
                textSize = 13f
                setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_dim))
                setPadding(pad, 0, pad, pad / 2)
            }
        }
        if (!UpdateChecker.enabled()) {
            box.addView(note(getString(R.string.settings_update_disabled)))
            return
        }
        box.addView(
            SwitchCompat(this).apply {
                text = getString(R.string.settings_update_auto)
                textSize = 15f
                setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_text))
                setPadding(pad, pad / 2, pad, 0)
                isChecked = UpdateChecker.autoCheck(this@SettingsActivity)
                NyxTheme.tint(this, NyxTheme.of(this@SettingsActivity))
                setOnCheckedChangeListener { _, checked ->
                    UpdateChecker.setAutoCheck(this@SettingsActivity, checked)
                    refreshSummaries()
                }
            },
            matchWrap(),
        )
        box.addView(note(getString(R.string.settings_update_auto_desc)))
        val status = when (val s = UpdateChecker.state) {
            is UpdateChecker.State.Checking -> getString(R.string.settings_update_checking)
            is UpdateChecker.State.Available -> getString(R.string.update_available, s.release.version)
            is UpdateChecker.State.Downloading -> getString(R.string.update_downloading, s.release.version, s.percent)
            is UpdateChecker.State.Installing -> getString(R.string.update_installing, s.release.version)
            is UpdateChecker.State.Failed -> getString(R.string.settings_update_failed, s.message)
            is UpdateChecker.State.Idle -> {
                val last = UpdateChecker.lastCheck(this)
                if (last <= 0L) {
                    getString(R.string.settings_update_never)
                } else {
                    val format = java.text.DateFormat.getDateTimeInstance(java.text.DateFormat.SHORT, java.text.DateFormat.SHORT)
                    getString(R.string.settings_update_last, format.format(java.util.Date(last)))
                }
            }
        }
        box.addView(note(status))
        val action = when (UpdateChecker.state) {
            // « Mettre à jour » : dans la carte tout en haut.
            is UpdateChecker.State.Available, is UpdateChecker.State.Failed -> null
            is UpdateChecker.State.Idle ->
                NyxUi.textButton(this, getString(R.string.settings_update_now)) {
                    UpdateChecker.checkNow(this, manual = true)
                }
            else -> null
        }
        if (action != null) box.addView(action.apply { gravity = Gravity.START })
    }

    /** Explication du défaut + oubli des choix retenus par site. */
    private fun renderDesktop() {
        val box = content.findViewWithTag<LinearLayout>(DESKTOP_TAG) ?: return
        box.removeAllViews()
        val pad = NyxUi.dp(this, 16)
        box.addView(TextView(this).apply {
            text = getString(
                if (DesktopMode.isTablet(this@SettingsActivity)) R.string.settings_desktop_tablet else R.string.settings_desktop_phone,
            )
            textSize = 13f
            setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_dim))
            setPadding(pad, 0, pad, 0)
        })
        val count = DesktopMode.rememberedCount(this)
        if (count > 0) {
            box.addView(
                NyxUi.textButton(this, resources.getQuantityString(R.plurals.settings_desktop_forget, count, count)) {
                    DesktopMode.forgetAll(this)
                    renderDesktop()
                }.apply { gravity = Gravity.START },
            )
        }
    }

    /** Applis web installées : Ouvrir / Désinstaller. */
    private fun renderApps() {
        val box = content.findViewWithTag<LinearLayout>(APPS_TAG) ?: return
        box.removeAllViews()
        val apps = WebAppStore.all(this)
        if (apps.isEmpty()) {
            box.addView(TextView(this).apply {
                text = getString(R.string.settings_webapps_empty)
                textSize = 13f
                setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_dim))
                val pad = NyxUi.dp(this@SettingsActivity, 16)
                setPadding(pad, 0, pad, pad / 2)
            })
            return
        }
        for (app in apps) {
            box.addView(NyxUi.row(this).apply {
                val size = NyxUi.dp(this@SettingsActivity, 36)
                addView(
                    ImageView(this@SettingsActivity).apply {
                        val icon = WebAppStore.loadIcon(this@SettingsActivity, app.id)
                        if (icon != null) setImageBitmap(icon) else setImageResource(R.mipmap.ic_launcher)
                        contentDescription = null
                    },
                    LinearLayout.LayoutParams(size, size).apply { marginEnd = NyxUi.dp(this@SettingsActivity, 12) },
                )
                addView(
                    NyxUi.twoLines(this@SettingsActivity, app.label, app.origin),
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
                addView(NyxUi.textButton(this@SettingsActivity, getString(R.string.webapp_open)) {
                    startActivity(WebAppStore.launchIntent(this@SettingsActivity, app.id))
                })
                addView(NyxUi.textButton(this@SettingsActivity, getString(R.string.webapp_uninstall)) {
                    NyxTheme.dialog(this@SettingsActivity)
                        .setTitle(getString(R.string.webapp_uninstall_title, app.label))
                        .setMessage(R.string.webapp_uninstall_message)
                        .setPositiveButton(R.string.webapp_uninstall) { _, _ ->
                            WebAppStore.uninstall(this@SettingsActivity, app.id)
                            renderApps()
                        }
                        .setNegativeButton(R.string.cancel, null)
                        .show()
                })
            })
        }
    }

    private fun renderMaster(open: Boolean, master: Boolean) {
        val box = content.findViewWithTag<LinearLayout>(MASTER_TAG) ?: return
        box.removeAllViews()
        if (!open) {
            box.addView(NyxUi.placeholder(this, getString(R.string.vault_locked)))
            box.addView(NyxUi.textButton(this, getString(R.string.vault_unlock_title)) {
                VaultDialogs.unlock(this, null) {
                    refresh()
                    search.refresh()
                }
            })
            return
        }
        val desc = getString(if (master) R.string.settings_master_on else R.string.settings_master_off)
        box.addView(TextView(this).apply {
            text = desc
            textSize = 13f
            setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_dim))
            val pad = NyxUi.dp(this@SettingsActivity, 16)
            setPadding(pad, 0, pad, 0)
        })
        val buttons = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(NyxUi.dp(this@SettingsActivity, 6), 0, 0, 0)
        }
        val done: () -> Unit = {
            NyxToast.show(this, R.string.settings_master_done)
            refresh()
        }
        if (master) {
            buttons.addView(NyxUi.textButton(this, getString(R.string.vault_change_master)) {
                VaultDialogs.changeMaster(this, done)
            })
            buttons.addView(NyxUi.textButton(this, getString(R.string.vault_remove_master)) {
                VaultDialogs.removeMaster(this, done)
            })
        } else {
            buttons.addView(NyxUi.textButton(this, getString(R.string.vault_set_master)) {
                VaultDialogs.setMaster(this, done)
            })
        }
        box.addView(buttons)
    }

    private fun selectedEngine(): String {
        val checked = engines.findViewById<RadioButton>(engines.checkedRadioButtonId)
        return checked?.tag as? String ?: "ddg"
    }

    private fun save() {
        if (applying || !VaultRepo.isOpen) return
        val err = VaultRepo.updateSettings(
            selectedEngine(),
            home.text.toString(),
            adblock.isChecked,
            savePasswords.isChecked,
        )
        if (err.isNotEmpty()) {
            NyxToast.show(this, err)
            refresh()
        }
    }

    /** Envoi unique des mots de passe à WuOS, puis choix : WuOS seul ou les deux. */
    private fun sendPasswordsToWuos() {
        NyxToast.show(this, R.string.wuos_pw_sending)
        Thread {
            val outcome = WuosPasswords.transfer(applicationContext)
            runOnUiThread {
                if (isFinishing || isDestroyed) return@runOnUiThread
                when (outcome) {
                    is WuosPasswords.Outcome.Sent -> NyxFeedback.success(window.decorView).also { NyxMessage.show(
                        this,
                        title = resources.getQuantityString(R.plurals.wuos_pw_sent, outcome.added, outcome.added),
                        text = getString(R.string.wuos_pw_sent_text),
                        more = getString(R.string.wuos_pw_sent_more),
                        primary = getString(R.string.wuos_pw_only_wuos),
                        onPrimary = {
                            savePasswords.isChecked = false
                            save()
                        },
                        secondary = getString(R.string.wuos_pw_keep_both),
                    ) }
                    is WuosPasswords.Outcome.Failed -> NyxMessage.show(
                        this,
                        title = getString(R.string.wuos_pw_failed),
                        text = getString(R.string.wuos_pw_failed_text),
                        details = outcome.reason,
                    )
                }
            }
        }.start()
    }

    private fun saveHome() {
        if (applying || !VaultRepo.isOpen) return
        val current = VaultRepo.settings().home
        val typed = home.text.toString().trim()
        val stored = if (current.startsWith("nyx://")) "" else current
        if (typed != stored) save()
    }

    companion object {
        /** Ouvre directement Paramètres › Coffre (contrat famille WuOS). */
        const val ACTION_OPEN_PASSWORD_SETTINGS = "io.nyx.action.OPEN_PASSWORD_SETTINGS"
        private const val MASTER_TAG = "master"
        const val DESKTOP_TAG = "desktop"
        const val APPS_TAG = "webapps"
        const val ABOUT_TAG = "about"
        const val UPDATE_TOP_TAG = "update-top"
        val ENGINES = listOf("ddg" to "DuckDuckGo", "brave" to "Brave Search", "ecosia" to "Ecosia")
    }
}
