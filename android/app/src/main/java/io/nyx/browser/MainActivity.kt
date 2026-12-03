package io.nyx.browser

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.AnimatorSet
import android.animation.ObjectAnimator
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.text.TextUtils
import android.view.Gravity
import android.view.KeyEvent
import android.view.Menu
import android.view.View
import android.view.ViewGroup
import android.view.animation.DecelerateInterpolator
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.CookieManager
import android.webkit.WebView
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.splashscreen.SplashScreen
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.core.widget.doAfterTextChanged
import androidx.webkit.WebViewAssetLoader
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.button.MaterialButton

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

    /** Miniature automatique des vidéos (cf. [VideoPip]). */
    private lateinit var pip: VideoPip

    /** Entré en miniature et pas encore revenu en plein écran. */
    private var pipSession = false
    private var findWasVisible = false

    /**
     * WebView communes (sécurité, NyxGuard, téléchargements, fichiers, plein
     * écran, permissions, Version ordinateur) — partagé avec [WebAppActivity].
     */
    private val setup = WebViewSetup(this) { it in tabs }

    /** Favoris / Historique / Mots de passe : l'URL choisie s'ouvre dans l'onglet courant. */
    private val libraryLauncher =
        registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            val url = result.data?.getStringExtra(LibraryActivity.EXTRA_URL)
            if (result.resultCode == Activity.RESULT_OK && url != null) openFromLibrary(url)
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        val splash = installSplashScreen()
        super.onCreate(savedInstanceState)
        setupSplashExit(splash)
        // « Suivre WuOS » : les onglets vivent ici, on re-teinte sans recréer.
        NyxTheme.track(this) { onPaletteChanged() }

        WindowCompat.setDecorFitsSystemWindows(window, false)
        setContentView(R.layout.activity_main)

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
            WindowInsetsCompat.CONSUMED
        }

        assetLoader = NewTabPage.loader(this)
        capture = PasswordCapture(this)
        pip = VideoPip(this, { current }, { setup.isFullscreen })
        setup.onFullscreenChanged = { pip.update() }
        // NyxGuard : nouvelle fenêtre autorisée → onglet d'arrière-plan.
        setup.onPopup = { _, url -> openTab(url, foreground = false) }
        bindChrome()

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() = onBack()
        })

        openTab(viewIntentUrl(intent))
        // Coffre : ouverture silencieuse (clé d'appareil), sinon bienvenue
        // ou mot de passe principal. La navigation n'attend pas.
        VaultDialogs.start(this) {
            current?.let { capture.onPageFinished(it.webView, it.pageUrl) }
            // Appareils liés : synchronisation à l'ouverture (Wi-Fi seulement).
            SyncRepo.autoSync(this)
        }
    }

    // ── Splash ─────────────────────────────────────────────────────────────

    /** Sortie du splash : icône agrandie + fondu, 300 ms, décélérée. */
    private fun setupSplashExit(splash: SplashScreen) {
        splash.setOnExitAnimationListener { provider ->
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
        for (tab in tabs) tab.webView.setBackgroundColor(p.canvas)
    }

    /** Palette changée (WuOS ou réglage) : interface re-teinte, Nouvel onglet relu. */
    private fun onPaletteChanged() {
        applyPalette()
        for (tab in tabs) if (NewTabPage.isNewTab(tab.pageUrl)) tab.webView.reload()
    }

    // ── Barre d'outils ─────────────────────────────────────────────────────

    private fun bindChrome() {
        btnBack.setOnClickListener { current?.webView?.takeIf { it.canGoBack() }?.goBack() }
        btnForward.setOnClickListener { current?.webView?.takeIf { it.canGoForward() }?.goForward() }
        btnReload.setOnClickListener { current?.webView?.reload() }
        btnTabs.setOnClickListener { showTabSwitcher() }
        btnTabs.setOnLongClickListener {
            showQuickMenu(it)
            true
        }
        btnMenu.setOnClickListener { showMainMenu(it) }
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
            if (!hasFocus) refreshAddress()
        }
    }

    private fun submitAddress() {
        val tab = current ?: return
        val resolved = NyxCore.safeResolveInput(address.text.toString())
        if (resolved.isEmpty()) {
            Toast.makeText(this, R.string.address_refused, Toast.LENGTH_SHORT).show()
            return
        }
        hideKeyboard()
        address.clearFocus()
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
        val menu = PopupMenu(NyxTheme.ui(this), anchor)
        menu.menu.add(Menu.NONE, MENU_FIND, Menu.NONE, R.string.find_in_page)
        menu.menu.add(Menu.NONE, MENU_NEW_TAB, Menu.NONE, R.string.new_tab)
        menu.setOnMenuItemClickListener { item ->
            when (item.itemId) {
                MENU_FIND -> openFindBar()
                MENU_NEW_TAB -> openTab(null)
            }
            true
        }
        menu.show()
    }

    /**
     * Menu principal (bouton ⋮, à droite du compteur d'onglets) : favori,
     * onglet, recherche, Version ordinateur, appli web, code source,
     * console, bibliothèque, réglages.
     */
    private fun showMainMenu(anchor: View) {
        val menu = PopupMenu(NyxTheme.ui(this), anchor)
        val tab = current
        val url = tab?.pageUrl.orEmpty()
        val canStar = bookmarkable(url)
        val starred = canStar && VaultRepo.bookmarkId(url) >= 0
        val star = menu.menu.add(
            Menu.NONE, MENU_BOOKMARK, Menu.NONE,
            if (starred) R.string.bookmark_remove else R.string.bookmark_add,
        )
        star.isEnabled = canStar
        menu.menu.add(Menu.NONE, MENU_NEW_TAB, Menu.NONE, R.string.new_tab)
        menu.menu.add(Menu.NONE, MENU_FIND, Menu.NONE, R.string.find_in_page)
        menu.menu.add(Menu.NONE, MENU_DESKTOP, Menu.NONE, R.string.menu_desktop).apply {
            isCheckable = true
            isChecked = tab?.desktop == true
            isEnabled = tab != null
        }
        menu.menu.add(Menu.NONE, MENU_INSTALL, Menu.NONE, R.string.menu_install).isEnabled =
            tab != null && NyxCore.safeCanInstall(url)
        menu.menu.add(Menu.NONE, MENU_SOURCE, Menu.NONE, R.string.menu_source).isEnabled =
            tab != null && bookmarkable(url)
        menu.menu.add(Menu.NONE, MENU_CONSOLE, Menu.NONE, R.string.menu_console).isEnabled = tab != null
        menu.menu.add(Menu.NONE, MENU_BOOKMARKS, Menu.NONE, R.string.bookmarks_title)
        menu.menu.add(Menu.NONE, MENU_HISTORY, Menu.NONE, R.string.history_title)
        menu.menu.add(Menu.NONE, MENU_PASSWORDS, Menu.NONE, R.string.passwords_title)
        menu.menu.add(
            Menu.NONE, MENU_GUARD_ALLOW, Menu.NONE,
            getString(R.string.guard_menu_allow, tab?.blocked?.get() ?: 0),
        ).apply {
            isCheckable = true
            isChecked = canStar && NyxGuardAndroid.isAllowed(url)
            isEnabled = canStar
        }
        menu.menu.add(Menu.NONE, MENU_SETTINGS, Menu.NONE, R.string.settings_title)
        menu.setOnMenuItemClickListener { item ->
            when (item.itemId) {
                MENU_BOOKMARK -> toggleBookmark()
                MENU_NEW_TAB -> openTab(null)
                MENU_FIND -> openFindBar()
                MENU_DESKTOP -> toggleDesktop()
                MENU_INSTALL -> tab?.let { WebAppInstaller.start(this, it.webView, it.pageUrl) }
                MENU_SOURCE -> tab?.let { PageTools.viewSource(this, it.webView, it.pageUrl) }
                MENU_CONSOLE -> tab?.let { PageTools.showConsole(this, it.console, tabLabel(it)) }
                MENU_BOOKMARKS -> openLibrary(LibraryActivity.MODE_BOOKMARKS)
                MENU_HISTORY -> openLibrary(LibraryActivity.MODE_HISTORY)
                MENU_PASSWORDS -> openLibrary(LibraryActivity.MODE_PASSWORDS)
                MENU_GUARD_ALLOW -> tab?.let { toggleGuardAllow(it) }
                MENU_SETTINGS -> startActivity(
                    Intent(this, SettingsActivity::class.java)
                        .putExtra(GuardSettings.EXTRA_PAGE_BLOCKED, tab?.blocked?.get() ?: 0),
                )
            }
            true
        }
        menu.show()
    }

    /** Version ordinateur : bascule l'onglet, choix retenu pour le site, rechargement. */
    private fun toggleDesktop() {
        val tab = current ?: return
        val on = !tab.desktop
        DesktopMode.remember(this, tab.pageUrl, on)
        setup.setDesktop(tab, on, reload = true)
        Toast.makeText(this, if (on) R.string.desktop_on else R.string.desktop_off, Toast.LENGTH_SHORT).show()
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
        Toast.makeText(this, getString(msg, host), Toast.LENGTH_SHORT).show()
    }

    private fun bookmarkable(url: String): Boolean =
        (url.startsWith("https://") || url.startsWith("http://")) && !NewTabPage.isNewTab(url)

    /** Étoile : ajoute ou retire la page courante des favoris (coffre). */
    private fun toggleBookmark() {
        val tab = current ?: return
        val url = tab.pageUrl
        if (!VaultRepo.isOpen) {
            Toast.makeText(this, R.string.vault_locked, Toast.LENGTH_SHORT).show()
            return
        }
        if (!bookmarkable(url)) return
        val id = VaultRepo.bookmarkId(url)
        val message = if (id >= 0) {
            if (NyxVault.bookmarkDelete(id)) R.string.bookmark_removed else R.string.bookmark_failed
        } else {
            if (NyxVault.bookmarkAdd(url, tab.title) >= 0) R.string.bookmark_added else R.string.bookmark_failed
        }
        Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
    }

    private fun openLibrary(mode: String) {
        libraryLauncher.launch(Intent(this, LibraryActivity::class.java).putExtra(LibraryActivity.EXTRA_MODE, mode))
    }

    private fun openFromLibrary(url: String) {
        val scheme = Uri.parse(url).scheme?.lowercase()
        if (scheme != "http" && scheme != "https") return
        val tab = current
        if (tab == null) openTab(url) else load(tab, url)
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
        val url = tab.pageUrl
        address.setText(if (NewTabPage.isNewTab(url)) "" else url)
    }

    private fun refreshNav() {
        val wv = current?.webView ?: return
        btnBack.isEnabled = wv.canGoBack()
        btnBack.alpha = if (btnBack.isEnabled) 1f else 0.35f
        btnForward.isEnabled = wv.canGoForward()
        btnForward.alpha = if (btnForward.isEnabled) 1f else 0.35f
    }

    private fun refreshProgress() {
        val p = current?.progress ?: 100
        progress.progress = p
        progress.visibility = if (p in 1..99) View.VISIBLE else View.INVISIBLE
    }

    private fun refreshTabCount() {
        btnTabs.text = if (tabs.size > 99) ":D" else tabs.size.toString()
    }

    private fun refreshChrome() {
        refreshAddress()
        refreshNav()
        refreshProgress()
        refreshTabCount()
    }

    // ── Onglets ────────────────────────────────────────────────────────────

    /** `foreground = false` : popup autorisé par NyxGuard, ouvert sans quitter la page. */
    private fun openTab(url: String?, foreground: Boolean = true) {
        // Contexte thématisé : prefers-color-scheme suit le `light` de WuOS.
        val webView = WebView(NyxTheme.ui(this))
        val tab = BrowserTab(webView)
        val target = url ?: VaultRepo.homeUrl().ifEmpty { NewTabPage.URL }
        setup.configure(tab, target)
        webView.webViewClient = TabClient(tab)
        webView.webChromeClient = TabChromeClient(tab)
        webView.setFindListener { activeMatchOrdinal, numberOfMatches, _ ->
            onFindResult(tab, activeMatchOrdinal, numberOfMatches)
        }
        capture.attach(webView)
        pip.attach(webView)
        tabs.add(tab)
        if (foreground) {
            switchTo(tab)
        } else {
            webView.onPause()
            refreshTabCount()
            Toast.makeText(this, R.string.guard_popup_tab, Toast.LENGTH_SHORT).show()
        }
        load(tab, target)
    }

    private fun switchTo(tab: BrowserTab) {
        val previous = current
        setup.fullscreenTab?.let { if (it !== tab) setup.exitFullscreen(notifyPage = true) }
        if (previous !== tab) closeFindBar()
        if (previous != null && previous !== tab) {
            previous.webView.onPause()
            container.removeView(previous.webView)
        }
        current = tab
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
        refreshChrome()
        pip.update()
    }

    private fun closeTab(tab: BrowserTab) {
        val index = tabs.indexOf(tab)
        if (index < 0) return
        tabs.removeAt(index)
        releaseTab(tab)
        if (current === tab) current = null
        setup.destroyWebView(tab.webView)
        when {
            tabs.isEmpty() -> openTab(null)
            current == null -> switchTo(tabs[minOf(index, tabs.size - 1)])
            else -> refreshTabCount()
        }
    }

    /** Rend la main à la page : aucun callback WebView ne survit à l'onglet. */
    private fun releaseTab(tab: BrowserTab) {
        if (tab === current) closeFindBar()
        setup.releaseTab(tab)
        pip.detach(tab.webView)
    }

    // ── Sélecteur d'onglets ────────────────────────────────────────────────

    private fun showTabSwitcher() {
        val dialog = BottomSheetDialog(NyxTheme.ui(this))
        val pad = dp(16)
        val palette = NyxTheme.of(this)

        val list = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
            setBackgroundColor(NyxTheme.color(this@MainActivity, R.color.nyx_surface))
        }

        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        header.addView(
            TextView(this).apply {
                text = getString(R.string.tabs_title)
                textSize = 18f
                setTextColor(NyxTheme.color(this@MainActivity, R.color.nyx_text))
                NyxTheme.font(this, palette)
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
        )
        header.addView(
            MaterialButton(this).apply {
                text = getString(R.string.new_tab)
                NyxTheme.tint(this, palette)
                setOnClickListener {
                    dialog.dismiss()
                    openTab(null)
                }
            },
        )
        list.addView(header)

        for (tab in tabs.toList()) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = dp(48)
            }
            val label = TextView(this).apply {
                text = tabLabel(tab)
                textSize = 15f
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                val color = if (tab === current) R.color.nyx_aurora else R.color.nyx_text
                setTextColor(NyxTheme.color(this@MainActivity, color))
                NyxTheme.font(this, palette)
                setPadding(0, dp(12), dp(8), dp(12))
                setOnClickListener {
                    dialog.dismiss()
                    switchTo(tab)
                }
            }
            row.addView(label, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            row.addView(
                ImageButton(this).apply {
                    setImageResource(R.drawable.ic_close)
                    if (palette.following) imageTintList = ColorStateList.valueOf(palette.text2)
                    contentDescription = getString(R.string.cd_close_tab)
                    setBackgroundResource(android.R.color.transparent)
                    setOnClickListener {
                        list.removeView(row)
                        val wasLast = tabs.size == 1
                        closeTab(tab)
                        if (wasLast) dialog.dismiss()
                    }
                },
                LinearLayout.LayoutParams(dp(44), dp(44)),
            )
            list.addView(row)
        }

        dialog.setContentView(ScrollView(this).apply { addView(list) })
        dialog.show()
    }

    private fun tabLabel(tab: BrowserTab): String = when {
        NewTabPage.isNewTab(tab.pageUrl) || tab.pageUrl.isEmpty() -> getString(R.string.new_tab)
        tab.title.isNotBlank() -> tab.title
        else -> tab.pageUrl
    }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()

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
            tabs.size > 1 -> closeTab(tab)
            else -> finish()
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        val url = viewIntentUrl(intent) ?: return
        openTab(url)
    }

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
        // Retour dans l'app : synchronisation (Wi-Fi, appareil lié, ≤ 1/min).
        SyncRepo.autoSync(this)
        // Icône d'appli web tout juste ajoutée → on ouvre l'appli.
        WebAppInstaller.onHostResumed(this)
        // Mises à jour intégrées : au plus une vérification par 24 h.
        UpdateChecker.onResume(this, root)
        if (!isInPictureInPictureMode) pipSession = false
        // Réglage peut-être changé entre-temps.
        pip.update()
    }

    override fun onPause() {
        WebAppInstaller.onHostPaused()
        // En miniature, la vidéo doit continuer : pas de onPause() WebView.
        if (!isInPictureInPictureMode) current?.webView?.onPause()
        CookieManager.getInstance().flush()
        NyxGuardAndroid.flush()
        super.onPause()
    }

    override fun onStop() {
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
            findWasVisible = findBar.visibility == View.VISIBLE
            findViewById<View>(R.id.toolbar).visibility = View.GONE
            progress.visibility = View.GONE
            findBar.visibility = View.GONE
        } else {
            findViewById<View>(R.id.toolbar).visibility = View.VISIBLE
            if (findWasVisible) findBar.visibility = View.VISIBLE
            refreshProgress()
        }
        pip.onPipModeChanged(inPip)
    }

    override fun onDestroy() {
        capture.release()
        for (tab in tabs) {
            releaseTab(tab)
            setup.destroyWebView(tab.webView)
        }
        tabs.clear()
        current = null
        super.onDestroy()
    }

    // ── Clients WebView ────────────────────────────────────────────────────

    private inner class TabClient(tab: BrowserTab) : WebViewSetup.Client(setup, tab, assetLoader) {

        override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
            tab.pageUrl = url ?: ""
            tab.title = ""
            pip.reset(view)
            if (tab === current) {
                refreshAddress()
                refreshNav()
            }
        }

        override fun onPageFinished(view: WebView, url: String?) {
            if (url != null) tab.pageUrl = url
            capture.onPageFinished(view, url)
            if (tab === current) {
                refreshAddress()
                refreshNav()
            }
        }

        override fun doUpdateVisitedHistory(view: WebView, url: String?, isReload: Boolean) {
            if (url != null) {
                tab.pageUrl = url
                VaultRepo.recordVisit(tab, url, isReload)
            }
            if (tab === current) {
                refreshAddress()
                refreshNav()
            }
        }

        /** Renderer mort : la WebView est inutilisable, on la remplace. */
        override fun onRendererGone() = closeTab(tab)
    }

    private inner class TabChromeClient(tab: BrowserTab) : WebViewSetup.Chrome(setup, tab) {
        override fun onProgressChanged(view: WebView, newProgress: Int) {
            tab.progress = newProgress
            if (tab === current) refreshProgress()
        }

        override fun onReceivedTitle(view: WebView, title: String?) {
            tab.title = title ?: ""
            VaultRepo.retitle(tab, tab.pageUrl, tab.title)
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
    }
}
