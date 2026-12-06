//! Application : fenêtre tao, WebView du chrome, onglets, boucle
//! d'événements. Toute mutation d'état passe par `App::handle` (thread UI),
//! alimenté par les `UserEvent` postés depuis les callbacks WebView2.
//!
//! Le coffre (déverrouillage, capture, historique, pages internes, imports)
//! vit dans le sous-module `vault`. Tant qu'il est verrouillé, le chrome
//! couvre toute la fenêtre (écran de déverrouillage) et aucun onglet n'existe.

/// NyxGuard au niveau d'Android : listes, Paramètres, bouclier de la
/// barre, économie de données ; vidéo (plein écran, incrustation).
pub(crate) mod bouclier;
/// Importer depuis un autre navigateur (écran, pas, glisser-déposer).
mod browser_import;
/// Adresses, sauvegarde du coffre, envoi d'onglets.
mod coffre;
/// Menu du clic droit de Nyx (à la place de celui d'Edge).
mod ctxmenu;
/// Demandes des sites : autorisations, identifiant, application externe,
/// notifications (questions et petites infos de Nyx).
mod demandes;
/// Contenu : mode lecture, raccourcis de l'accueil, sites assombris.
pub(crate) mod contenu;
/// Journal de diagnostic : actions, menu « Aide et diagnostic », arrêt.
mod diagnostic;
mod guard;
/// Messages de Nyx : bulles (plantage, fermeture évitée, petites infos).
mod messages;
/// Onglets : session, privés, fermés récemment, suggestions, vue des onglets.
mod onglets;
mod pw_import;
/// Recherche dans la page : barre de Nyx (Ctrl+F), jamais celle d'Edge.
mod recherche;
/// Paramètres en catégories : page, recherche, mots de passe, splash.
mod reglages;
/// Animation d'ouverture au démarrage (calque dans le chrome).
mod splash;
mod sync;
/// Téléchargements de Nyx : page, petites infos, Explorateur, annulation.
mod telechargements;
mod tools;
mod update;
mod vault;

use std::path::PathBuf;

use nyx_core::state::bookmarks::{self as bookmarks_state, Bookmarks};
use nyx_core::state::settings::{self as settings_state, Settings};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Icon, Theme, Window, WindowBuilder};
use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

use crate::ipc::{self, ChromeMsg, ChromeState, Overlay};
use crate::keys::Shortcut;
use crate::nav::{self, Action, NEWTAB_URL};
use crate::paths::{self, Capsule};
use crate::secret::Secret;
use crate::tabs::{TabId, Tabs};
use crate::{adblock, chrome, content, history, protocol, webview2};

/// Réponse différée du protocole `nyx` (page rendue sur le thread UI).
pub struct Responder(pub wry::RequestAsyncResponder);

impl std::fmt::Debug for Responder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Responder")
    }
}

