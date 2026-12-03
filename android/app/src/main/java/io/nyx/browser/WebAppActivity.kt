package io.nyx.browser

import android.app.ActivityManager
import android.content.Intent
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.text.TextUtils
import android.view.Gravity
import android.view.Menu
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.core.graphics.ColorUtils
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

/**
 * Appli web installée : une WebView plein écran, sans barre ni interface
 * Nyx, dans sa propre tâche (icône et nom dans les Récents). Seule la barre
 * d'état prend la couleur de l'appli.
 *
 * Sécurité (comme les PWA de Chrome) : dès que la page sort de la portée de
 * l'appli (connexion OAuth, autre site…), une barre fine apparaît avec
 * l'origine réellement chargée, signalée ; elle disparaît au retour.
 * Même processus que le navigateur → mêmes cookies : la session reste
 * ouverte. Coffre, capture et pré-remplissage des mots de passe, NyxGuard,
 * téléchargements, fichiers, plein écran et permissions : [WebViewSetup] et
 * [PasswordCapture], identiques aux onglets.
 *
 * Un lien suivi par l'utilisateur hors de la portée s'ouvre dans Nyx ; une
 * redirection (connexion OAuth…) reste dans l'appli, origine signalée.
 */
class WebAppActivity : AppCompatActivity() {

    private lateinit var app: InstalledApp
    private lateinit var tab: BrowserTab
    private lateinit var capture: PasswordCapture
    private lateinit var originView: TextView
    private lateinit var bar: LinearLayout
    private lateinit var column: LinearLayout
    private var topInset = 0
    private lateinit var progress: ProgressBar
    private var barColor: Int = 0
    private var barForeground: Int = Color.WHITE
    private var alive = false

    /** Miniature automatique des vidéos, comme dans le navigateur. */
    private var pip: VideoPip? = null
    private var pipSession = false
    private var barWasVisible = false

    private val setup = WebViewSetup(this) { alive && it === tab }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val id = WebAppStore.idFrom(intent)
        val found = id?.let { WebAppStore.get(this, it) }
        if (found == null) {
            Toast.makeText(this, R.string.webapp_missing, Toast.LENGTH_SHORT).show()
            finishAndRemoveTask()
            return
        }
        app = found
        // Sans theme_color : barre d'état aux couleurs de Nyx / WuOS, re-teinte
        // si WuOS change de thème pendant que l'appli vit.
        NyxTheme.track(this) {
            if (app.themeColor == null) applyBarColors()
            // Page Nouvel onglet ouverte dans l'appli : recolorée à chaud.
            if (alive && NewTabPage.isNewTab(tab.pageUrl)) NewTabPage.applyLive(this, tab.webView)
        }
        computeBarColors()

        WindowCompat.setDecorFitsSystemWindows(window, false)
        applySystemBars()

        val icon = WebAppStore.loadIcon(this, app.id)
        applyTaskDescription(icon)

