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
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.widget.SwitchCompat
import com.google.android.material.button.MaterialButton

/**
 * Réglages Android, persistés dans le coffre (clé `app_settings`, même
 * format que Windows et le desktop) : moteur de recherche, page d'accueil,
 * bloqueur, enregistrement des mots de passe, mot de passe principal,
 * accès aux appareils liés ([DevicesActivity]). Hors coffre (préférences
 * locales, jamais synchronisées) : Version ordinateur par défaut et
 * applis web installées ([WebAppStore]), mises à jour intégrées
 * ([UpdateChecker], section « À propos »).
 * Chaque changement est enregistré aussitôt ; Rust l'applique à la barre
 * d'adresse et au bloqueur.
 */
class SettingsActivity : AppCompatActivity() {

    private lateinit var content: LinearLayout
    private var applying = false

    private lateinit var engines: RadioGroup
    private lateinit var home: EditText
    private lateinit var adblock: SwitchCompat
    private lateinit var savePasswords: SwitchCompat
    private lateinit var suggestRemote: SwitchCompat
    private lateinit var restoreTabs: SwitchCompat
    private lateinit var desktopDefault: SwitchCompat
    private lateinit var videoPip: SwitchCompat
    private lateinit var guard: GuardSettings

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Palette changée (WuOS ou réglage ci-dessous) : écran recréé.
        NyxTheme.track(this)
        val root = NyxUi.root(this)
        root.addView(NyxUi.header(this, getString(R.string.settings_title)))
        // Tablette : colonne centrée, largeur bornée (pas de lignes étirées).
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

    /** Réglages reçus d'un autre appareil : écran relu. */
    private val onSynced: (SyncRepo.Last) -> Unit = { if (it.changed) refresh() }

    /** Vérification / téléchargement de mise à jour : section relue. */
    private val onUpdate: () -> Unit = { renderAbout() }

    override fun onStart() {
        super.onStart()
        SyncRepo.addListener(onSynced)
        NyxGuardAndroid.addListener(guard.listener)
        UpdateChecker.addListener(onUpdate)
        refresh()
    }

    override fun onStop() {
        SyncRepo.removeListener(onSynced)
        NyxGuardAndroid.removeListener(guard.listener)
        UpdateChecker.removeListener(onUpdate)
        super.onStop()
    }

    override fun onPause() {
        saveHome()
        super.onPause()
    }