/// Événement posté à la boucle principale.
#[derive(Debug)]
pub enum UserEvent {
    /// Commande validée venant du chrome.
    Chrome(ChromeMsg),
    PageLoad { tab: TabId, loading: bool },
    Title { tab: TabId, title: String },
    /// URL ou historique changé : relire url / précédent / suivant.
    History { tab: TabId },
    /// Charger `url` dans l'onglet (redirection décidée par `nav`).
    Load { tab: TabId, url: String },
    /// `target=_blank` / `window.open` → nouvel onglet actif, privé si
    /// l'onglet d'origine `from` l'est.
    OpenTab { url: String, from: TabId },
    Download { name: String, blocked: bool },
    /// Téléchargement accepté, suivi dans la page des téléchargements.
    DownloadStarted { id: u32, name: String, path: String },
    /// Progression / fin d'un téléchargement suivi.
    DownloadState { id: u32, state: crate::telechargements::State },
    /// Ctrl+molette dans une page (`content_ipc::ZOOM_JS`) : zoom de Nyx.
    Zoom { tab: TabId, dir: i8 },
    /// Recherche dans la page : résultat actif et nombre de résultats.
    FindCount { tab: TabId, active: i32, count: i32 },
    Shortcut(Shortcut),
    /// Action interne autorisée (page interne émettrice, `security::decide`).
    Action { tab: TabId, action: Action },
    /// Identifiants soumis sur `host` (origine déjà vérifiée).
    Credential { host: String, username: String, password: Secret },
    /// Page interne à rendre puis servir.
    Serve { page: protocol::Dynamic, responder: Responder },
    /// Message de console de l'onglet (protocole DevTools, déjà borné).
    Console { tab: TabId, entry: crate::console::Entry },
    /// Résultat JSON du script d'instantané du DOM ("Voir le code source").
    Snapshot { tab: TabId, json: String },
    /// Résultat d'une sonde de la capsule WSL.
    Capsule(Capsule),
    /// Événement du service de synchronisation (appareils liés).
    Sync(crate::sync_service::Event),
    /// Mises à jour intégrées (vérification, progression, téléchargement).
    Update(crate::update::Event),
    /// Import des mots de passe : insérer le lot suivant.
    PwImportStep,
    // ── Import depuis un autre navigateur (`app::browser_import`) ───────
    /// Pas suivant (favoris, historique, lot de mots de passe).
    BrowserImportStep,
    /// Fichier glissé au-dessus de la fenêtre (`true`) / reparti (`false`).
    FileDrag(bool),
    /// Fichiers déposés sur la fenêtre (chemins choisis par l'utilisateur).
    FileDrop(Vec<PathBuf>),
    // ────────────────────────────────────────────────────────────────────
    /// NyxGuard : la page voulait emmener l'onglet vers un site dangereux
    /// (`kind` : malware, phishing, lookalike, ip ; navigation annulée sur
    /// place) → « Rester ici / Continuer quand même ».
    Malware { tab: TabId, url: String, kind: &'static str },
    /// NyxGuard : navigation vers un pays bloqué ou le dark web annulée
    /// sur place, sans recours (message bref).
    Forbidden { tab: TabId, url: String, kind: &'static str },
    /// NyxGuard : charger cette URL à la place de la navigation annulée
    /// (tentative https, page « pas de connexion chiffrée »).
    Replace { tab: TabId, url: String },
    /// La navigation d'un onglet resté vide est devenue un téléchargement
    /// (lien ouvert dans un nouvel onglet) : l'onglet vide est refermé.
    DownloadOnlyTab { tab: TabId },
    /// Clic droit dans un onglet (menu d'Edge retenu) : menu de Nyx.
    /// `x`, `y` : pixels physiques relatifs à l'onglet.
    ContextMenu { tab: TabId, x: i32, y: i32, target: crate::ctxmenu::Target, engine: Vec<crate::ctxmenu::EngineItem> },
    /// Autorisation demandée par un site (`kind` : `COREWEBVIEW2_PERMISSION_KIND`),
    /// retenue par WebView2 en attente de la question de Nyx.
    Permission { tab: TabId, uri: String, kind: i32 },
    /// Identifiant demandé par un site (authentification HTTP), retenu.
    Login { tab: TabId, uri: String },
    /// Petite info d'un site : notification (`title`), application externe refusée.
    SiteNotice { tab: TabId, title: String, text: String },
    /// Téléchargement d'un exécutable / script retenu (alerte JSON de
    /// `guard_api::download_alert`) en attente de « Télécharger quand même ».
    DownloadAsk { tab: TabId, alert: String },
    /// NyxGuard : dialogue JS admis par `dialog_allowed`, en attente d'une
    /// réponse (retenu par WebView2 dans l'onglet).
    Dialog { tab: TabId, kind: crate::guard::DialogKind, frame: String, message: String, default: String },
    /// Pont d'adresses d'un onglet (`source` : URL fournie par WebView2).
    Address { tab: TabId, source: String, msg: nyx_core::address_autofill::Message },
    /// Sauvegarde du coffre : fin d'un calcul lent (thread dédié).
    Coffre(coffre::CoffreEvent),
    /// Onglets : suggestions DuckDuckGo, vignettes (fils dédiés).
    Onglets(onglets::Event),
    /// Contenu : mode lecture, raccourcis de l'accueil (cf. `app::contenu`).
    Contenu(contenu::Event),
    /// NyxGuard : listes, compteur de la page, plein écran, incrustation
    /// (cf. `app::bouclier`).
    Guard(bouclier::Event),
    /// Animation d'ouverture : délai maximal écoulé (`app::splash`).
    SplashTimeout,
}

/// Question en attente sous la barre (une à la fois).
struct Pending {
    id: u32,
    view: ipc::PromptView,
    kind: PendingKind,
}

enum PendingKind {
    /// Enregistrer un mot de passe.
    Password { host: String, username: String, password: Secret, plan: crate::capture::Plan },
    /// NyxGuard : site malveillant bloqué (« Continuer quand même » = oui).
    Malware { tab: TabId, url: String },
    /// Dialogue JS d'une page (réponse rendue à l'onglet).
    Dialog { tab: TabId },
    /// Téléchargement retenu (« Télécharger quand même » = oui).
    Download { tab: TabId },
    /// Autorisation demandée par un site (`key` : origine retenue pour la
    /// session, `None` en privé).
    Permission { tab: TabId, key: Option<String>, ask: crate::demandes::Ask },
    /// Identifiant demandé par un site (deux champs).
    Login { tab: TabId },
    /// Adresses, envoi / réception d'onglets (cf. `app::coffre`).
    Coffre(coffre::Ask),
}

impl PendingKind {
    fn tab(&self) -> Option<TabId> {
        match self {
            Self::Password { .. } | Self::Coffre(_) => None,
            Self::Malware { tab, .. }
            | Self::Dialog { tab }
            | Self::Download { tab }
            | Self::Permission { tab, .. }
            | Self::Login { tab } => Some(*tab),
        }
    }
}

/// Ordre des champs = ordre de destruction : service de synchronisation
/// d'abord (arrêt borné), WebView avant la fenêtre.
struct App {
    /// Service « Appareils liés » (thread avec sa propre connexion au
    /// coffre) ; `None` tant que le coffre est verrouillé.
    sync: Option<crate::sync_service::Service>,
    /// Clé du coffre ouvert, en mémoire seulement (jamais écrite) : le
    /// thread de synchronisation ouvre sa connexion avec.
    vault_key: Option<::vault::Key>,
    /// Appareils liés tels qu'affichés (alimenté par le service).
    devices: crate::devices::DevicesUi,
    tabs: Tabs<content::ContentView>,
    chrome: WebView,
    context: WebContext,
    window: Window,
    proxy: EventLoopProxy<UserEvent>,
    /// Dernier état poussé au chrome (évite les scripts redondants).
    last_state: Option<ChromeState>,
    /// Coffre ouvert (`None` = écran de déverrouillage).
    vault: Option<::vault::Vault>,
    vault_path: PathBuf,
    settings: Settings,
    bookmarks: Bookmarks,
    recorder: history::Recorder,
    prompt: Option<Pending>,
    next_prompt: u32,
    overlay: Option<Overlay>,
    /// Dernière sonde de la capsule (`None` = en cours).
    capsule: Option<Capsule>,
    /// Menu ⋮ ouvert (le chrome passe alors devant le contenu, découpé).
    menu_open: bool,
    /// Menu du clic droit ouvert (chrome découpé au menu, `app::ctxmenu`).
    ctx: Option<ctxmenu::Open>,
    next_ctx: u32,
    /// Autorisations données / refusées aux sites pendant la session
    /// (origine, demande) ; jamais écrites (`app::demandes`).
    site_perms: std::collections::HashMap<(String, crate::demandes::Ask), bool>,
    /// Téléchargements de la session (page `nyx://telechargements`).
    downloads: crate::telechargements::List,
    /// Barre de recherche dans la page (`app::recherche`).
    find: Option<recherche::Open>,
    next_find: u32,
    /// Console en lecture seule : tampon par onglet.
    consoles: std::collections::HashMap<TabId, crate::console::Log>,
    /// Derniers instantanés du DOM (« Voir le code source »).
    snapshots: crate::source::Snapshots,
    /// Mises à jour intégrées (bandeau, Paramètres › À propos).
    updater: crate::update::Updater,
    /// Exe remplacé par une mise à jour : relancer après la fermeture.
    restart: bool,
    /// Import des mots de passe (CSV de Chrome ou Brave) en cours ou à résumer.
    pw_job: Option<crate::pw_import::Job>,
    /// Import depuis un autre navigateur (écran ouvert ou import en cours).
    browser_job: Option<crate::browser_import::Session>,
    /// Sauvegarde du coffre en cours (cf. `app::coffre`).
    coffre: coffre::State,
    /// NyxGuard : sites autorisés (« Autoriser ce site »), un hôte par ligne.
    guard_allow: String,
    /// Onglets : réglages, fermés récents, vignettes, suggestions, fil
    /// d'écriture de la session (cf. `app::onglets`).
    onglets: onglets::State,
    /// Mode lecture, raccourcis de l'accueil, sites assombris.
    contenu: contenu::State,
    /// NyxGuard : préférences, bouclier, plein écran (cf. `app::bouclier`).
    bouclier: bouclier::State,
    /// Animation d'ouverture au démarrage (`app::splash`).
    splash: splash::Phase,
    /// Bulle de Nyx à l'écran (zone annoncée par le chrome, `app::messages`).
    bubble: Option<crate::messages::Bubble>,
    /// Le chrome a envoyé `ready` (une bulle peut s'y afficher).
    chrome_ready: bool,
    /// Après un plantage : onglet actif d'avant, gardé en sommeil
    /// (« Rouvrir mes onglets » de la bulle).
    crash_tab: Option<TabId>,
    /// Journal de diagnostic : note la fermeture (détruit en dernier).
    _journal: diagnostic::Session,
}

/// Lance Nyx. Ne rend la main qu'en cas d'erreur d'initialisation.
pub fn run() -> Result<(), String> {
    let guard_allow = guard_allowlist_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    nyx_core::guard_api::set_allowlist(&guard_allow);
    // Pays bloqués : fichier local, présélection s'il n'existe pas encore.
    let tlds = blocked_tlds_path().and_then(|p| std::fs::read_to_string(p).ok());
    nyx_core::guard_api::set_blocked_tlds(&tlds.unwrap_or_else(nyx_core::guard_api::default_blocked_tlds));
    adblock::init_in_background();
    // Reste d'une mise à jour précédente (Nyx.old.exe, téléchargements).
    update::cleanup_previous();
    let appdata = std::env::var("APPDATA").ok();
    let vault_path = paths::vault_path(appdata.as_deref())
        .map(PathBuf::from)
        .ok_or("variable APPDATA absente : emplacement du coffre inconnu")?;

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Nyx")
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(480.0, 320.0))
        .with_theme(Some(Theme::Dark))
        .with_window_icon(window_icon())
        .build(&event_loop)
        .map_err(|e| format!("fenêtre : {e}"))?;

    // DNS chiffré, posé avant le démarrage du moteur (cf. `crate::dns`).
    if let Some(dir) = data_dir() {
        crate::dns::apply(&dir);
    }
    let mut context = WebContext::new(data_dir());
    let chrome = build_chrome(&window, &mut context, &proxy).map_err(|e| format!("WebView2 : {e}"))?;
    diagnostic::on_chrome_ready(&chrome);
    let mut app = App {
        sync: None,
        vault_key: None,
        devices: crate::devices::DevicesUi::default(),
        tabs: Tabs::new(),
        chrome,
        context,
        window,
        proxy,
        last_state: None,
        vault: None,
        vault_path,
        settings: settings_state::new(),
        bookmarks: bookmarks_state::new(),
        recorder: history::Recorder::default(),
        prompt: None,
        next_prompt: 1,
        // Écran plein (vide) jusqu'à la décision de `start_vault`.
        overlay: Some(Overlay::Unlock { notice: String::new(), error: String::new() }),
        capsule: None,
        menu_open: false,
        ctx: None,
        next_ctx: 0,
        site_perms: std::collections::HashMap::new(),
        downloads: crate::telechargements::List::default(),
        find: None,
        next_find: 0,
        consoles: std::collections::HashMap::new(),
        snapshots: crate::source::Snapshots::default(),
        updater: crate::update::Updater::default(),
        restart: false,
        pw_job: None,
        browser_job: None,
        coffre: coffre::State::default(),
        guard_allow,
        onglets: onglets::State::default(),
        contenu: contenu::State::default(),
        bouclier: bouclier::State::default(),
        splash: splash::Phase::Off,
        bubble: None,
        chrome_ready: false,
        crash_tab: None,
        _journal: diagnostic::Session,
    };
    app.splash_start();
    app.init_bouclier();
    app.layout();
    app.start_vault();
    let mut app = Some(app);

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        // Une panique dans le traitement d'UN évènement ne ferme plus Nyx :
        // elle est consignée (crash.log, journal), signalée, et Nyx continue.
        // Sans ça, la panique défaisait tous les onglets en pleine remontée
        // et WebView2 s'arrêtait net (0x80000003).
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                // La fenêtre disparaît tout de suite ; le ménage (WebView2,
                // coffre, synchro, session) se fait ensuite, sans faire
                // attendre l'utilisateur devant une fenêtre figée.
                if let Some(a) = &app {
                    a.window.set_visible(false);
                }
                let started = std::time::Instant::now();
                drop(app.take());
                crate::journal::info(
                    crate::journal::area::DEMARRAGE,
                    format!("Fermeture terminée en {} ms", started.elapsed().as_millis()),
                );
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                if let Some(app) = &app {
                    app.layout();
                }
            }
            Event::UserEvent(ev) => {
                crate::crash::crumb_debug(&ev);
                let keep = app.as_mut().is_none_or(|a| a.handle(ev));
                if !keep {
                    let restart = app.as_ref().is_some_and(|a| a.restart);
                    // Coffre fermé et WebView2 libéré AVANT de relancer.
                    drop(app.take());
                    if restart {
                        update::relaunch();
                    }
                    *control_flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }));
        if caught.is_err() {
            let what = crate::crash::last_panic();
            crate::journal::erreur(crate::journal::area::PLANTAGE, format!("Panique rattrapée : {what}"));
            crate::crash::mark_recovered();
            if let Some(a) = &app {
                a.notice_recovered(&what);
            }
        }
    })
}

