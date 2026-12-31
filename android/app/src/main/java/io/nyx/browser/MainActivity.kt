package io.nyx.browser

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.AnimatorSet
import android.animation.ObjectAnimator
import android.app.Activity
import android.content.ComponentCallbacks2
import android.content.Context
import android.content.Intent
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.annotation.SuppressLint
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.animation.DecelerateInterpolator
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.CookieManager
import android.webkit.WebView
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.content.res.AppCompatResources
import androidx.core.graphics.ColorUtils
import androidx.core.splashscreen.SplashScreen
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.core.widget.doAfterTextChanged
import androidx.webkit.WebViewAssetLoader

class MainActivity : AppCompatActivity() {

    private val tabs = mutableListOf<BrowserTab>()
    private var current: BrowserTab? = null

    private lateinit var root: View
    private lateinit var container: FrameLayout
    private lateinit var fullscreen: FrameLayout
    private lateinit var address: EditText
    private lateinit var btnBack: ImageButton
    private lateinit var btnForward: ImageButton
    private lateinit var btnReload: ImageButton
    private lateinit var btnTabs: TextView
    private lateinit var btnMenu: ImageButton
    private lateinit var progress: ProgressBar
    private lateinit var findBar: View
    private lateinit var findInput: EditText
    private lateinit var findCount: TextView
    private lateinit var assetLoader: WebViewAssetLoader

    /** Coffre : capture + pré-remplissage des mots de passe (cf. [PasswordCapture]). */
    private lateinit var capture: PasswordCapture

    /** Coffre : remplissage des adresses sur appui (cf. [AddressAutofill]). */
    private val addresses by lazy { AddressAutofill(this) }

    /** Miniature automatique des vidéos (cf. [VideoPip]). */
    private lateinit var pip: VideoPip

    /** Lecteur Nyx : pastille, choix des vidéos, retour du lecteur (cf. [LecteurNyx]). */
    private lateinit var lecteur: LecteurNyx.Ui

    /**
     * Fils réseau → thread UI (« flux vidéo vu », cf. [TabClient]) : un seul
     * Runnable, coalescé, retiré en `onDestroy`. Aucun Context ici.
     */
    private val uiHandler = Handler(Looper.getMainLooper())
    private val lecteurRefresh = Runnable { if (::lecteur.isInitialized) lecteur.refresh() }

    /** Suggestions sous la barre d'adresse (cf. [Suggestions]). */
    private lateinit var suggestions: Suggestions

    /** Entré en miniature et pas encore revenu en plein écran. */
    private var pipSession = false
    private var findWasVisible = false

    /**
     * WebView communes (sécurité, NyxGuard, téléchargements, fichiers, plein
     * écran, permissions, Version ordinateur) — partagé avec [WebAppActivity].
     */
    private val setup = WebViewSetup(this) { it in tabs }

    /** Micro et scan QR au bout de la barre d'adresse (cf. [VoiceQr]) ; lanceurs seulement ici. */
    private val voiceQr = VoiceQr(this)

    /** Onglets enregistrés (chiffrés) pour les retrouver au prochain lancement. */
    // Créée à la demande (après attachBaseContext) : à la construction de
    // l'activité, applicationContext n'existe pas encore → plantage au lancement.
    private val session by lazy { TabSession(this) { sessionSnapshot() } }

    /** Restauration en cours : splash maintenu, rien n'est enregistré. */
    private var restoring = false

    /** Dernier onglet normal affiché (onglet actif enregistré par [session]). */
    private var lastShown: BrowserTab? = null

    /** Apparence « privée » appliquée à la barre (`null` : à recalculer). */
    private var privateLook: Boolean? = null

    // ── Confort : barre, gestes, grille d'onglets, accueil ───────────────
    // (logique dans ToolbarLayout, Gestures, TabGrid, TabThumbnails,
    // ClosedTabs, HomeShortcuts*, SearchIntents, Onboarding*)

    /** Barre en haut / en bas, repli en lisant, cadres de gestes. */
    private lateinit var toolbarLayout: ToolbarLayout

    /** Tirer pour actualiser (prudent, cf. [PullToRefresh]). */
    private lateinit var pull: PullToRefresh

    /** Raccourcis de la page Nouvel onglet (pont `nyxhome`). */
    private lateinit var homeBridge: HomeShortcutsBridge

    /** Aperçus et favicons des onglets, mémoire seulement. */
    private val thumbnails = TabThumbnails()

    /** Onglets normaux fermés récemment (enregistrés avec la session). */
    private val closedTabs = ClosedTabs()

    /** Grille d'onglets, créée à la première ouverture. */
    private var tabGridOrNull: TabGrid? = null

    /** Accueil de première ouverture (installation neuve seulement). */
    private var onboarding: Onboarding? = null

    /** Animation d'ouverture 3D (démarrage à froid, cf. [SplashOverlay]). */
    private var splashOverlay: SplashOverlay? = null

    /** Recherche reçue de l'extérieur, jouée une fois les onglets prêts. */
    private var pendingSearch: SearchIntents.Request? = null

    /** Clavier affiché (insets) : la barre ne se replie pas. */
    private var imeVisible = false

    private val onComfortChanged: () -> Unit = { applyComfort() }

    /** Vérification des mises à jour reportée à la fin de l'animation d'ouverture. */
    private var updatesAfterSplash = false