        val frame = FrameLayout(this)
        // Fond = couleur de l'appli : c'est elle qui teinte la barre d'état.
        column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(barColor)
        }
        bar = buildBar()
        bar.visibility = View.GONE // dans la portée : aucune barre Nyx
        column.addView(bar)
        progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100
            isIndeterminate = false
            progressTintList = ColorStateList.valueOf(NyxTheme.color(this@WebAppActivity, R.color.nyx_aurora))
            progressBackgroundTintList = ColorStateList.valueOf(Color.TRANSPARENT)
            visibility = View.INVISIBLE
        }
        column.addView(progress, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, NyxUi.dp(this, 2)))
        val container = FrameLayout(this).apply {
            setBackgroundColor(NyxTheme.color(this@WebAppActivity, R.color.nyx_void))
        }
        column.addView(container, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        frame.addView(column)
        val fullscreen = FrameLayout(this).apply {
            setBackgroundColor(Color.BLACK)
            visibility = View.GONE
        }
        frame.addView(fullscreen)
        setContentView(frame)
        setup.fullscreen = fullscreen

        // Contenu sous la barre d'état ; la barre d'origine (hors portée)
        // prend l'encoche à sa charge quand elle est visible.
        ViewCompat.setOnApplyWindowInsetsListener(column) { v, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or
                    WindowInsetsCompat.Type.displayCutout() or
                    WindowInsetsCompat.Type.ime(),
            )
            topInset = bars.top
            v.setPadding(bars.left, v.paddingTop, bars.right, bars.bottom)
            applyTopInset()
            WindowInsetsCompat.CONSUMED
        }

        // Contexte thématisé : prefers-color-scheme suit le `light` de WuOS.
        val webView = WebView(NyxTheme.ui(this))
        tab = BrowserTab(webView)
        alive = true
        setup.configure(tab, app.startUrl)
        webView.webViewClient = AppClient(tab)
        webView.webChromeClient = AppChrome(tab)
        capture = PasswordCapture(this)
        capture.attach(webView)
        pip = VideoPip(this, { if (alive) tab else null }, { setup.isFullscreen }).also { it.attach(webView) }
        setup.onFullscreenChanged = { pip?.update() }
        container.addView(webView, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() = onBack()
        })

        setup.prepareLoad(tab, app.startUrl)
        webView.loadUrl(app.startUrl)
        showOrigin(app.startUrl)
        // Coffre : clé d'appareil silencieuse, sinon mot de passe principal.
        VaultDialogs.start(this) { capture.onPageFinished(webView, tab.pageUrl) }
    }

    private fun computeBarColors() {
        barColor = (app.themeColor ?: NyxTheme.of(this).bar) or OPAQUE
        barForeground = if (ColorUtils.calculateLuminance(barColor) > 0.5) Color.BLACK else Color.WHITE
    }

    private fun applySystemBars() {
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = barForeground == Color.BLACK
            isAppearanceLightNavigationBars = NyxTheme.of(this@WebAppActivity).light
        }
    }

    /** Palette Nyx / WuOS changée (appli sans theme_color) : barres re-teintes. */
    private fun applyBarColors() {
        computeBarColors()
        applySystemBars()
        column.setBackgroundColor(barColor)
        bar.setBackgroundColor(barColor)
        val tint = ColorStateList.valueOf(barForeground)
        for (i in 0 until bar.childCount) {
            when (val v = bar.getChildAt(i)) {
                is ImageButton -> v.imageTintList = tint
                is LinearLayout -> (v.getChildAt(0) as? TextView)?.setTextColor(barForeground)
            }
        }
        progress.progressTintList = ColorStateList.valueOf(NyxTheme.of(this).accent)
        showOrigin(tab.pageUrl.ifEmpty { app.startUrl })
        applyTaskDescription(WebAppStore.loadIcon(this, app.id))
    }

    private fun buildBar(): LinearLayout {
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(barColor)
            val h = NyxUi.dp(this@WebAppActivity, 4)
            setPadding(h, h, h, h)
        }
        val size = resources.getDimensionPixelSize(R.dimen.toolbar_button)
        fun button(iconRes: Int, description: Int, onClick: (View) -> Unit) = ImageButton(this).apply {
            setImageResource(iconRes)
            imageTintList = ColorStateList.valueOf(barForeground)
            contentDescription = getString(description)
            setBackgroundResource(android.R.color.transparent)
            setOnClickListener { onClick(it) }
        }
        bar.addView(button(R.drawable.ic_back, R.string.cd_back) { onBack() }, LinearLayout.LayoutParams(size, size))
        val titles = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(NyxUi.dp(this@WebAppActivity, 4), 0, NyxUi.dp(this@WebAppActivity, 4), 0)
        }
        titles.addView(TextView(this).apply {
            text = app.label
            textSize = 15f
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            setTextColor(barForeground)
        })
        originView = TextView(this).apply {
            textSize = 12f
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.START
            setTextColor(ColorUtils.setAlphaComponent(barForeground, 0xCC))
        }
        titles.addView(originView)
        bar.addView(titles, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        bar.addView(button(R.drawable.ic_reload, R.string.cd_reload) { tab.webView.reload() }, LinearLayout.LayoutParams(size, size))
        bar.addView(
            button(R.drawable.ic_more, R.string.cd_menu) { showMenu(it) },
            LinearLayout.LayoutParams(resources.getDimensionPixelSize(R.dimen.toolbar_menu_width), size),
        )
        return bar
    }

    private fun applyTopInset() {
        if (bar.visibility == View.VISIBLE) {
            column.setPadding(column.paddingLeft, 0, column.paddingRight, column.paddingBottom)
            bar.setPadding(bar.paddingLeft, topInset + NyxUi.dp(this, 2), bar.paddingRight, bar.paddingBottom)
        } else {
            column.setPadding(column.paddingLeft, topInset, column.paddingRight, column.paddingBottom)
        }
    }

    /** Barre d'origine : invisible dans la portée, affichée et signalée hors portée. */
    private fun showOrigin(url: String) {
        val uri = Uri.parse(url)
        val scheme = uri.scheme?.lowercase().orEmpty()
        val host = uri.host.orEmpty()
        val port = if (uri.port > 0) ":${uri.port}" else ""
        val origin = if (host.isEmpty()) url else "$scheme://$host$port"
        val outside = (scheme == "http" || scheme == "https") && !NyxCore.safeInScope(app.scope, url)
        originView.text = if (outside) getString(R.string.webapp_outside, origin) else origin
        originView.setTextColor(
            if (outside) NyxTheme.color(this, R.color.nyx_error) else ColorUtils.setAlphaComponent(barForeground, 0xCC),
        )
        if (outside) originView.setBackgroundColor(NyxTheme.color(this, R.color.nyx_deep)) else originView.background = null
        val visibility = if (outside) View.VISIBLE else View.GONE
        if (bar.visibility != visibility) {
            bar.visibility = visibility
            applyTopInset()
        }
    }

    @Suppress("DEPRECATION")
    private fun applyTaskDescription(icon: Bitmap?) {
        // Constructeur (String, Bitmap, Int) : présent de l'API 21 à 35,
        // déprécié (API 28) au profit des variantes par ressource / Builder,
        // inutilisables ici (icône téléchargée). Couleur forcément opaque.
        setTaskDescription(ActivityManager.TaskDescription(app.label, icon, barColor))
    }

    private fun showMenu(anchor: View) {
        val menu = PopupMenu(NyxTheme.ui(this), anchor)
        menu.menu.add(Menu.NONE, MENU_OPEN_IN_NYX, Menu.NONE, R.string.webapp_open_in_nyx)
        menu.menu.add(Menu.NONE, MENU_DESKTOP, Menu.NONE, R.string.menu_desktop).apply {
            isCheckable = true
            isChecked = tab.desktop
        }
        menu.menu.add(Menu.NONE, MENU_SOURCE, Menu.NONE, R.string.menu_source)
        menu.menu.add(Menu.NONE, MENU_CONSOLE, Menu.NONE, R.string.menu_console)
        menu.menu.add(Menu.NONE, MENU_UNINSTALL, Menu.NONE, R.string.webapp_uninstall)
        menu.setOnMenuItemClickListener { item ->
            when (item.itemId) {
                MENU_OPEN_IN_NYX -> openInNyx(tab.pageUrl.ifEmpty { app.startUrl })
                MENU_DESKTOP -> {
                    val on = !tab.desktop
                    DesktopMode.remember(this, tab.pageUrl.ifEmpty { app.startUrl }, on)
                    setup.setDesktop(tab, on, reload = true)
                }
                MENU_SOURCE -> PageTools.viewSource(this, tab.webView, tab.pageUrl)
                MENU_CONSOLE -> PageTools.showConsole(this, tab.console, app.label)
                MENU_UNINSTALL -> confirmUninstall()
            }
            true
        }
        menu.show()
    }

    private fun confirmUninstall() {
        NyxTheme.dialog(this)
            .setTitle(getString(R.string.webapp_uninstall_title, app.label))
            .setMessage(R.string.webapp_uninstall_message)
            .setPositiveButton(R.string.webapp_uninstall) { _, _ ->
                WebAppStore.uninstall(this, app.id)
                finishAndRemoveTask()
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    /** Ouvre l'URL dans un onglet du navigateur (sa propre tâche). */
    private fun openInNyx(url: String) {
        val scheme = Uri.parse(url).scheme?.lowercase()
        if (scheme != "http" && scheme != "https") return
        startActivity(
            Intent(Intent.ACTION_VIEW, Uri.parse(url))
                .setClass(this, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }

    private fun onBack() {
        when {
            setup.isFullscreen -> setup.exitFullscreen(notifyPage = true)
            tab.webView.canGoBack() -> tab.webView.goBack()
            else -> finish()
        }
    }

    override fun onResume() {
        super.onResume()
        if (alive) tab.webView.onResume()
        if (!isInPictureInPictureMode) pipSession = false
        pip?.update()
    }

    override fun onStop() {
        // Miniature fermée : vidéo en pause, WebView mise au repos.
        if (pipSession && alive) {
            pipSession = false
            pip?.onClosed()
            tab.webView.onPause()
        }
        super.onStop()
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        pip?.onUserLeaveHint()
    }

    override fun onPictureInPictureModeChanged(inPip: Boolean, newConfig: Configuration) {
        super.onPictureInPictureModeChanged(inPip, newConfig)
        if (!alive) return
        if (inPip) {
            pipSession = true
            barWasVisible = bar.visibility == View.VISIBLE
            bar.visibility = View.GONE
            progress.visibility = View.GONE
        } else {
            if (barWasVisible) bar.visibility = View.VISIBLE
        }
        applyTopInset()
        pip?.onPipModeChanged(inPip)
    }

    override fun onPause() {
        // En miniature, la vidéo doit continuer : pas de onPause() WebView.
        if (alive && !isInPictureInPictureMode) tab.webView.onPause()
        CookieManager.getInstance().flush()
        super.onPause()
    }

    override fun onDestroy() {
        if (alive) {
            alive = false
            capture.release()
            pip?.detach(tab.webView)
            setup.releaseTab(tab)
            setup.destroyWebView(tab.webView)
        }
        super.onDestroy()
    }

    // ── Clients WebView ────────────────────────────────────────────────────

    private inner class AppClient(tab: BrowserTab) : WebViewSetup.Client(setup, tab, null) {

        override fun onMainFrameNavigation(view: WebView, request: WebResourceRequest): Boolean {
            val url = request.url.toString()
            if (!NyxCore.safeInScope(app.scope, url) && !request.isRedirect && request.hasGesture()) {
                openInNyx(url)
                return true
            }
            return super.onMainFrameNavigation(view, request)
        }

        override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
            tab.pageUrl = url ?: ""
            pip?.reset(view)
            if (url != null) showOrigin(url)
        }

        override fun onPageFinished(view: WebView, url: String?) {
            if (url != null) tab.pageUrl = url
            capture.onPageFinished(view, url)
        }

        override fun doUpdateVisitedHistory(view: WebView, url: String?, isReload: Boolean) {
            if (url != null) {
                tab.pageUrl = url
                showOrigin(url)
            }
        }

        /** Renderer mort : on relance l'appli proprement. */
        override fun onRendererGone() {
            if (!isFinishing) recreate()
        }
    }

    private inner class AppChrome(tab: BrowserTab) : WebViewSetup.Chrome(setup, tab) {
        override fun onProgressChanged(view: WebView, newProgress: Int) {
            tab.progress = newProgress
            progress.progress = newProgress
            progress.visibility = if (newProgress in 1..99) View.VISIBLE else View.INVISIBLE
        }

        override fun onReceivedTitle(view: WebView, title: String?) {
            tab.title = title ?: ""
        }
    }

    private companion object {
        const val OPAQUE = 0xFF000000.toInt()
        const val MENU_OPEN_IN_NYX = 1
        const val MENU_DESKTOP = 2
        const val MENU_SOURCE = 3
        const val MENU_CONSOLE = 4
        const val MENU_UNINSTALL = 5
    }
}