/// Liste locale « Autoriser ce site » (jamais synchronisée).
fn guard_allowlist_path() -> Option<PathBuf> {
    paths::guard_allowlist_path(std::env::var("LOCALAPPDATA").ok().as_deref()).map(PathBuf::from)
}

/// Liste locale « Pays bloqués » (jamais synchronisée).
fn blocked_tlds_path() -> Option<PathBuf> {
    paths::blocked_tlds_path(std::env::var("LOCALAPPDATA").ok().as_deref()).map(PathBuf::from)
}

/// `%LOCALAPPDATA%\Nyx\WebView2` (profil, cookies, cache partagés).
fn data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Nyx").join("WebView2"))
}

fn window_icon() -> Option<Icon> {
    const PNG: &[u8] = include_bytes!("../../../../assets/icons/nyx.png");
    let img = image::load_from_memory_with_format(PNG, image::ImageFormat::Png).ok()?;
    let img = img.resize(64, 64, image::imageops::FilterType::Lanczos3).into_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(w.max(0.0), h.max(0.0)).into(),
    }
}

/// WebView du chrome : origine `nyxui` figée, IPC validé, aucune
/// navigation, popup, téléchargement ni permission. Seul canal par lequel
/// une passphrase peut entrer dans Nyx.
fn build_chrome(
    window: &Window,
    context: &mut WebContext,
    proxy: &EventLoopProxy<UserEvent>,
) -> wry::Result<WebView> {
    let ipc_proxy = proxy.clone();
    // Import depuis un autre navigateur : fichier CSV glissé sur la fenêtre
    // (le chrome la couvre quand un panneau d'import est ouvert). Le chrome
    // n'utilise pas le glisser-déposer HTML, que ce gestionnaire remplace.
    let drop_proxy = proxy.clone();
    let on_drop = move |event: wry::DragDropEvent| {
        let _ = match event {
            wry::DragDropEvent::Enter { paths, .. } => drop_proxy.send_event(UserEvent::FileDrag(!paths.is_empty())),
            wry::DragDropEvent::Leave => drop_proxy.send_event(UserEvent::FileDrag(false)),
            wry::DragDropEvent::Drop { paths, .. } => drop_proxy.send_event(UserEvent::FileDrop(paths)),
            _ => Ok(()),
        };
        true
    };
    let view = WebViewBuilder::new_with_web_context(context)
        .with_url(nav::CHROME_URL)
        .with_bounds(rect(0.0, 0.0, 1280.0, 800.0))
        .with_background_color(content::BACKGROUND)
        .with_https_scheme(true)
        .with_additional_browser_args(content::BROWSER_ARGS)
        .with_theme(wry::Theme::Dark)
        .with_devtools(cfg!(debug_assertions))
        .with_hotkeys_zoom(false)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_custom_protocol("nyxui".into(), |_, request| {
            let asset = match protocol::target(&request) {
                Some((host, path, _)) => protocol::chrome_asset(&host, &path),
                None => protocol::method_not_allowed(),
            };
            protocol::to_response(asset)
        })
        .with_ipc_handler(move |request| {
            if !nav::is_chrome(&request.uri().to_string()) {
                return;
            }
            if let Some(msg) = ChromeMsg::parse(request.body()) {
                let _ = ipc_proxy.send_event(UserEvent::Chrome(msg));
            }
        })
        .with_navigation_handler(|target| nav::chrome_may_navigate(&target))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_permission_handler(|_| wry::PermissionResponse::Deny)
        .with_drag_drop_handler(on_drop)
        .build_as_child(window)?;
    let _ = webview2::install_shortcuts(&view, proxy.clone());
    Ok(view)
}