    /** Favoris / Historique / Mots de passe : l'URL choisie s'ouvre dans l'onglet courant. */
    private val libraryLauncher =
        registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            val url = result.data?.getStringExtra(LibraryActivity.EXTRA_URL)
            if (result.resultCode == Activity.RESULT_OK && url != null) openFromLibrary(url)
        }

    /** Dialogue système « navigateur par défaut » proposé une fois au lancement. */
    private val defaultBrowserLauncher =
        registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
            if (!DefaultBrowser.isDefault(this)) NyxToast.show(this, R.string.default_browser_later)
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        val splash = installSplashScreen()
        super.onCreate(savedInstanceState)
        // Scène 3D après l'icône du système (démarrage à froid, choix ≠ « Aucune »).
        splashOverlay = SplashOverlay.prepare(this, savedInstanceState) {
            splashOverlay = null
            // Fin anormale au lancement précédent : bulle après la scène (NyxCrash).
            NyxCrash.attach(this)
            // Mise à jour proposée APRÈS la scène, jamais par-dessus.
            if (updatesAfterSplash && ::root.isInitialized && !isFinishing) {
                updatesAfterSplash = false
                UpdateChecker.onResume(this, root)
            }
        }
        setupSplashExit(splash)
        // « Suivre WuOS » : les onglets vivent ici, on re-teinte sans recréer.
        NyxTheme.track(this) { onPaletteChanged() }

        WindowCompat.setDecorFitsSystemWindows(window, false)
        setContentView(R.layout.activity_main)
        // Fin anormale au lancement précédent : bulle « Nyx s'est fermé
        // brusquement la dernière fois » (NyxCrash), tout de suite sans scène.
        if (splashOverlay == null) NyxCrash.attach(this)

        root = findViewById(R.id.root)
        container = findViewById(R.id.web_container)
        fullscreen = findViewById(R.id.fullscreen)
        setup.fullscreen = fullscreen
        address = findViewById(R.id.address)
        btnBack = findViewById(R.id.btn_back)
        btnForward = findViewById(R.id.btn_forward)
        btnReload = findViewById(R.id.btn_reload)
        btnTabs = findViewById(R.id.btn_tabs)
        btnMenu = findViewById(R.id.btn_menu)
        progress = findViewById(R.id.progress)
        findBar = findViewById(R.id.find_bar)
        findInput = findViewById(R.id.find_input)
        findCount = findViewById(R.id.find_count)
        toolbarLayout = ToolbarLayout(root as LinearLayout, findViewById(R.id.toolbar), progress, container) { chromeBusy() }
        // Installation neuve ? (avant l'ouverture du coffre, qui crée ses fichiers)
        val firstRun = OnboardingState.isFirstRun(this)

        WindowInsetsControllerCompat(window, window.decorView).apply {
            isAppearanceLightStatusBars = false
            isAppearanceLightNavigationBars = false
        }
        applyPalette()
        ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or
                    WindowInsetsCompat.Type.displayCutout() or
                    WindowInsetsCompat.Type.ime()
            )
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            // Clavier ouvert : barre rendue et jamais repliée.
            imeVisible = insets.isVisible(WindowInsetsCompat.Type.ime())
            if (imeVisible) toolbarLayout.reveal()
            WindowInsetsCompat.CONSUMED
        }

        assetLoader = NewTabPage.loader(this)
        capture = PasswordCapture(this)
        pip = VideoPip(this, { current }, { setup.isFullscreen })
        lecteur = LecteurNyx.Ui(this, container, lecteurHost)
        setup.onFullscreenChanged = {
            pip.update()
            lecteur.refresh()
            if (!setup.isFullscreen) toolbarLayout.reset()
        }
        // NyxGuard : nouvelle fenêtre autorisée → onglet d'arrière-plan.
        // Popup d'un onglet privé : privé lui aussi.
        // Lien ouvert « dans un nouvel onglet » (autorisé par NyxGuard) : on y va
        // directement, comme on s'y attend ; Retour revient à la page d'avant.
        setup.onPopup = { opener, url -> openTab(url, foreground = true, isPrivate = opener.isPrivate, opener = opener) }
        setup.onDownloadUrl = { tab, url ->
            tab.addressOverride = url
            if (tab === current) refreshAddress()
        }
        // Liste par-dessus la page, juste sous la barre ; jamais de
        // suggestions distantes depuis un onglet privé.
        suggestions = Suggestions(this, address, container, { current?.isPrivate == true }) { go(it) }
        bindChrome()
        voiceQr.bind(address) { go(it) }
        bindComfort()
        // Onglets reçus d'un autre appareil (cf. TabInbox).
        TabInbox.attach(this)

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() = onBack()
        })

        pendingSearch = SearchIntents.parse(intent)
        // Écran recréé alors que le lecteur revenait (mémoire basse) : bulle d'échec.
        lecteur.handleIntent(intent)
        startSession(splash)
        // Installation neuve : la scène 3D tient lieu de lever de rideau.
        if (firstRun) onboarding = Onboarding(this, onboardingHost).also { it.show(curtain = splashOverlay == null) }
        // Coffre : ouverture silencieuse (clé d'appareil), sinon bienvenue
        // (ou dernier écran de l'accueil de première ouverture) ou mot de
        // passe principal. La navigation n'attend pas.
        val firstLaunch: ((() -> Unit) -> Boolean) = { ready ->
            val o = onboarding
            o?.attachVault(ready)
            o != null
        }
        VaultDialogs.start(this, firstLaunch) {
            current?.takeIf { !it.isPrivate }?.let { capture.onPageFinished(it.webView, it.pageUrl) }
            // Raccourcis de l'accueil : la liste du coffre fait foi.
            HomeShortcuts.syncFromVault(this)
            // Appareils liés : synchronisation à l'ouverture (Wi-Fi seulement).
            SyncRepo.autoSync(this)
            // Famille WuOS : coffre partagé en silence avec le vrai WuOS.
            WuosPasswords.autoSync(this)
            // Nyx pas encore navigateur par défaut : proposé UNE fois, après
            // l'introduction d'une nouvelle installation.
            if (onboarding == null) root.postDelayed({ askDefaultBrowserOnce() }, DEFAULT_ASK_DELAY_MS)
        }
        // Restes d'une session privée tuée avec Nyx : effacés une fois la
        // page affichée (WebView déjà chargée, rien ne ralentit le lancement).
        root.postDelayed({
            PrivateMode.purgeLeftovers()
            // Copies de partage d'un fichier de page (CSV de mots de passe…).
            PageDownloads.purge(this)
        }, PURGE_DELAY_MS)
    }

    // ── Splash ─────────────────────────────────────────────────────────────

    /**
     * Sortie du splash : icône agrandie + fondu, 300 ms, décélérée. La scène
     * 3D éventuelle est posée dessous juste avant (même fond de nuit).
     */
    private fun setupSplashExit(splash: SplashScreen) {
        splash.setOnExitAnimationListener { provider ->
            if (splashOverlay?.attach() == false) splashOverlay = null
            if (reducedMotion()) {
                provider.remove()
                return@setOnExitAnimationListener
            }
            try {
                val icon = provider.iconView
                val set = AnimatorSet()
                set.playTogether(
                    ObjectAnimator.ofFloat(icon, View.SCALE_X, 1f, 1.35f),
                    ObjectAnimator.ofFloat(icon, View.SCALE_Y, 1f, 1.35f),
                    ObjectAnimator.ofFloat(icon, View.ALPHA, 1f, 0f),
                    ObjectAnimator.ofFloat(provider.view, View.ALPHA, 1f, 0f),
                )
                set.duration = 300L
                set.interpolator = DecelerateInterpolator()
                set.addListener(object : AnimatorListenerAdapter() {
                    override fun onAnimationEnd(animation: Animator) {
                        provider.remove()
                    }
                })
                set.start()
            } catch (e: RuntimeException) {
                // Pas d'icône (lancement hors launcher sur API 31+…) : sortie sèche.
                provider.remove()
            }
        }
    }

    private fun reducedMotion(): Boolean =
        Settings.Global.getFloat(contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f

    // ── Thème (Nyx ou WuOS, cf. NyxTheme) ─────────────────────────────────

    /** Interface déjà re-teinte une fois : il faut aussi pouvoir revenir à Nyx. */
    private var themed = false

    /**
     * Couleurs et polices de la palette en vigueur. Thème Nyx jamais quitté :
     * rien n'est touché (mises en page XML d'origine).
     */
    private fun applyPalette() {
        val p = NyxTheme.of(this)
        if (!p.following && !themed) return
        themed = true
        NyxTheme.applyWindow(this, p)
        root.setBackgroundColor(p.bar)
        container.setBackgroundColor(p.canvas)
        for (field in listOf(address, findInput)) {
            field.background = NyxTheme.fieldBackground(this, p)
            field.setTextColor(p.text)
            field.setHintTextColor(p.muted)
            if (p.textFont != null) NyxTheme.font(field, p) else field.typeface = Typeface.DEFAULT
        }
        val icons = ColorStateList.valueOf(p.icon)
        for (id in intArrayOf(R.id.btn_back, R.id.btn_forward, R.id.btn_reload, R.id.btn_menu, R.id.find_prev, R.id.find_next)) {
            findViewById<ImageButton>(id).imageTintList = icons
        }
        findViewById<ImageButton>(R.id.find_close).imageTintList = ColorStateList.valueOf(p.text2)
        btnTabs.setTextColor(p.icon)
        btnTabs.background = NyxTheme.rounded(this, Color.TRANSPARENT, p.icon, 6f, 1.5f)
        if (p.digitsFont != null || p.textFont != null) NyxTheme.digits(btnTabs, p, bold = true) else btnTabs.typeface = Typeface.DEFAULT_BOLD
        findBar.setBackgroundColor(p.surface)
        findCount.setTextColor(p.text2)
        progress.progressTintList = ColorStateList.valueOf(p.accent)
        for (tab in tabs) tab.webViewOrNull?.setBackgroundColor(p.canvas)
    }

    /**
     * Palette changée (WuOS ou réglage) : interface re-teinte, Nouvel onglet
     * recoloré à chaud (dessins compris, sans rechargement).
     */
    private fun onPaletteChanged() {
        applyPalette()
        applyComfort()
        suggestions.dismiss()
        privateLook = null
        refreshPrivateLook()
        for (tab in tabs) {
            val webView = tab.webViewOrNull ?: continue
            if (NewTabPage.isNewTab(tab.pageUrl)) NewTabPage.applyLive(this, webView)
        }
    }

    // ── Barre d'outils ─────────────────────────────────────────────────────

    private fun bindChrome() {
        btnBack.setOnClickListener {
            val tab = current ?: return@setOnClickListener
            if (tab.webView.canGoBack()) tab.webView.goBack() else if (tab.fromApp) returnToApp(tab)
        }
        btnForward.setOnClickListener { current?.webView?.takeIf { it.canGoForward() }?.goForward() }
        btnReload.setOnClickListener { current?.webView?.reload() }
        // Un seul onglet : le carré montre « + » et en ouvre un nouveau ;
        // plusieurs : le nombre, et la vue des onglets. Glisser vers le haut
        // sur le carré ouvre toujours un nouvel onglet.
        btnTabs.setOnClickListener {
            if (tabs.size <= 1) quickNewTab() else showTabSwitcher()
        }
        btnTabs.setOnLongClickListener {
            showQuickMenu(it)
            true
        }
        bindTabsSwipe()
        btnMenu.setOnClickListener { showMainMenu(it) }
        btnMenu.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> placeUpdateBadge() }
        UpdateChecker.addListener(onUpdateState)
        refreshUpdateBadge()
        bindFindBar()

        address.setOnEditorActionListener { _, actionId, event ->
            val enter = event != null &&
                event.keyCode == KeyEvent.KEYCODE_ENTER &&
                event.action == KeyEvent.ACTION_DOWN
            if (actionId == EditorInfo.IME_ACTION_GO || enter) {
                submitAddress()
                true
            } else {
                false
            }
        }
        address.setOnFocusChangeListener { _, hasFocus ->
            if (hasFocus) toolbarLayout.reveal()
            if (!hasFocus) {
                suggestions.dismiss()
                refreshAddress()
            }
        }
    }

    /** Suggestion touchée : chargée comme si elle avait été tapée. */
    private fun go(input: String) {
        address.setText(input)
        submitAddress()
    }

    private fun submitAddress() {
        suggestions.dismiss()
        val tab = current ?: return
        val resolved = NyxCore.safeResolveInput(address.text.toString())
        if (resolved.isEmpty()) {
            NyxToast.show(this, R.string.address_refused)
            return
        }
        hideKeyboard()
        address.clearFocus()
        // Adresse tapée : site « de confiance » pour les téléchargements.
        tab.typedUrl = resolved
        load(tab, resolved)
        tab.webView.requestFocus()
    }

    /** `nyx://…` → page Nouvel onglet ; le reste est déjà validé http(s). */
    private fun load(tab: BrowserTab, url: String) {
        // NyxGuard : seule la liste de malveillance peut s'opposer (page avec
        // « Continuer quand même ») ; scriptlets de l'hôte amorcés.
        val target = setup.guardLoad(tab, if (url.startsWith("nyx://")) NewTabPage.URL else url)
        setup.prepareLoad(tab, target)
        tab.webView.loadUrl(target)
    }

    private fun hideKeyboard() {
        val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        imm.hideSoftInputFromWindow(address.windowToken, 0)
    }

    /** Appui long sur le compteur d'onglets. */
    private fun showQuickMenu(anchor: View) {
        val menu = NyxMenu(this, anchor)
        menu.add(MENU_FIND, R.string.find_in_page)
        menu.add(MENU_NEW_TAB, R.string.new_tab)
        if (PrivateMode.isSupported()) menu.add(MENU_PRIVATE_TAB, R.string.private_new_tab)
        menu.setOnItemClickListener { item ->
            when (item.id) {
                MENU_FIND -> openFindBar()
                MENU_NEW_TAB -> openTab(null)
                MENU_PRIVATE_TAB -> openTab(null, isPrivate = true)
            }
        }
        menu.show()
    }

    /**
     * Menu principal (bouton ⋮, à droite du compteur d'onglets) : favori,
     * onglet, recherche, Version ordinateur, appli web, code source,
     * console, bibliothèque, réglages.
     */
    private fun showMainMenu(anchor: View) {
        val menu = NyxMenu(this, anchor)
        val tab = current
        val url = tab?.pageUrl.orEmpty()
        val canStar = bookmarkable(url)
        val starred = canStar && VaultRepo.bookmarkId(url) >= 0
        // Mise à jour : en tête, pastille « ! » jaune, seulement si elle existe.
        when (val s = UpdateChecker.state) {
            is UpdateChecker.State.Available ->
                menu.add(MENU_UPDATE, getString(R.string.menu_update, s.release.version), GROUP_UPDATE)
                    .icon(R.drawable.ic_update_alert, tinted = false)
            is UpdateChecker.State.Failed ->
                menu.add(MENU_UPDATE, getString(R.string.menu_update_retry, s.release.version), GROUP_UPDATE)
                    .icon(R.drawable.ic_update_alert, tinted = false)
            is UpdateChecker.State.Downloading ->
                menu.add(MENU_UPDATE, getString(R.string.update_downloading, s.release.version, s.percent), GROUP_UPDATE)
                    .icon(R.drawable.ic_update_alert, tinted = false).enabled(false)
            is UpdateChecker.State.Installing ->
                menu.add(MENU_UPDATE, getString(R.string.update_installing, s.release.version), GROUP_UPDATE)
                    .icon(R.drawable.ic_update_alert, tinted = false).enabled(false)
            else -> Unit
        }
        menu.add(MENU_BOOKMARK, if (starred) R.string.bookmark_remove else R.string.bookmark_add, GROUP_PAGE)
            .enabled(canStar)
        // Raccourcis de l'accueil : jamais depuis un onglet privé.
        menu.add(MENU_ADD_HOME, R.string.menu_add_home, GROUP_PAGE)
            .enabled(canStar && tab?.isPrivate != true && !HomeShortcuts.contains(url))
        menu.add(MENU_NEW_TAB, R.string.new_tab, GROUP_PAGE)
        // Navigation privée : grisée et expliquée si la WebView ne sait pas
        // séparer les profils (jamais de faux mode privé).
        val canPrivate = PrivateMode.isSupported()
        menu.add(MENU_PRIVATE_TAB, R.string.private_new_tab, GROUP_PAGE)
            .icon(R.drawable.ic_private)
            .enabled(canPrivate)
            .summary(if (canPrivate) null else getString(R.string.private_unavailable))
        menu.add(MENU_REOPEN_CLOSED, R.string.menu_reopen_closed, GROUP_PAGE).enabled(!closedTabs.isEmpty)
        menu.add(MENU_FIND, R.string.find_in_page, GROUP_PAGE)
        // Envoyer à un appareil lié (cf. SendTab).
        menu.add(MENU_SEND_TAB, R.string.send_tab_menu, GROUP_PAGE).enabled(canStar && tab?.isPrivate != true)
        // Famille WuOS : seulement si le vrai WuCiné est installé, jamais en privé.
        if (tab != null && !tab.isPrivate && canStar && WuCine.available(this)) {
            menu.add(MENU_WUCINE, R.string.wucine_menu, GROUP_PAGE)
        }
        menu.add(MENU_DESKTOP, R.string.menu_desktop, GROUP_PAGE)
            .checkable(tab?.desktop == true)
            .enabled(tab != null)
        // Mode lecture et « Ne pas assombrir ce site » (cf. ReaderMode, SiteDarkening).
        menu.add(MENU_READER, R.string.reader_menu, GROUP_PAGE).enabled(tab != null && ReaderMode.canRead(url))
        if (SiteDarkening.menuVisible(this, url)) {
            menu.add(MENU_NO_DARKEN, R.string.darken_menu_skip, GROUP_PAGE)
                .checkable(SiteDarkening.isSkipped(this, tab?.webViewOrNull, url))
                .enabled(tab != null)
        }
        menu.add(MENU_INSTALL, R.string.menu_install, GROUP_TOOLS)
            .enabled(tab != null && NyxCore.safeCanInstall(url))
        menu.add(MENU_SOURCE, R.string.menu_source, GROUP_TOOLS).enabled(tab != null && bookmarkable(url))
        menu.add(MENU_CONSOLE, R.string.menu_console, GROUP_TOOLS).enabled(tab != null)
        menu.add(MENU_BOOKMARKS, R.string.bookmarks_title, GROUP_LIBRARY)
        menu.add(MENU_HISTORY, R.string.history_title, GROUP_LIBRARY)
        menu.add(MENU_DOWNLOADS, R.string.downloads_title, GROUP_LIBRARY)
        menu.add(MENU_PASSWORDS, R.string.passwords_title, GROUP_LIBRARY)
        menu.add(
            MENU_GUARD_ALLOW,
            getString(R.string.guard_menu_allow, tab?.blocked?.get() ?: 0),
            GROUP_LIBRARY,
        ).checkable(canStar && NyxGuardAndroid.isAllowed(url)).enabled(canStar)
        menu.add(MENU_SETTINGS, R.string.settings_title, GROUP_APP)
        menu.setOnItemClickListener { item ->
            when (item.id) {
                MENU_UPDATE -> UpdateChecker.startUpdate(this)
                MENU_BOOKMARK -> toggleBookmark()
                MENU_ADD_HOME -> tab?.let { HomeShortcutDialogs.addPage(this, it.pageUrl, it.title) }
                MENU_REOPEN_CLOSED -> closedTabs.latest()?.let { reopenClosed(it) }
                MENU_NEW_TAB -> openTab(null)
                MENU_PRIVATE_TAB -> openTab(null, isPrivate = true)
                MENU_FIND -> openFindBar()
                MENU_SEND_TAB -> tab?.let { SendTab.show(this, it.pageUrl, it.title) }
                MENU_WUCINE -> tab?.let { t -> t.webViewOrNull?.let { WuCine.send(this, t, it) } }
                MENU_DESKTOP -> toggleDesktop()
                MENU_READER -> tab?.let { ReaderMode.open(this, it) }
                MENU_NO_DARKEN -> tab?.let { SiteDarkening.toggleSite(this, it.webView, it.pageUrl, it.isPrivate) }
                MENU_INSTALL -> tab?.let { WebAppInstaller.start(this, it.webView, it.pageUrl) }
                MENU_SOURCE -> tab?.let { PageTools.viewSource(this, it.webView, it.pageUrl) }
                MENU_CONSOLE -> tab?.let { PageTools.showConsole(this, it.console, tabLabel(it)) }
                MENU_BOOKMARKS -> openLibrary(LibraryActivity.MODE_BOOKMARKS)
                MENU_HISTORY -> openLibrary(LibraryActivity.MODE_HISTORY)
                MENU_DOWNLOADS -> startActivity(Intent(this, DownloadsActivity::class.java))
                MENU_PASSWORDS -> openLibrary(LibraryActivity.MODE_PASSWORDS)
                MENU_GUARD_ALLOW -> tab?.let { toggleGuardAllow(it) }
                MENU_SETTINGS -> startActivity(
                    Intent(this, SettingsActivity::class.java)
                        .putExtra(GuardSettings.EXTRA_PAGE_BLOCKED, tab?.blocked?.get() ?: 0),
                )
            }
        }
        menu.show()
    }

    // ── Pastille « mise à jour » sur le bouton ⋮ ─────────────────────────

    /** Pastille dessinée en surcouche : hors de la teinte du bouton ⋮. */
    private val updateBadge by lazy {
        requireNotNull(AppCompatResources.getDrawable(this, R.drawable.ic_update_alert)).mutate()
    }
    private var badgeShown = false
    private val onUpdateState: () -> Unit = { refreshUpdateBadge() }

    /** Pastille visible seulement si une mise à jour attend (ou a échoué). */
    private fun refreshUpdateBadge() {
        val show = UpdateChecker.pending != null
        if (show == badgeShown) return
        badgeShown = show
        if (show) {
            btnMenu.overlay.add(updateBadge)
            placeUpdateBadge()
        } else {
            btnMenu.overlay.remove(updateBadge)
        }
        btnMenu.contentDescription = getString(if (show) R.string.cd_menu_update else R.string.cd_menu)
    }

    /** En haut à droite des trois points (icône 24 dp centrée). */
    private fun placeUpdateBadge() {
        if (!badgeShown) return
        val d = resources.displayMetrics.density
        val size = (11 * d).toInt()
        val left = btnMenu.width / 2 + (2 * d).toInt()
        val top = btnMenu.height / 2 - (13 * d).toInt()
        updateBadge.setBounds(left, top, left + size, top + size)
    }

    /** Version ordinateur : bascule l'onglet, choix retenu pour le site, rechargement. */
    private fun toggleDesktop() {
        val tab = current ?: return
        val on = !tab.desktop
        // Onglet privé : choix gardé en mémoire pour la session privée seulement.
        DesktopMode.remember(this, tab.pageUrl, on, tab.isPrivate)
        setup.setDesktop(tab, on, reload = true)
        if (!tab.isPrivate) session.scheduleSave()
        NyxToast.show(this, if (on) R.string.desktop_on else R.string.desktop_off)
    }

    /** « Autoriser ce site » (NyxGuard) : bascule, scriptlets ré-amorcés, rechargement. */
    private fun toggleGuardAllow(tab: BrowserTab) {
        val host = NyxGuardAndroid.toggleAllow(tab.pageUrl)
        if (host.isEmpty()) return
        val allowed = NyxGuardAndroid.isAllowed(tab.pageUrl)
        NyxGuardAndroid.unprime(tab)
        NyxGuardAndroid.prime(tab, tab.pageUrl)
        tab.webView.reload()
        val msg = if (allowed) R.string.guard_allowed_on else R.string.guard_allowed_off
        NyxToast.show(this, getString(msg, host))
    }

    private fun bookmarkable(url: String): Boolean =
        (url.startsWith("https://") || url.startsWith("http://")) && !NewTabPage.isNewTab(url)

    /** Étoile : ajoute ou retire la page courante des favoris (coffre). */
    private fun toggleBookmark() {
        val tab = current ?: return
        val url = tab.pageUrl
        if (!VaultRepo.isOpen) {
            NyxToast.show(this, R.string.vault_locked)
            return
        }
        if (!bookmarkable(url)) return
        val id = VaultRepo.bookmarkId(url)
        val message = if (id >= 0) {
            if (NyxVault.bookmarkDelete(id)) R.string.bookmark_removed else R.string.bookmark_failed
        } else {
            if (NyxVault.bookmarkAdd(url, tab.title) >= 0) R.string.bookmark_added else R.string.bookmark_failed
        }
        NyxToast.show(this, message)
    }

    private fun openLibrary(mode: String) {
        libraryLauncher.launch(Intent(this, LibraryActivity::class.java).putExtra(LibraryActivity.EXTRA_MODE, mode))
    }

    private fun openFromLibrary(url: String) {
        val scheme = Uri.parse(url).scheme?.lowercase()
        if (scheme != "http" && scheme != "https") return
        val tab = current
        if (tab == null) {
            openTab(url)
            current?.typedUrl = url
        } else {
            tab.typedUrl = url
            load(tab, url)
        }
    }

    // ── Rechercher dans la page ────────────────────────────────────────────

    private fun bindFindBar() {
        findInput.doAfterTextChanged { text ->
            if (findBar.visibility != View.VISIBLE) return@doAfterTextChanged
            val query = text?.toString().orEmpty()
            val wv = current?.webView ?: return@doAfterTextChanged
            if (query.isEmpty()) {
                wv.clearMatches()
                findCount.text = ""
            } else {
                wv.findAllAsync(query)
            }
        }
        findInput.setOnEditorActionListener { _, actionId, event ->
            val enter = event != null &&
                event.keyCode == KeyEvent.KEYCODE_ENTER &&
                event.action == KeyEvent.ACTION_DOWN
            if (actionId == EditorInfo.IME_ACTION_SEARCH || enter) {
                findStep(forward = true)
                true
            } else {
                false
            }
        }
        findViewById<View>(R.id.find_prev).setOnClickListener { findStep(forward = false) }
        findViewById<View>(R.id.find_next).setOnClickListener { findStep(forward = true) }
        findViewById<View>(R.id.find_close).setOnClickListener { closeFindBar() }
    }

    private fun openFindBar() {
        if (current == null) return
        toolbarLayout.reveal()
        findBar.visibility = View.VISIBLE
        findCount.text = ""
        findInput.requestFocus()
        findInput.selectAll()
        val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        imm.showSoftInput(findInput, InputMethodManager.SHOW_IMPLICIT)
        // Relance la recherche si un texte est resté dans le champ.
        val query = findInput.text.toString()
        if (query.isNotEmpty()) current?.webView?.findAllAsync(query)
    }

    private fun findStep(forward: Boolean) {
        val wv = current?.webView ?: return
        if (findInput.text.isNullOrEmpty()) return
        wv.findNext(forward)
    }

    /** Ferme la barre et efface les surlignages de l'onglet courant. */
    private fun closeFindBar() {
        if (findBar.visibility != View.VISIBLE) return
        findBar.visibility = View.GONE
        findCount.text = ""
        val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        imm.hideSoftInputFromWindow(findInput.windowToken, 0)
        findInput.clearFocus()
        current?.webView?.clearMatches()
    }

    private fun onFindResult(tab: BrowserTab, activeMatchOrdinal: Int, numberOfMatches: Int) {
        if (tab !== current || findBar.visibility != View.VISIBLE) return
        findCount.text = if (numberOfMatches == 0) {
            if (findInput.text.isNullOrEmpty()) "" else "0/0"
        } else {
            getString(R.string.find_count, activeMatchOrdinal + 1, numberOfMatches)
        }
    }

    private fun refreshAddress() {
        val tab = current ?: return
        if (address.hasFocus()) return
        tab.addressOverride?.let {
            address.setText(it)
            return
        }
        val url = tab.pageUrl
        address.setText(if (NewTabPage.isNewTab(url)) "" else url)
    }

    private fun refreshNav() {
        val wv = current?.webView ?: return
        btnBack.isEnabled = wv.canGoBack() || current?.fromApp == true
        btnBack.alpha = if (btnBack.isEnabled) 1f else 0.35f
        btnForward.isEnabled = wv.canGoForward()
        btnForward.alpha = if (btnForward.isEnabled) 1f else 0.35f
    }

    private fun refreshProgress() {
        val p = current?.progress ?: 100
        progress.progress = p
        progress.visibility = if (p in 1..99) View.VISIBLE else View.INVISIBLE
        pull.onProgress(p)
    }

    private fun refreshTabCount() {
        val single = tabs.size <= 1
        btnTabs.text = when {
            single -> "+"
            tabs.size > 99 -> ":D"
            else -> tabs.size.toString()
        }
        btnTabs.setTextSize(android.util.TypedValue.COMPLEX_UNIT_SP, if (single) 18f else 13f)
        btnTabs.contentDescription = getString(if (single) R.string.cd_new_tab_quick else R.string.cd_tabs)
    }

    /** Nouvel onglet depuis le carré (toucher avec un seul onglet, ou glissé vers le haut). */
    private fun quickNewTab() {
        btnTabs.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
        openTab(null, isPrivate = current?.isPrivate == true)
    }

    /**
     * Glisser vers le haut sur le carré (≥ 24 dp) : nouvel onglet. Le toucher
     * simple et l'appui long gardent leur rôle ; le glissé les annule.
     */
    @SuppressLint("ClickableViewAccessibility")
    private fun bindTabsSwipe() {
        var downY = 0f
        var swiped = false
        btnTabs.setOnTouchListener { v, e ->
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downY = e.rawY
                    swiped = false
                }
                MotionEvent.ACTION_MOVE -> if (!swiped && downY - e.rawY > dp(24)) {
                    swiped = true
                    v.cancelLongPress()
                    v.isPressed = false
                    quickNewTab()
                }
            }
            // Après un glissé, le relâcher ne doit pas aussi « toucher » le carré.
            swiped && e.actionMasked != MotionEvent.ACTION_DOWN
        }
    }

    private fun refreshChrome() {
        refreshAddress()
        refreshNav()
        refreshProgress()
        refreshTabCount()
        refreshPrivateLook()
    }

    // ── Apparence « privée » (cf. PrivateMode) ───────────────────────────

    /**
     * Onglet privé au premier plan : barre d'adresse et compteur teintés
     * `accent2`, masque dans le champ, captures d'écran et aperçu des
     * applis récentes interdits (FLAG_SECURE). Rien n'est refait si l'état
     * n'a pas changé.
     */
    private fun refreshPrivateLook() {
        val inPrivate = current?.isPrivate == true
        if (inPrivate == privateLook) return
        privateLook = inPrivate
        if (inPrivate) {
            window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
        val p = NyxTheme.of(this)
        when {
            inPrivate -> {
                address.background = NyxTheme.rounded(this, ColorUtils.blendARGB(p.surface, p.accent2, 0.12f), p.accent2, 20f, 1.5f)
                btnTabs.setTextColor(p.accent2)
                btnTabs.background = NyxTheme.rounded(this, ColorUtils.setAlphaComponent(p.accent2, 0x26), p.accent2, 6f, 1.5f)
                address.setCompoundDrawablesRelative(privateIcon(p, 18), null, null, null)
                address.compoundDrawablePadding = dp(8)
                address.setHint(R.string.private_address_hint)
            }
            themed -> {
                address.background = NyxTheme.fieldBackground(this, p)
                btnTabs.setTextColor(p.icon)
                btnTabs.background = NyxTheme.rounded(this, Color.TRANSPARENT, p.icon, 6f, 1.5f)
            }
            else -> {
                // Thème Nyx jamais quitté : ressources XML d'origine.
                address.setBackgroundResource(R.drawable.address_bg)
                btnTabs.setTextColor(getColor(R.color.nyx_star))
                btnTabs.setBackgroundResource(R.drawable.tab_counter_bg)
            }
        }
        if (!inPrivate) {
            address.setCompoundDrawablesRelative(null, null, null, null)
            address.setHint(R.string.address_hint)
        }
    }

    /** Masque « privé » teinté `accent2`, [sizeDp] de côté. */
    private fun privateIcon(p: NyxPalette, sizeDp: Int) =
        AppCompatResources.getDrawable(this, R.drawable.ic_private)?.mutate()?.apply {
            setTint(p.accent2)
            setBounds(0, 0, dp(sizeDp), dp(sizeDp))
        }

    // ── Session (« Retrouver ses onglets », cf. TabSession) ──────────────

    /**
     * Démarrage : un lien reçu d'une autre appli s'ouvre aussitôt ; les
     * onglets enregistrés sont relus hors du thread UI (splash maintenu le
     * temps de cette lecture) puis rangés derrière lui.
     */
    private fun startSession(splash: SplashScreen) {
        val incoming = viewIntentUrl(intent)
        if (!TabSession.enabled(this)) {
            TabSession.discard(this)
            session.skipRestore()
            openTab(incoming, fromApp = incoming != null && sentByAnotherApp())
            runPendingSearch()
            return
        }
        if (incoming != null) openTab(incoming, fromApp = sentByAnotherApp())
        restoring = true
        splash.setKeepOnScreenCondition { restoring }
        session.restore { onRestored(it) }
    }

    /**
     * Onglets relus : recréés en sommeil (aucune WebView), dans l'ordre,
     * avant ceux ouverts entre-temps. Seul l'onglet actif est chargé — et
     * seulement si aucun lien entrant n'est déjà au premier plan.
     */
    private fun onRestored(saved: TabSession.Snapshot?) {
        restoring = false
        if (isFinishing || isDestroyed) return
        val restored = saved?.tabs.orEmpty().map { s ->
            BrowserTab().apply {
                pageUrl = s.url.ifEmpty { NewTabPage.URL }
                title = s.title
                desktop = s.desktop
            }
        }
        tabs.addAll(0, restored)
        closedTabs.restore(saved?.closed.orEmpty())
        when {
            current != null -> refreshTabCount()
            restored.isNotEmpty() -> switchTo(restored[(saved?.active ?: 0).coerceIn(restored.indices)])
            else -> openTab(null)
        }
        session.scheduleSave()
        runPendingSearch()
    }

    /** Instantané enregistré par [session] (thread UI). */
    private fun sessionSnapshot(): TabSession.Snapshot {
        val saved = ArrayList<TabSession.Saved>(tabs.size)
        var active = 0
        for (tab in tabs) {
            // Onglets privés : jamais écrits sur le disque.
            if (tab.isPrivate) continue
            val entry = TabSession.entry(tab.pageUrl, tab.title, tab.desktop)
            if (entry != null) saved.add(entry)
            // Onglet actif non enregistrable (page NyxGuard) : son voisin.
            if (tab === lastShown) active = (saved.size - 1).coerceAtLeast(0)
        }
        return TabSession.Snapshot(saved, active, closedTabs.list())
    }

    // ── Onglets ────────────────────────────────────────────────────────────

    /**
     * `foreground = false` : popup autorisé par NyxGuard, ouvert sans quitter
     * la page. [isPrivate] : onglet de navigation privée (page Nouvel onglet
     * par défaut, jamais la page d'accueil réglée). [fromApp] : lien d'une
     * autre appli (cf. [BrowserTab.fromApp]).
     */
    private fun openTab(
        url: String?,
        foreground: Boolean = true,
        isPrivate: Boolean = false,
        fromApp: Boolean = false,
        opener: BrowserTab? = null,
    ) {
        val tab = BrowserTab(isPrivate = isPrivate)
        if (opener != null) tab.opener = java.lang.ref.WeakReference(opener)
        tab.fromApp = fromApp
        val target = url ?: if (isPrivate) NewTabPage.URL else VaultRepo.homeUrl().ifEmpty { NewTabPage.URL }
        val webView = createWebView(tab, target)
        if (webView == null) {
            // Profil privé refusé par la WebView : aucun onglet « faux privé ».
            NyxToast.show(this, R.string.private_unavailable, long = true)
            return
        }
        tabs.add(tab)
        if (foreground) {
            switchTo(tab)
        } else {
            webView.onPause()
            refreshTabCount()
            // Un toucher sur « Voir » : la grille des onglets, pour choisir.
            NyxSnackbar.show(this, getString(R.string.guard_popup_tab), getString(R.string.tab_view_tabs)) {
                showTabSwitcher()
            }
        }
        load(tab, target)
        if (!isPrivate) session.scheduleSave()
    }

    /**
     * WebView de [tab] (neuf ou en sommeil), configurée pour [initialUrl].
     * `null` : onglet privé dont la WebView a refusé le profil privé.
     */
    private fun createWebView(tab: BrowserTab, initialUrl: String): WebView? {
        // Contexte thématisé : prefers-color-scheme suit le `light` de WuOS.
        val webView = WebView(NyxTheme.ui(this))
        // Profil privé : avant tout autre appel sur la WebView.
        if (tab.isPrivate && !PrivateMode.attach(webView)) {
            webView.destroy()
            return null
        }
        // Le service de saisie automatique du système (Google…) ne se branche
        // jamais sur les pages : Nyx enregistre et remplit lui-même, dans son
        // coffre chiffré.
        // Exception : WuOS, coffre de tout le téléphone, s'il est le service
        // de saisie choisi dans Android (jamais Google).
        webView.importantForAutofill = WuosPasswords.webViewAutofillMode(this)
        tab.wake(webView)
        setup.configure(tab, initialUrl)
        webView.webViewClient = TabClient(tab)
        webView.webChromeClient = TabChromeClient(tab)
        webView.setFindListener { activeMatchOrdinal, numberOfMatches, _ ->
            onFindResult(tab, activeMatchOrdinal, numberOfMatches)
        }
        // Onglet privé : aucune capture ni pré-remplissage de mot de passe.
        if (!tab.isPrivate) capture.attach(webView)
        if (!tab.isPrivate) addresses.attach(webView)
        pip.attach(webView)
        // Raccourcis (page Nouvel onglet seulement) et barre repliée en lisant.
        homeBridge.attach(webView, tab)
        webView.setOnScrollChangeListener { _, _, scrollY, _, oldScrollY ->
            if (tab === current) toolbarLayout.onScroll(webView, scrollY, oldScrollY)
        }
        return webView
    }

    /**
     * Onglet restauré affiché pour la première fois : WebView créée, mode
     * ordinateur enregistré repris, page rechargée (NyxGuard compris).
     */
    private fun wake(tab: BrowserTab) {
        val url = tab.pageUrl.ifEmpty { NewTabPage.URL }
        val desktop = tab.desktop
        // Onglet restauré = onglet normal : la création ne peut pas échouer.
        createWebView(tab, url) ?: return
        setup.setDesktop(tab, desktop, reload = false)
        tab.webView.loadUrl(setup.guardLoad(tab, url))
    }

    private fun switchTo(tab: BrowserTab) {
        val previous = current
        setup.fullscreenTab?.let { if (it !== tab) setup.exitFullscreen(notifyPage = true) }
        if (previous !== tab) {
            closeFindBar()
            suggestions.dismiss()
        }
        // Aperçu pour la grille : pris une fois, en quittant l'onglet.
        if (previous != null && previous !== tab) thumbnails.capture(previous)
        previous?.webViewOrNull?.takeIf { previous !== tab }?.let {
            it.onPause()
            container.removeView(it)
        }
        if (tab.isDormant) wake(tab)
        current = tab
        if (!tab.isPrivate) {
            lastShown = tab
            session.scheduleSave()
        }
        if (tab.webView.parent == null) {
            container.addView(
                tab.webView,
                FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT,
                ),
            )
        }
        tab.webView.onResume()
        if (previous !== tab) toolbarLayout.reveal(animate = false)
        refreshChrome()
        pip.update()
        lecteur.refresh()
    }

    private fun closeTab(tab: BrowserTab) {
        val index = tabs.indexOf(tab)
        if (index < 0) return
        tabs.removeAt(index)
        closedTabs.push(tab)
        thumbnails.remove(tab)
        releaseTab(tab)
        if (current === tab) current = null
        if (lastShown === tab) lastShown = null
        // Dernier onglet privé : cache vidé avant destruction, puis profil effacé.
        val lastPrivate = tab.isPrivate && tabs.none { it.isPrivate }
        tab.webViewOrNull?.let {
            if (lastPrivate) it.clearCache(true)
            setup.destroyWebView(it)
        }
        if (lastPrivate) {
            PrivateMode.wipe()
            thumbnails.dropPrivate()
        }
        when {
            tabs.isEmpty() -> openTab(null)
            // Onglet ouvert depuis un lien : retour à la page d'où il venait.
            current == null -> switchTo(tab.opener?.get()?.takeIf { it in tabs } ?: tabs[minOf(index, tabs.size - 1)])
            else -> refreshTabCount()
        }
        if (!tab.isPrivate) session.scheduleSave()
        tabGridOrNull?.refresh()
    }

    /** Rend la main à la page : aucun callback WebView ne survit à l'onglet. */
    private fun releaseTab(tab: BrowserTab) {
        if (tab === current) closeFindBar()
        setup.releaseTab(tab)
        tab.webViewOrNull?.let { pip.detach(it) }
    }

    // ── Grille d'onglets (cf. TabGrid) ─────────────────────────────────────

    private fun showTabSwitcher() {
        suggestions.dismiss()
        // Aperçu frais de l'onglet affiché.
        current?.let { thumbnails.capture(it) }
        val grid = tabGridOrNull ?: TabGrid(this, gridHost).also { tabGridOrNull = it }
        grid.show()
    }

    private val gridHost = object : TabGrid.Host {
        override val tabs: List<BrowserTab> get() = this@MainActivity.tabs
        override val current: BrowserTab? get() = this@MainActivity.current
        override val thumbnails: TabThumbnails get() = this@MainActivity.thumbnails
        override val closedTabs: ClosedTabs get() = this@MainActivity.closedTabs
        override fun label(tab: BrowserTab): String = tabLabel(tab)
        override fun select(tab: BrowserTab) = switchTo(tab)
        override fun close(tab: BrowserTab) = closeTab(tab)
        override fun newTab(isPrivate: Boolean) = openTab(null, isPrivate = isPrivate)
        override fun reopen(entry: TabSession.Saved) = reopenClosed(entry)

        override fun undoClose(url: String, title: String, isPrivate: Boolean, index: Int) {
            if (!isPrivate) closedTabs.list().firstOrNull { it.url == url }?.let { closedTabs.remove(it) }
            val all = this@MainActivity.tabs
            val before = all.size
            openTab(url, isPrivate = isPrivate)
            // Même place qu'avant la fermeture (nouvel onglet ajouté en fin de liste).
            if (all.size > before) {
                val reopened = all.removeAt(all.size - 1)
                all.add(index.coerceIn(0, all.size), reopened)
            }
            if (!isPrivate) session.scheduleSave()
        }

        override fun restoreSecure() {
            privateLook = null
            refreshPrivateLook()
        }
    }

    /** « Fermé récemment » / ⋮ « Rouvrir l'onglet fermé ». */
    private fun reopenClosed(entry: TabSession.Saved) {
        closedTabs.remove(entry)
        openTab(entry.url)
        session.scheduleSave()
    }

    private fun tabLabel(tab: BrowserTab): String = when {
        NewTabPage.isNewTab(tab.pageUrl) || tab.pageUrl.isEmpty() ->
            getString(if (tab.isPrivate) R.string.private_new_tab else R.string.new_tab)
        tab.title.isNotBlank() -> tab.title
        else -> tab.pageUrl
    }

    private fun askDefaultBrowserOnce() {
        if (isFinishing || isDestroyed || onboarding != null) return
        // Jamais par-dessus l'animation d'ouverture : réessayé juste après.
        if (splashOverlay != null) {
            root.postDelayed({ askDefaultBrowserOnce() }, 600L)
            return
        }
        if (!DefaultBrowser.shouldAsk(this)) return
        DefaultBrowser.markAsked(this)
        runCatching { defaultBrowserLauncher.launch(DefaultBrowser.requestIntent(this)) }
    }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()

    // ── Confort : barre, gestes, recherche externe, accueil ───────────────

    private fun bindComfort() {
        pull = PullToRefresh(toolbarLayout.swipe, { current }, { chromeBusy() })
        homeBridge = HomeShortcutsBridge(this) { tabs }
        homeBridge.start()
        val bar = toolbarLayout.bar
        bar.allowed = { ComfortPrefs.swipeTabs(this) && !address.hasFocus() && !setup.isFullscreen }
        bar.hasNeighbour = { dir -> neighbour(dir) != null }
        bar.onSwipe = { dir -> neighbour(dir)?.let { switchTo(it) } }
        ComfortPrefs.addListener(onComfortChanged)
        applyComfort()
    }

    /** Réglages de confort et palette : barre, liste de suggestions, tirer pour actualiser. */
    private fun applyComfort() {
        toolbarLayout.apply()
        suggestions.fromBottom = toolbarLayout.isBottom
        pull.applyPrefs()
        if (!ComfortPrefs.hideOnScroll(this)) toolbarLayout.reveal()
    }

    /** Saisie, recherche dans la page, plein écran, grille… : ni repli ni geste de page. */
    private fun chromeBusy(): Boolean =
        address.hasFocus() || imeVisible || findBar.visibility == View.VISIBLE || suggestions.isShowing ||
            setup.isFullscreen || tabGridOrNull?.isShowing == true || onboarding?.isShowing == true

    /** Onglet voisin du même genre (normal / privé) : `+1` suivant, `-1` précédent. */
    private fun neighbour(dir: Int): BrowserTab? {
        val cur = current ?: return null
        val same = tabs.filter { it.isPrivate == cur.isPrivate }
        return same.getOrNull(same.indexOf(cur) + dir)
    }

    /** Recherche reçue au lancement : jouée quand un onglet est prêt. */
    private fun runPendingSearch() {
        val req = pendingSearch ?: return
        pendingSearch = null
        handleSearch(req)
    }

    /**
     * Carte WuOS, widget, autre appli ([SearchIntents]) : texte résolu comme
     * dans la barre d'adresse puis NyxGuard, dans un nouvel onglet ; vide →
     * barre d'adresse ; voix / QR → saisie correspondante.
     */
    private fun handleSearch(req: SearchIntents.Request) {
        tabGridOrNull?.dismiss()
        when {
            // Un seul chemin micro / QR : celui de la barre (fiche de
            // vérification NyxGuard avant toute ouverture d'un lien scanné).
            req.voice -> voiceQr.startVoice()
            req.qr -> voiceQr.startScan()
            req.query.isNotEmpty() -> {
                val resolved = NyxCore.safeResolveInput(req.query)
                if (resolved.isEmpty()) NyxToast.show(this, R.string.address_refused) else openTab(resolved)
            }
            else -> focusAddress()
        }
    }

    private fun focusAddress() {
        if (current == null) return
        toolbarLayout.reveal()
        address.requestFocus()
        address.selectAll()
        address.post {
            val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
            imm.showSoftInput(address, InputMethodManager.SHOW_IMPLICIT)
        }
    }

    /** Lecteur Nyx : onglet affiché, moments sans pastille, pause de la page. */
    private val lecteurHost = object : LecteurNyx.Ui.Host {
        override fun current(): BrowserTab? = this@MainActivity.current

        override fun busy(): Boolean = setup.isFullscreen || isInPictureInPictureMode

        /**
         * Le lecteur s'ouvre : vidéos et sons du document en pause, et la
         * vidéo regardée d'un cadre (iframe) via [VideoPip]. Au retour, la
         * WebView reprend (onResume) sans relancer sa vidéo.
         */
        override fun pauseSite(tab: BrowserTab) {
            tab.webViewOrNull?.evaluateJavascript(LecteurNyx.PAUSE_JS, null)
            pip.pauseVideo(tab)
        }
    }

    private val onboardingHost = object : Onboarding.Host {
        override fun themeChosen() = homeBridge.pushAll()
        override fun onboardingDone() = runPendingSearch()
    }

    // ── Retour, intents, cycle de vie ─────────────────────────────────────

    private fun onBack() {
        if (setup.isFullscreen) {
            setup.exitFullscreen(notifyPage = true)
            return
        }
        if (findBar.visibility == View.VISIBLE) {
            closeFindBar()
            return
        }
        if (address.hasFocus()) {
            hideKeyboard()
            address.clearFocus()
            return
        }
        val tab = current ?: return finish()
        when {
            tab.webView.canGoBack() -> tab.webView.goBack()
            tab.fromApp -> returnToApp(tab)
            tabs.size > 1 -> closeTab(tab)
            else -> finish()
        }
    }

    /** Retour à l'appli d'où venait le lien : Nyx s'efface d'abord, puis ferme l'onglet. */
    private fun returnToApp(tab: BrowserTab) {
        moveTaskToBack(true)
        closeTab(tab)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        // Retour du Lecteur Nyx (page inchangée ; bulle si la lecture a échoué).
        if (lecteur.handleIntent(intent)) return
        SearchIntents.parse(intent)?.let {
            handleSearch(it)
            return
        }
        val url = viewIntentUrl(intent) ?: return
        openTab(url, fromApp = sentByAnotherApp())
    }

    /**
     * Lien reçu à l'instant (`onCreate` / `onNewIntent`) d'une autre appli,
     * et non de Nyx lui-même (lecture, onglet reçu, appli web).
     */
    private fun sentByAnotherApp(): Boolean = referrer?.host != packageName

    /** URL http(s) d'un intent VIEW (lien ouvert depuis une autre app). */
    private fun viewIntentUrl(intent: Intent?): String? {
        if (intent?.action != Intent.ACTION_VIEW) return null
        val url = intent.dataString ?: return null
        val scheme = Uri.parse(url).scheme?.lowercase()
        return if (scheme == "http" || scheme == "https") url else null
    }

    override fun onResume() {
        super.onResume()
        current?.webView?.onResume()
        // Service de saisie peut-être changé dans Android (WuOS choisi) :
        // règle réappliquée aux onglets éveillés, sans attendre un nouvel onglet.
        val autofill = WuosPasswords.webViewAutofillMode(this)
        tabs.forEach { it.webViewOrNull?.importantForAutofill = autofill }
        // Retour dans l'app : synchronisation (Wi-Fi, appareil lié, ≤ 1/min).
        SyncRepo.autoSync(this)
        // Icône d'appli web tout juste ajoutée → on ouvre l'appli.
        WebAppInstaller.onHostResumed(this)
        // NyxGuard : listes de malveillance / hameçonnage, au plus une fois par jour.
        NyxGuardAndroid.refreshSecurityLists()
        // Mises à jour intégrées : au lancement, puis toutes les 15 min au plus.
        // Animation d'ouverture en cours : la proposition attend sa fin.
        if (splashOverlay == null) UpdateChecker.onResume(this, root) else updatesAfterSplash = true
        if (!isInPictureInPictureMode) pipSession = false
        // Réglage peut-être changé entre-temps.
        pip.update()
        lecteur.refresh()
        // Raccourcis reçus d'un appareil lié pendant l'absence.
        if (VaultRepo.isOpen) HomeShortcuts.syncFromVault(this)
    }

    override fun onPause() {
        suggestions.dismiss()
        WebAppInstaller.onHostPaused()
        // En miniature, la vidéo doit continuer : pas de onPause() WebView.
        if (!isInPictureInPictureMode) current?.webView?.onPause()
        CookieManager.getInstance().flush()
        NyxGuardAndroid.flush()
        session.flush()
        super.onPause()
    }

    override fun onStop() {
        session.flush()
        // Nyx en arrière-plan : aperçus des onglets privés oubliés.
        thumbnails.dropPrivate()
        // Miniature fermée : vidéo en pause, WebView mise au repos.
        if (pipSession) {
            pipSession = false
            pip.onClosed()
            current?.webView?.onPause()
        }
        super.onStop()
    }

    /** Avant Android 12 : bouton d'accueil pendant une vidéo → miniature. */
    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        pip.onUserLeaveHint()
    }

    override fun onPictureInPictureModeChanged(inPip: Boolean, newConfig: Configuration) {
        super.onPictureInPictureModeChanged(inPip, newConfig)
        if (inPip) {
            pipSession = true
            tabGridOrNull?.dismiss()
            findWasVisible = findBar.visibility == View.VISIBLE
            findViewById<View>(R.id.toolbar).visibility = View.GONE
            progress.visibility = View.GONE
            findBar.visibility = View.GONE
        } else {
            findViewById<View>(R.id.toolbar).visibility = View.VISIBLE
            toolbarLayout.reset()
            if (findWasVisible) findBar.visibility = View.VISIBLE
            refreshProgress()
        }
        pip.onPipModeChanged(inPip)
        lecteur.refresh()
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        // Mémoire basse : les cartes repassent en pastille + titre.
        if (level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW) thumbnails.trim()
    }

    override fun onDestroy() {
        uiHandler.removeCallbacksAndMessages(null)
        lecteur.release()
        UpdateChecker.removeListener(onUpdateState)
        ComfortPrefs.removeListener(onComfortChanged)
        homeBridge.release()
        pull.release()
        onboarding?.release()
        splashOverlay?.release()
        splashOverlay = null
        tabGridOrNull?.dismiss()
        capture.release()
        addresses.release()
        TabInbox.detach(this)
        suggestions.release()
        session.release()
        val hadPrivate = tabs.any { it.isPrivate }
        for (tab in tabs) {
            releaseTab(tab)
            tab.webViewOrNull?.let { setup.destroyWebView(it) }
        }
        tabs.clear()
        // Écran détruit avec des onglets privés : leur session s'efface aussi.
        if (hadPrivate) PrivateMode.wipe()
        current = null
        lastShown = null
        thumbnails.clear()
        super.onDestroy()
    }

    // ── Clients WebView ────────────────────────────────────────────────────

    private inner class TabClient(tab: BrowserTab) : WebViewSetup.Client(setup, tab, assetLoader) {

        override val watchStreams: Boolean get() = true

        /** Fil réseau : coalescé et posté au thread UI (jamais de travail ici). */
        override fun onStreamsChanged() {
            uiHandler.removeCallbacks(lecteurRefresh)
            uiHandler.post(lecteurRefresh)
        }

        override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
            tab.pageUrl = url ?: ""
            tab.addressOverride = null
            tab.title = ""
            pip.reset(view)
            if (tab === current) lecteur.refresh()
            SiteDarkening.follow(view, url)
            if (tab === current) {
                toolbarLayout.reveal()
                refreshAddress()
                refreshNav()
            }
        }

        override fun onPageFinished(view: WebView, url: String?) {
            if (url != null) tab.pageUrl = url
            // Premier onglet prêt : l'animation d'ouverture s'efface.
            if (tab === current) splashOverlay?.ready()
            if (!tab.isPrivate) capture.onPageFinished(view, url)
            if (!tab.isPrivate) addresses.onPageFinished(view, url)
            if (tab === current) {
                refreshAddress()
                refreshNav()
            }
            if (!tab.isPrivate) session.scheduleSave()
        }

        override fun doUpdateVisitedHistory(view: WebView, url: String?, isReload: Boolean) {
            if (url != null) {
                tab.pageUrl = url
                // Navigation privée : rien dans l'historique.
                if (!tab.isPrivate) VaultRepo.recordVisit(tab, url, isReload)
            }
            if (tab === current) {
                refreshAddress()
                refreshNav()
            }
            // Navigations internes à la page (history.pushState) : pas de onPageFinished.
            if (!tab.isPrivate) session.scheduleSave()
        }

        /** Renderer mort : la WebView est inutilisable, on la remplace. */
        override fun onRendererGone() = closeTab(tab)
    }

    private inner class TabChromeClient(tab: BrowserTab) : WebViewSetup.Chrome(setup, tab) {
        override fun onProgressChanged(view: WebView, newProgress: Int) {
            tab.progress = newProgress
            if (tab === current) refreshProgress()
        }

        /** Favicon : pastille de la grille ; icône d'un raccourci (onglets normaux seulement). */
        override fun onReceivedIcon(view: WebView, icon: Bitmap?) {
            thumbnails.setIcon(tab, icon)
            if (!tab.isPrivate) HomeShortcuts.onIcon(this@MainActivity, tab.pageUrl, icon)
        }

        override fun onReceivedTitle(view: WebView, title: String?) {
            tab.title = title ?: ""
            if (!tab.isPrivate) {
                VaultRepo.retitle(tab, tab.pageUrl, tab.title)
                session.scheduleSave()
            }
        }
    }

    private companion object {
        const val MENU_FIND = 1
        const val MENU_NEW_TAB = 2
        const val MENU_BOOKMARK = 3
        const val MENU_BOOKMARKS = 4
        const val MENU_HISTORY = 5
        const val MENU_PASSWORDS = 6
        const val MENU_SETTINGS = 7
        const val MENU_DESKTOP = 8
        const val MENU_INSTALL = 9
        const val MENU_SOURCE = 10
        const val MENU_CONSOLE = 11
        const val MENU_GUARD_ALLOW = 12
        const val MENU_UPDATE = 13
        const val MENU_PRIVATE_TAB = 14
        const val MENU_READER = 15
        const val MENU_NO_DARKEN = 16
        // Confort (téléchargements) : valeur à part, loin des ajouts voisins.
        const val MENU_DOWNLOADS = 40

        // Confort (raccourcis, onglets fermés).
        const val MENU_ADD_HOME = 50
        const val MENU_REOPEN_CLOSED = 51
        const val MENU_SEND_TAB = 41
        const val MENU_WUCINE = 52

        // Groupes du menu principal (séparateur entre deux groupes).
        const val GROUP_UPDATE = 0
        const val GROUP_PAGE = 1
        const val GROUP_TOOLS = 2
        const val GROUP_LIBRARY = 3
        const val GROUP_APP = 4

        /** Effacement des restes privés, une fois l'interface affichée. */
        const val PURGE_DELAY_MS = 2500L
        /** Proposition « navigateur par défaut » : après l'ouverture, sans gêner. */
        const val DEFAULT_ASK_DELAY_MS = 3200L
    }
}