    private fun build() {
        val pad = NyxUi.dp(this, 16)

        // Mises à jour : toujours la première section, visible sans défiler.
        // Carte « Mettre à jour » quand une version attend, puis version,
        // vérification automatique et « Vérifier maintenant ».
        content.addView(NyxUi.section(this, getString(R.string.settings_updates)))
        content.addView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            tag = UPDATE_TOP_TAG
            visibility = View.GONE
        })
        content.addView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            tag = ABOUT_TAG
        })

        content.addView(NyxUi.section(this, getString(R.string.settings_search)))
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
            setOnCheckedChangeListener { _, _ -> save() }
        }
        content.addView(engines)

        content.addView(NyxUi.section(this, getString(R.string.settings_home)))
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
        content.addView(
            home,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, NyxUi.dp(this, 44)).apply {
                setMargins(pad, 0, pad, 0)
            },
        )

        content.addView(NyxUi.section(this, getString(R.string.settings_privacy)))
        adblock = addSwitch(getString(R.string.settings_adblock))
        savePasswords = addSwitch(getString(R.string.settings_save_passwords))
        // Suggestions DuckDuckGo (préférence locale, coupée par défaut).
        suggestRemote = SwitchCompat(this).apply {
            text = getString(R.string.settings_suggest_remote)
            textSize = 15f
            setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_text))
            setPadding(pad, pad / 2, pad, 0)
            NyxTheme.tint(this, NyxTheme.of(this@SettingsActivity))
            setOnCheckedChangeListener { _, checked ->
                if (!applying) Suggestions.setRemoteEnabled(this@SettingsActivity, checked)
            }
        }
        content.addView(suggestRemote, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(noteView(getString(R.string.settings_suggest_remote_desc)))

        // NyxGuard : niveau, listes, compteurs, sites autorisés.
        guard = GuardSettings(this, intent.getIntExtra(GuardSettings.EXTRA_PAGE_BLOCKED, 0))
        guard.build(content)

        buildAppearance()
        content.addView(SiteDarkening.settingsView(this))

        content.addView(NyxUi.section(this, getString(R.string.settings_browsing)))
        // « Retrouver ses onglets » (TabSession) : actif par défaut.
        restoreTabs = SwitchCompat(this).apply {
            text = getString(R.string.settings_restore_tabs)
            textSize = 15f
            setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_text))
            val pad = NyxUi.dp(this@SettingsActivity, 16)
            setPadding(pad, pad / 2, pad, 0)
            NyxTheme.tint(this, NyxTheme.of(this@SettingsActivity))
            setOnCheckedChangeListener { _, checked ->
                if (!applying) TabSession.setEnabled(this@SettingsActivity, checked)
            }
        }
        content.addView(restoreTabs, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(noteView(getString(R.string.settings_restore_tabs_desc)))

        desktopDefault = SwitchCompat(this).apply {
            text = getString(R.string.settings_desktop_default)
            textSize = 15f
            setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_text))
            val pad = NyxUi.dp(this@SettingsActivity, 16)
            setPadding(pad, pad / 2, pad, 0)
            NyxTheme.tint(this, NyxTheme.of(this@SettingsActivity))
            setOnCheckedChangeListener { _, checked ->
                if (!applying) DesktopMode.setDefault(this@SettingsActivity, checked)
            }
        }
        content.addView(desktopDefault, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            tag = DESKTOP_TAG
        })

        videoPip = SwitchCompat(this).apply {
            text = getString(R.string.settings_video_pip)
            textSize = 15f
            setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_text))
            val pad = NyxUi.dp(this@SettingsActivity, 16)
            setPadding(pad, pad, pad, 0)
            NyxTheme.tint(this, NyxTheme.of(this@SettingsActivity))
            setOnCheckedChangeListener { _, checked ->
                if (!applying) VideoPip.setEnabled(this@SettingsActivity, checked)
            }
        }
        content.addView(videoPip, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        content.addView(TextView(this).apply {
            text = getString(R.string.settings_video_pip_desc)
            textSize = 13f
            setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_dim))
            val pad = NyxUi.dp(this@SettingsActivity, 16)
            setPadding(pad, 0, pad, 0)
        })
        // Économie de données : images au toucher (cf. DataSaver).
        content.addView(DataSaver.settingsView(this))

        // Confort : barre d'adresse, gestes, raccourcis de l'accueil (ComfortSettings).
        ComfortSettings.build(this, content)

        content.addView(NyxUi.section(this, getString(R.string.settings_webapps)))
        content.addView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            tag = APPS_TAG
        })

        content.addView(NyxUi.section(this, getString(R.string.settings_master)))
        content.addView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            tag = MASTER_TAG
        })

        content.addView(NyxUi.section(this, getString(R.string.settings_import)))
        content.addView(NyxUi.row(this).apply {
            isClickable = true
            isFocusable = true
            setOnClickListener {
                startActivity(Intent(this@SettingsActivity, PasswordImportActivity::class.java))
            }
            addView(
                NyxUi.twoLines(
                    this@SettingsActivity,
                    getString(R.string.settings_import_passwords),
                    getString(R.string.settings_import_passwords_desc),
                ),
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
        })

        // Sauvegarde du coffre (cf. BackupActivity).
        content.addView(NyxUi.section(this, getString(R.string.backup_title)))
        content.addView(NyxUi.row(this).apply {
            isClickable = true
            isFocusable = true
            setOnClickListener {
                startActivity(Intent(this@SettingsActivity, BackupActivity::class.java))
            }
            addView(
                NyxUi.twoLines(
                    this@SettingsActivity,
                    getString(R.string.backup_export),
                    getString(R.string.backup_settings_desc),
                ),
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
        })

        // Journal de diagnostic : mode détaillé, afficher, partager, effacer.
        NyxLogSettings.build(this, content)

        content.addView(NyxUi.section(this, getString(R.string.settings_sync)))
        content.addView(NyxUi.row(this).apply {
            isClickable = true
            isFocusable = true
            setOnClickListener {
                startActivity(Intent(this@SettingsActivity, DevicesActivity::class.java))
            }
            addView(
                NyxUi.twoLines(
                    this@SettingsActivity,
                    getString(R.string.settings_linked_devices),
                    getString(R.string.settings_linked_devices_desc),
                ),
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
        })
    }

    /**
     * « Suivre le thème de WuOS » : actif par défaut quand le lanceur WuOS
     * (provider authentique) est installé ; grisé et expliqué sinon.
     */
    private fun buildAppearance() {
        val pad = NyxUi.dp(this, 16)
        val installed = WuLook.installed
        content.addView(NyxUi.section(this, getString(R.string.settings_appearance)))
        content.addView(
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
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        val theme = NyxTheme.wuState(this)?.palette?.theme.orEmpty()
        val desc = when {
            !installed -> getString(R.string.settings_follow_wuos_absent)
            theme.isNotEmpty() -> getString(R.string.settings_follow_wuos_named, theme)
            else -> getString(R.string.settings_follow_wuos_desc)
        }
        content.addView(TextView(this).apply {
            text = desc
            textSize = 13f
            setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_dim))
            setPadding(pad, 0, pad, pad / 2)
        })
    }

    /** Explication atténuée sous un réglage. */
    private fun noteView(text: String): TextView = TextView(this).apply {
        this.text = text
        textSize = 13f
        setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_dim))
        val pad = NyxUi.dp(this@SettingsActivity, 16)
        setPadding(pad, 0, pad, pad / 2)
    }

    private fun addSwitch(label: String): SwitchCompat {
        val s = SwitchCompat(this).apply {
            text = label
            textSize = 15f
            setTextColor(NyxUi.color(this@SettingsActivity, R.color.nyx_text))
            val pad = NyxUi.dp(this@SettingsActivity, 16)
            setPadding(pad, pad / 2, pad, pad / 2)
            NyxTheme.tint(this, NyxTheme.of(this@SettingsActivity))
            setOnCheckedChangeListener { _, _ -> save() }
        }
        content.addView(s, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        return s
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
        applying = false
        renderMaster(open, s.master)
        renderDesktop()
        renderApps()
        renderAbout()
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
                setMargins(pad, NyxUi.dp(this@SettingsActivity, 4), pad, NyxUi.dp(this@SettingsActivity, 4))
            },
        )
    }

    /** Version, « Vérifier les mises à jour », « Vérifier maintenant », état. */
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
        box.addView(NyxUi.row(this).apply {
            addView(
                NyxUi.twoLines(this@SettingsActivity, getString(R.string.settings_version), UpdateChecker.currentVersion(this@SettingsActivity)),
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
        })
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
                setOnCheckedChangeListener { _, checked -> UpdateChecker.setAutoCheck(this@SettingsActivity, checked) }
            },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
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
            // « Mettre à jour » : dans la carte juste au-dessus.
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
                VaultDialogs.unlock(this, null) { refresh() }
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

    private fun saveHome() {
        if (applying || !VaultRepo.isOpen) return
        val current = VaultRepo.settings().home
        val typed = home.text.toString().trim()
        val stored = if (current.startsWith("nyx://")) "" else current
        if (typed != stored) save()
    }

    private companion object {
        const val MASTER_TAG = "master"
        const val DESKTOP_TAG = "desktop"
        const val APPS_TAG = "webapps"
        const val ABOUT_TAG = "about"
        const val UPDATE_TOP_TAG = "update-top"
        val ENGINES = listOf("ddg" to "DuckDuckGo", "brave" to "Brave Search", "ecosia" to "Ecosia")
    }
}