impl App {
    fn window_size(&self) -> LogicalSize<f64> {
        self.window.inner_size().to_logical(self.window.scale_factor())
    }

    /// Hauteur du chrome : toute la fenêtre sous un panneau (déverrouillage,
    /// import), sinon barre + question éventuelle + bandeau de mise à jour.
    fn chrome_height(&self) -> f64 {
        // Plein écran d'une vidéo : chrome retiré (`app::bouclier`).
        if self.in_fullscreen() {
            return 0.0;
        }
        if self.overlay.is_some() {
            return self.window_size().height;
        }
        let prompt = if self.prompt.is_some() { chrome::PROMPT_HEIGHT } else { 0.0 };
        let banner = if self.vault.is_some() && self.updater.banner().is_some() { chrome::BANNER_HEIGHT } else { 0.0 };
        let find = if self.find.is_some() { chrome::FIND_HEIGHT } else { 0.0 };
        chrome::HEIGHT + prompt + banner + find
    }

    /// Zone de contenu (sous le chrome), en pixels logiques.
    fn content_bounds(&self) -> Rect {
        let size = self.window_size();
        let top = self.chrome_height().min(size.height);
        rect(0.0, top, size.width, size.height - top)
    }

    fn layout(&self) {
        let size = self.window_size();
        // Fenêtre réduite : rien à placer (les onglets, et leur son, continuent).
        if size.width < 1.0 || size.height < 1.0 {
            return;
        }
        // Plein écran d'une vidéo (`app::bouclier`).
        self.apply_fullscreen();
        // Menu ⋮, suggestions ou bulle du bouclier : chrome sur toute la
        // fenêtre, découpé à la barre + au menu (ou à la liste, à la bulle).
        // Animation d'ouverture (`app::splash`) : de même, toute la fenêtre.
        let expanded = !self.in_fullscreen()
            && (self.menu_open
                || self.ctx.is_some()
                || self.shield_open()
                || self.splash_active()
                || self.bubble_active()
                || (self.overlay.is_none() && self.onglets.dropdown.is_open()));
        let chrome_height = if expanded { size.height } else { self.chrome_height() };
        let _ = self.chrome.set_bounds(rect(0.0, 0.0, size.width, chrome_height));
        self.apply_menu_region();
        let bounds = self.content_bounds();
        for tab in self.tabs.iter() {
            let _ = tab.view.set_bounds(bounds);
        }
        // Un panneau plein écran masque l'onglet actif (les WebView enfants
        // créées après le chrome passent devant lui).
        if let Some(tab) = self.tabs.active() {
            let _ = tab.view.set_visible(self.overlay.is_none());
        }
    }

    fn open_tab(&mut self, url: &str, activate: bool) -> wry::Result<()> {
        self.open_tab_kind(url, activate, false)
    }

    /// Ouvre un onglet normal ou privé (profil InPrivate, `crate::private`).
    fn open_tab_kind(&mut self, url: &str, activate: bool, private: bool) -> wry::Result<()> {
        let id = self.tabs.next_id();
        let bounds = self.content_bounds();
        let visible = activate && self.overlay.is_none();
        let view = content::build(&self.window, &mut self.context, &self.proxy, id, url, bounds, visible, private)
            .inspect_err(|e| crate::journal::erreur(crate::journal::area::ONGLETS, format!("Onglet {id} : création impossible : {e}")))?;
        self.tabs.open_with(view, url, private);
        self.splash_keep_on_top();
        crate::journal::info(crate::journal::area::ONGLETS, format!("Onglet {id} ouvert{}", if private { " (privé)" } else { "" }));
        if activate {
            self.select(id);
        }
        self.push_state();
        Ok(())
    }

    fn select(&mut self, id: TabId) {
        self.ctx_close();
        if self.tabs.active_id() != Some(id) {
            self.close_find();
        }
        // Onglet restauré en sommeil : sa WebView naît maintenant.
        if !self.wake(id) {
            return;
        }
        let Some(previous) = self.tabs.activate(id) else { return };
        if let Some(old) = previous.and_then(|p| self.tabs.get(p)) {
            let _ = old.view.set_visible(false);
        }
        if let Some(tab) = self.tabs.get(id) {
            // Sous la vue des onglets, l'onglet reste caché (elle se ferme après).
            let _ = tab.view.set_visible(self.overlay.is_none());
            let _ = tab.view.focus();
        }
        // Une vue d'onglet qui (ré)apparaît passe devant le chrome : bulle,
        // menu ou animation d'ouverture remis au premier plan (sinon seule la
        // barre restait visible, grisée par le voile, et plus rien ne
        // répondait).
        self.apply_menu_region();
        self.push_state();
    }

    fn close(&mut self, id: TabId) {
        self.ctx_close();
        self.close_find_for(id);
        // Question liée à cet onglet (site dangereux, dialogue) : sans objet.
        if self.prompt.as_ref().is_some_and(|p| p.kind.tab() == Some(id)) {
            self.prompt = None;
            self.layout();
        }
        // Onglet normal avec une vraie page : « Fermé récemment » + annonce.
        let reopenable = self.remember_closed(id);
        // La WebView rendue est détruite ici (gestionnaires retirés avant) :
        // processus de rendu libéré, dialogue en attente fermé.
        drop(self.tabs.close(id));
        crate::journal::info(crate::journal::area::ONGLETS, format!("Onglet {id} fermé"));
        self.bouclier_forget(id);
        self.recorder.forget(id);
        self.consoles.remove(&id);
        if reopenable {
            self.announce_closed();
        }
        if self.tabs.is_empty() {
            self.new_tab();
            return;
        }
        // Voisin en sommeil devenu actif : réveillé.
        if let Some(active) = self.tabs.active_id() {
            self.wake(active);
        }
        if let Some(tab) = self.tabs.active() {
            let _ = tab.view.set_visible(self.overlay.is_none());
            let _ = tab.view.focus();
        }
        self.push_state();
    }

    fn new_tab(&mut self) {
        if self.open_tab(NEWTAB_URL, true).is_err() {
            self.toast("Impossible d'ouvrir un onglet");
        }
    }

    fn active_view(&self) -> Option<&WebView> {
        self.tabs.active().map(|t| &*t.view)
    }

    fn active_content(&self) -> Option<&content::ContentView> {
        self.tabs.active().map(|t| &t.view)
    }

    /// Traite un événement. `false` = quitter Nyx.
    fn handle(&mut self, event: UserEvent) -> bool {
        match event {
            UserEvent::Chrome(msg) => return self.on_chrome(msg),
            UserEvent::PageLoad { tab, loading } => {
                if let Some(t) = self.tabs.get_mut(tab) {
                    t.loading = loading;
                }
                self.refresh(tab);
                // Vue d'onglet née après coup (WebView2 asynchrone) : une bulle
                // ouverte reste devant.
                if self.bubble_active() {
                    self.apply_menu_region();
                }
                if !loading {
                    self.splash_page_ready(tab);
                    self.after_load(tab);
                    // NyxGuard : compteur total enregistré de temps en temps.
                    self.save_bouclier(false);
                }
                self.on_tab_load(tab, loading);
            }
            UserEvent::Title { tab, title } => {
                if let Some(t) = self.tabs.get_mut(tab) {
                    t.title = title;
                }
                self.retitle(tab);
                self.push_state();
            }
            UserEvent::History { tab } => self.refresh(tab),
            UserEvent::Load { tab, url } => {
                if let Some(t) = self.tabs.get(tab) {
                    t.view.load(&url);
                }
            }
            UserEvent::OpenTab { url, from } => {
                // Ouvert depuis un onglet privé : privé aussi (même profil InPrivate).
                let private = self.is_private(from);
                if self.vault.is_some() && self.open_tab_kind(&url, true, private).is_err() {
                    self.toast("Impossible d'ouvrir un onglet");
                }
            }
            UserEvent::Download { name, blocked } => {
                let prefix = if blocked { "Téléchargement bloqué" } else { "Téléchargement" };
                self.toast(&format!("{prefix} : {name}"));
                if blocked {
                    self.downloads.blocked(name);
                }
            }
            UserEvent::DownloadStarted { id, name, path } => self.on_download_started(id, name, path),
            UserEvent::DownloadState { id, state } => self.on_download_state(id, state),
            UserEvent::FindCount { tab, active, count } => self.on_find_count(tab, active, count),
            UserEvent::Zoom { tab, dir } => {
                let cmd = match dir {
                    d if d > 0 => crate::menu::MenuCmd::ZoomIn,
                    d if d < 0 => crate::menu::MenuCmd::ZoomOut,
                    _ => return true,
                };
                if self.tabs.active_id() == Some(tab) {
                    self.zoom_active(cmd);
                }
            }
            UserEvent::Shortcut(s) => self.on_shortcut(s),
            UserEvent::SplashTimeout => self.splash_end(),
            UserEvent::Action { tab, action } => self.on_action(tab, action),
            UserEvent::Credential { host, username, password } => self.on_credential(host, username, password),
            UserEvent::Serve { page, responder } => match page {
                protocol::Dynamic::Page(page) => self.serve(page, responder),
                viewer => self.serve_viewer(viewer, responder),
            },
            UserEvent::Console { tab, entry } => self.consoles.entry(tab).or_default().push(entry),
            UserEvent::Snapshot { tab, json } => self.on_snapshot(tab, &json),
            UserEvent::Capsule(status) => self.on_capsule_probed(status),
            UserEvent::Sync(event) => self.on_sync_event(event),
            UserEvent::Update(event) => self.on_update_event(event),
            UserEvent::PwImportStep => self.on_password_import_step(),
            // Import depuis un autre navigateur (`app::browser_import`).
            UserEvent::BrowserImportStep => self.on_browser_import_step(),
            UserEvent::FileDrag(over) => self.on_file_drag(over),
            UserEvent::FileDrop(paths) => self.on_file_drop(paths),
            UserEvent::Malware { tab, url, kind } => self.on_guard_malware(tab, url, kind),
            UserEvent::Forbidden { tab, url, kind } => {
                if self.tabs.active_id() == Some(tab) {
                    self.toast(&nyx_core::guard_api::alert_text(&url, kind));
                }
            }
            UserEvent::Replace { tab, url } => {
                if let Some(t) = self.tabs.get(tab) {
                    t.view.load_replacement(&url);
                }
            }
            UserEvent::DownloadOnlyTab { tab } => {
                if self.tabs.get(tab).is_some_and(|t| !t.can_go_back) {
                    self.close(tab);
                }
            }
            UserEvent::ContextMenu { tab, x, y, target, engine } => self.on_context_menu(tab, x, y, target, engine),
            UserEvent::Permission { tab, uri, kind } => self.on_site_permission(tab, &uri, kind),
            UserEvent::Login { tab, uri } => self.on_site_login(tab, &uri),
            UserEvent::SiteNotice { tab, title, text } => self.on_site_notice(tab, &title, &text),
            UserEvent::DownloadAsk { tab, alert } => self.on_guard_download(tab, &alert),
            UserEvent::Dialog { tab, kind, frame, message, default } => {
                self.on_guard_dialog(tab, kind, &frame, message, default)
            }
            UserEvent::Address { tab, source, msg } => self.on_address_message(tab, source, msg),
            UserEvent::Coffre(event) => self.on_coffre_event(event),
            UserEvent::Onglets(event) => self.on_onglets_event(event),
            UserEvent::Contenu(event) => self.on_contenu(event),
            UserEvent::Guard(event) => self.on_bouclier_event(event),
        }
        true
    }

    fn on_chrome(&mut self, msg: ChromeMsg) -> bool {
        if self.vault.is_none() && !msg.allowed_while_locked() {
            return true;
        }
        match msg {
            ChromeMsg::Ready => {
                self.last_state = None;
                self.push_state();
                // Rapport du lancement précédent (si le coffre est ouvert).
                self.chrome_ready = true;
                self.show_pending_crash();
            }
            ChromeMsg::Navigate { text } => match nav::resolve_address(&text, &self.settings.borrow()) {
                Some(url) => {
                    if let Some(view) = self.active_content() {
                        view.load_typed(&url);
                        let _ = view.focus();
                    }
                }
                None => self.toast("Adresse non autorisée"),
            },
            ChromeMsg::Back => self.active_view().into_iter().for_each(webview2::go_back),
            ChromeMsg::Forward => self.active_view().into_iter().for_each(webview2::go_forward),
            ChromeMsg::Stop => self.active_view().into_iter().for_each(webview2::stop),
            ChromeMsg::Reload => {
                if let Some(view) = self.active_view() {
                    let _ = view.reload();
                }
            }
            ChromeMsg::Home => {
                let home = nav::home_url(&self.settings.borrow());
                if let Some(view) = self.active_content() {
                    view.load(&home);
                }
            }
            ChromeMsg::NewTab => {
                self.new_tab();
                self.close_grid();
            }
            ChromeMsg::CloseTab { id } => self.close(id),
            ChromeMsg::SelectTab { id } => {
                self.select(id);
                self.close_grid();
            }
            ChromeMsg::Downloads => self.open_downloads_page(),
            ChromeMsg::SplashDone => self.splash_end(),
            ChromeMsg::ToggleBookmark => self.toggle_bookmark(),
            ChromeMsg::PromptAnswer { id, yes, value, secret } => self.on_prompt_answer(id, yes, value, secret),
            ChromeMsg::Unlock { passphrase } => self.on_unlock(passphrase),
            ChromeMsg::Create { master, passphrase, confirm, import_capsule, capsule_passphrase } => {
                self.on_create(master, passphrase, confirm, import_capsule, capsule_passphrase)
            }
            ChromeMsg::ImportCapsule { passphrase } => self.on_import_capsule(passphrase),
            ChromeMsg::SetMaster { passphrase, confirm } => self.on_set_master(passphrase, confirm),
            ChromeMsg::ChangeMaster { old, passphrase, confirm } => self.on_change_master(old, passphrase, confirm),
            ChromeMsg::RemoveMaster { passphrase } => self.on_remove_master(passphrase),
            ChromeMsg::RetryCapsule => self.probe_capsule_again(),
            ChromeMsg::CloseOverlay => {
                if matches!(self.overlay, Some(Overlay::PasswordImport { .. })) {
                    self.close_password_import();
                } else if matches!(self.overlay, Some(Overlay::BrowserImport { .. })) {
                    self.close_browser_import();
                } else if self.vault.is_some() && self.overlay.as_ref().is_some_and(|o| !o.is_locked_screen()) {
                    self.close_devices_overlay();
                }
            }
            ChromeMsg::ConfirmRevoke { id } => self.on_confirm_revoke(id),
            ChromeMsg::Quit => return self.vault.is_some(),
            ChromeMsg::Menu { open } => self.set_menu(open),
            ChromeMsg::MenuItem { item } => self.on_menu_item(item),
            ChromeMsg::Update { action } => return self.on_update_cmd(action),
            ChromeMsg::PwImport { action } => self.on_password_import(action),
            ChromeMsg::BrowserImport { action, items } => self.on_browser_import(action, items),
            ChromeMsg::BackupPassphrase { passphrase, confirm } => self.on_backup_passphrase(passphrase, confirm),
            // Onglets (`app::onglets`).
            ChromeMsg::NewPrivateTab => self.new_private_tab(),
            ChromeMsg::TabGrid => self.toggle_grid(),
            ChromeMsg::ReopenClosed { index } => self.reopen_closed(index as usize),
            ChromeMsg::Suggest { text, seq, left, width } => self.on_suggest(&text, seq, left, width),
            ChromeMsg::SuggestClose => self.on_suggest_close(),
            // NyxGuard : bouclier de la barre d'adresse (`app::bouclier`).
            ChromeMsg::Shield { open, left } => self.set_shield(open, left),
            ChromeMsg::ShieldAction { action } => self.on_shield_action(action),
            // Messages de Nyx (`app::messages`).
            ChromeMsg::Bubble { full, x, y, w, h } => self.on_bubble(full, x, y, w, h),
            ChromeMsg::CrashReopen => self.on_crash_reopen(),
            // Menu du clic droit (`app::ctxmenu`).
            ChromeMsg::CtxItem { id, item } => self.on_ctx_item(id, item),
            ChromeMsg::CtxClose => self.ctx_close(),
            // Recherche dans la page (`app::recherche`).
            ChromeMsg::Find { text } => self.on_find_text(&text),
            ChromeMsg::FindStep { forward } => self.on_find_step(forward),
            ChromeMsg::FindClose => self.close_find(),
        }
        true
    }

    fn on_shortcut(&mut self, shortcut: Shortcut) {
        // Ctrl+Maj+A referme aussi la vue des onglets (seul panneau concerné).
        if shortcut == Shortcut::TabGrid && matches!(self.overlay, Some(Overlay::TabGrid)) {
            return self.close_grid();
        }
        if self.vault.is_none() || self.overlay.is_some() {
            return;
        }
        self.set_menu(false);
        self.ctx_close();
        // NyxGuard : bulle fermée, plein écran quitté (`app::bouclier`).
        self.bouclier_shortcut(shortcut);
        match shortcut {
            Shortcut::NewTab => self.new_tab(),
            Shortcut::CloseTab => {
                if let Some(id) = self.tabs.active_id() {
                    self.close(id);
                }
            }
            Shortcut::FocusUrl => {
                let _ = self.chrome.focus();
                let _ = self.chrome.evaluate_script(ipc::FOCUS_URLBAR_SCRIPT);
            }
            Shortcut::NextTab | Shortcut::PrevTab => {
                if let Some(id) = self.tabs.neighbour(shortcut == Shortcut::NextTab) {
                    self.select(id);
                }
            }
            // Onglets (`app::onglets`).
            Shortcut::NewPrivateTab => self.new_private_tab(),
            Shortcut::ReopenClosed => self.reopen_closed(0),
            Shortcut::TabGrid => self.toggle_grid(),
            Shortcut::Reader => self.open_reader(),
            Shortcut::Downloads => self.open_downloads_page(),
            Shortcut::Find => self.open_find(),
            Shortcut::FindNext => self.on_find_step(true),
            Shortcut::FindPrevious => self.on_find_step(false),
            Shortcut::ZoomIn => self.zoom_active(crate::menu::MenuCmd::ZoomIn),
            Shortcut::ZoomOut => self.zoom_active(crate::menu::MenuCmd::ZoomOut),
            Shortcut::ZoomReset => self.zoom_active(crate::menu::MenuCmd::ZoomReset),
            // Plein écran d'une vidéo (`app::bouclier`).
            Shortcut::Escape => self.on_escape(),
        }
    }

    /// Relit url / précédent / suivant d'un onglet depuis WebView2.
    fn refresh(&mut self, id: TabId) {
        if let Some(tab) = self.tabs.get_mut(id) {
            crate::crash::crumb("wv:url");
            if let Ok(url) = tab.view.url() {
                tab.url = url;
            }
            (tab.can_go_back, tab.can_go_forward) = webview2::history_state(&tab.view);
        }
        self.push_state();
    }

    /// Pousse l'état au chrome s'il a changé.
    fn push_state(&mut self) {
        // Onglets : session (regroupée, dédoublonnée), grille ouverte.
        self.onglets_sync();
        let active = self.tabs.active();
        let url = active.map(|t| t.url.as_str()).unwrap_or("");
        let state = ChromeState {
            tabs: self.tabs.snapshot(),
            url: active.map(|t| nav::display_url(&t.url)).unwrap_or_default(),
            loading: active.is_some_and(|t| t.loading),
            can_go_back: active.is_some_and(|t| t.can_go_back),
            can_go_forward: active.is_some_and(|t| t.can_go_forward),
            bookmarked: self.bookmarks.borrow().iter().any(|b| b.url == url),
            can_bookmark: self.vault.is_some() && history::recordable(url),
            prompt: self.prompt.as_ref().map(|p| p.view.clone()),
            overlay: self.overlay.clone(),
            menu: self.menu_view(),
            ctx: self.ctx.as_ref().map(|c| c.view.clone()),
            find: self.find_view(),
            capsule_cmd: paths::START_CAPSULE_CMD,
            update: self.vault.as_ref().and(self.updater.banner()),
            has_update: self.vault.is_some() && self.updater.manifest().is_some(),
            private: active.is_some_and(|t| t.private),
            can_reopen: self.vault.is_some() && !self.onglets.closed.is_empty(),
            shield: if self.in_fullscreen() { None } else { self.shield_view() },
            splash: splash::chrome_value(self.splash),
        };
        if self.last_state.as_ref() == Some(&state) {
            return;
        }
        crate::crash::crumb("wv:chrome.evaluate_script(état)");
        let _ = self.chrome.evaluate_script(&ipc::update_script(&state));
        self.last_state = Some(state);
    }

    fn toast(&self, text: &str) {
        let _ = self.chrome.evaluate_script(&ipc::toast_script(text));
    }
}
