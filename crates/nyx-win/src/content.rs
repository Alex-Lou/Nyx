//! WebView d'un onglet de contenu : construction + câblage des handlers.
//!
//! Chaque handler ne fait que (1) demander la décision à `nav`/`adblock`/
//! `guard`/`content_ipc` (donc à nyx-core) et (2) poster un `UserEvent` à la
//! boucle principale : aucun accès direct à l'état de l'app depuis un
//! callback WebView2.
//!
//! NyxGuard : `assets/nyxguard/content.js` (précédé du pont
//! `guard_bridge.js`) en début de document dans TOUS les cadres — wry pose
//! ses scripts d'initialisation par `AddScriptToExecuteOnDocumentCreated`,
//! qui vaut aussi pour les iframes sous Windows, quel que soit
//! `for_main_frame_only`.

use std::ops::Deref;
use std::rc::Rc;
use std::sync::Mutex;

use tao::event_loop::EventLoopProxy;
use tao::window::Window;
use wry::{
    NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse, Rect, WebContext, WebView,
    WebViewBuilder, WebViewBuilderExtWindows,
};

use crate::app::{Responder, UserEvent};
use crate::content_ipc::{self, ContentMsg};
use crate::guard::Secrets;
use crate::menu::GuardState;
use crate::nav::{self, Nav};
use crate::protocol::{self, Route};
use crate::tabs::TabId;
use crate::webview2::{self, Hooks, TabShared};
use crate::adblock;

/// Capture des identifiants : même script que le desktop, cadre principal.
const CAPTURE_JS: &str = include_str!("../../../assets/password_capture.js");

/// Arguments navigateur communs à TOUTES les WebView (SmartScreen actif,
/// son automatique après interaction, touches multimédia) : `media`.
pub const BROWSER_ARGS: &str = crate::media::BROWSER_ARGS;

/// Couleur de fond avant le premier rendu (`--nyx-deep`).
pub const BACKGROUND: (u8, u8, u8, u8) = (0x0a, 0x0a, 0x18, 0xff);

/// WebView d'un onglet et ses gestionnaires COM. Ordre des champs = ordre
/// de destruction : gestionnaires retirés AVANT la WebView.
pub struct ContentView {
    /// Seulement détruit (retire les gestionnaires COM de l'onglet).
    _hooks: Hooks,
    view: WebView,
    shared: Rc<TabShared>,
    /// Zoom posé par Nyx (1.0 = 100 %). Jamais relu dans WebView2 : la
    /// lecture `ZoomFactor` déclenchait un arrêt interne du moteur.
    zoom: std::cell::Cell<f64>,
}

impl Deref for ContentView {
    type Target = WebView;

    fn deref(&self) -> &WebView {
        &self.view
    }
}

impl ContentView {
    /// Applique un zoom et le retient côté Rust.
    pub fn set_zoom(&self, factor: f64) {
        self.zoom.set(factor);
        let _ = self.view.zoom(factor);
    }

    /// Dernier zoom posé par Nyx (sans appel au moteur).
    pub fn zoom_level(&self) -> f64 {
        self.zoom.get()
    }

    /// Chargement décidé par l'app (barre d'adresse, Accueil, favori, page
    /// interne) : jamais bloqué par les règles publicitaires ; HTTPS tenté
    /// d'abord ; page d'alerte pleine page pour un site dangereux, un sosie,
    /// une IP brute, un pays bloqué ou le dark web (`TabGuard::user_load`).
    pub fn load(&self, url: &str) {
        let target = self.shared.guard.borrow_mut().user_load(url);
        let _ = self.view.load_url(&target);
    }

    /// Adresse tapée dans la barre : comme [`Self::load`], et le site devient
    /// « de confiance » pour les téléchargements de cet onglet.
    pub fn load_typed(&self, url: &str) {
        self.shared.guard.borrow_mut().typed = url.to_owned();
        self.load(url);
    }

    /// URL décidée par NyxGuard à la place d'une navigation annulée
    /// (tentative `https://`, page « pas de connexion chiffrée ») : déjà
    /// vérifiée et notée comme chargement de l'app.
    pub fn load_replacement(&self, url: &str) {
        let _ = self.view.load_url(url);
    }

    /// « Continuer quand même » (cet hôte, cet onglet) — jamais pour un
    /// pays bloqué ni le dark web.
    pub fn proceed(&self, url: &str) {
        if self.shared.guard.borrow_mut().proceed(url) {
            let _ = self.view.load_url(url);
        }
    }

    /// Anti-empreinte réinjecté (liste « Autoriser ce site » changée).
    pub fn refresh_fp(&self) {
        webview2::set_fp_script(&self.view, &self.shared);
    }

    /// Réponse à l'alerte de téléchargement en attente (sinon rien).
    pub fn answer_download(&self, accept: bool) {
        self.shared.answer_download(accept);
    }

    /// NyxGuard sur la page affichée (menu ⋮).
    pub fn guard_state(&self) -> GuardState {
        let allowed = nyx_core::guard_api::allowlisted(&self.shared.current.borrow());
        GuardState { blocked: self.shared.guard.borrow().blocked, allowed }
    }

    /// Compteur à montrer dans les Paramètres ouverts dans cet onglet :
    /// celui de la page web précédente (la page interne ne bloque rien).
    pub fn guard_page_blocked(&self) -> u32 {
        let g = self.shared.guard.borrow();
        if crate::nav::is_internal(&self.shared.current.borrow()) { g.previous } else { g.blocked }
    }

    /// Économie de données réglée : script et page mis en accord.
    pub fn refresh_datasaver(&self) {
        webview2::set_datasaver(&self.view, &self.shared);
    }

    /// Menu du clic droit fermé : commande du moteur à exécuter (copier,
    /// coller… ; `None` : rien). Sans clic droit en attente : rien.
    pub fn answer_ctx(&self, engine_name: Option<&str>) {
        self.shared.answer_ctx(engine_name);
    }

    /// Réponse à l'autorisation demandée par le site (sinon rien).
    pub fn answer_permission(&self, allow: bool) {
        self.shared.answer_permission(allow);
    }

    /// Réponse à l'identifiant demandé par le site (`None` : annulé).
    pub fn answer_login(&self, login: Option<(&str, &str)>) {
        self.shared.answer_login(login);
    }

    /// Réponse au dialogue JS en attente (sinon rien).
    pub fn answer_dialog(&self, accept: bool, text: Option<&str>) {
        self.shared.answer_dialog(accept, text);
    }

    /// Sites assombris : script de début de document remis à jour pour la
    /// page engagée (réglage ou exception changés).
    pub fn refresh_dark(&self) {
        let current = self.shared.current.borrow().clone();
        webview2::set_dark_script(&self.view, &self.shared, &current);
    }

    /// Favicon de la page (PNG rendu par WebView2, `max` octets au plus).
    pub fn favicon(&self, max: usize, done: impl FnOnce(Vec<u8>) + 'static) {
        webview2::favicon_png(&self.view, max, done);
    }
}

/// Construit la WebView de l'onglet `id` chargeant `url` (URL moteur).
/// `private` : profil WebView2 InPrivate à part (`crate::private`), vérifié
/// après création — erreur s'il n'est pas effectif (jamais de faux privé).
#[allow(clippy::too_many_arguments)]
pub fn build(
    window: &Window,
    context: &mut WebContext,
    proxy: &EventLoopProxy<UserEvent>,
    id: TabId,
    url: &str,
    bounds: Rect,
    visible: bool,
    private: bool,
) -> wry::Result<ContentView> {
    let kind = crate::private::Kind::of(private);
    let shared = Rc::new(TabShared::default());
    // Premier chargement : décidé par l'app (onglet, fenêtre déjà vérifiée),
    // HTTPS d'abord, page d'alerte si besoin.
    let first = shared.guard.borrow_mut().user_load(url);
    let url = first.as_str();
    let secrets = Rc::new(Secrets::random());

    let nav_shared = shared.clone();
    let nav_proxy = proxy.clone();
    let on_navigate = move |target: String| {
        let verdict = nav::decide_main(
            &target,
            &nav_shared.current.borrow(),
            &nav_shared.pending_main.borrow(),
            adblock::guard(),
        );
        match verdict {
            Nav::Allow => {
                *nav_shared.pending_main.borrow_mut() = target;
                true
            }
            Nav::Deny => false,
            Nav::Redirect(to) => {
                let _ = nav_proxy.send_event(UserEvent::Load { tab: id, url: to.into() });
                false
            }
            Nav::Action(action) => {
                let _ = nav_proxy.send_event(UserEvent::Action { tab: id, action });
                false
            }
        }
    };

    // Jamais de fenêtre popup : la décision (nouvel onglet ou rien) est
    // prise par `webview2` (NewWindowRequested : geste, NyxGuard, politique).
    let on_new_window = |_target: String, _features| NewWindowResponse::Deny;

    let load_shared = shared.clone();
    let load_proxy = proxy.clone();
    let on_page_load = move |event: PageLoadEvent, url: String| {
        let loading = matches!(event, PageLoadEvent::Started);
        if loading {
            *load_shared.current.borrow_mut() = url;
            load_shared.guard.borrow_mut().new_document();
        }
        let _ = load_proxy.send_event(UserEvent::PageLoad { tab: id, loading });
    };

    let title_proxy = proxy.clone();
    let on_title = move |title: String| {
        let _ = title_proxy.send_event(UserEvent::Title { tab: id, title });
    };

    // Canal natif des pages (capture, actions internes). `source` = URL du
    // document émetteur selon WebView2 (jamais déclarée par la page).
    let ipc_shared = shared.clone();
    let ipc_proxy = proxy.clone();
    let on_ipc = move |request: wry::http::Request<String>| {
        let source = request.uri().to_string();
        // Raccourcis de la page Nouvel onglet : émetteur revalidé par l'app.
        if let Some(msg) = crate::home::parse_message(request.body()) {
            let event = crate::app::contenu::Event::Home { tab: id, source, msg };
            let _ = ipc_proxy.send_event(UserEvent::Contenu(event));
            return;
        }
        // Adresses (pont `address_autofill.js`) : contexte revalidé par l'app.
        // Onglet privé : pont non injecté, message d'une page ignoré.
        if let Some(msg) = nyx_core::address_autofill::parse_message(request.body()) {
            if kind.captures() {
                let _ = ipc_proxy.send_event(UserEvent::Address { tab: id, source, msg });
            }
            return;
        }
        let event = match ContentMsg::parse(request.body()) {
            // Onglet privé : aucune capture d'identifiants.
            Some(ContentMsg::Password { .. }) if !kind.captures() => None,
            Some(ContentMsg::Password { username, password, host }) => {
                content_ipc::password_host(&source, &ipc_shared.current.borrow(), &host)
                    .map(|host| UserEvent::Credential { host, username, password })
            }
            Some(ContentMsg::Action { url }) => content_ipc::action(&source, &url, adblock::guard())
                .map(|action| UserEvent::Action { tab: id, action }),
            Some(ContentMsg::Zoom { dir }) => Some(UserEvent::Zoom { tab: id, dir }),
            None => None,
        };
        if let Some(event) = event {
            let _ = ipc_proxy.send_event(event);
        }
    };

    // Pages internes : statiques servies tout de suite, celles qui lisent le
    // coffre rendues par l'app (thread UI). wry exige Send + Sync.
    let page_proxy = Mutex::new(proxy.clone());
    let on_protocol = move |_: wry::WebViewId<'_>, request: wry::http::Request<Vec<u8>>, responder: wry::RequestAsyncResponder| {
        let route = match protocol::target(&request) {
            Some((host, path, query)) => protocol::internal_route(&host, &path, &query),
            None => Route::Static(protocol::method_not_allowed()),
        };
        match route {
            Route::Static(asset) => responder.respond(protocol::to_response(asset)),
            Route::Dynamic(page) => {
                if let Ok(proxy) = page_proxy.lock() {
                    let _ = proxy.send_event(UserEvent::Serve { page, responder: Responder(responder) });
                }
            }
        }
    };

    let mut builder = WebViewBuilder::new_with_web_context(context)
        .with_url(url)
        .with_bounds(bounds)
        .with_visible(visible)
        .with_focused(visible)
        .with_background_color(BACKGROUND)
        .with_https_scheme(true)
        .with_additional_browser_args(BROWSER_ARGS)
        .with_theme(wry::Theme::Dark)
        .with_devtools(cfg!(debug_assertions))
        // Zoom du moteur coupé (et sa bulle « 110 % ») : Ctrl+±/0 et
        // Ctrl+molette passent par Nyx (`keys`, `content_ipc::ZOOM_JS`).
        .with_hotkeys_zoom(false)
        // Onglet privé : profil InPrivate nommé, à part (crate::private).
        .with_incognito(kind.is_private());
    if let Some(profile) = kind.profile() {
        builder = builder.with_profile_name(profile);
    }
    // Capture des identifiants et pont d'adresses : jamais en privé.
    if kind.captures() {
        builder = builder
            .with_initialization_script_for_main_only(CAPTURE_JS, true)
            .with_initialization_script_for_main_only(nyx_core::address_autofill::BRIDGE_JS, true);
    }
    let view = builder
        .with_initialization_script_for_main_only(secrets.page_script(), false)
        .with_initialization_script_for_main_only(content_ipc::ZOOM_JS, true)
        .with_asynchronous_custom_protocol("nyx".into(), on_protocol)
        .with_ipc_handler(on_ipc)
        .with_navigation_handler(on_navigate)
        .with_new_window_req_handler(on_new_window)
        .with_on_page_load_handler(on_page_load)
        .with_document_title_changed_handler(on_title)
        .with_permission_handler(permission)
        .build_as_child(window)?;
    // Privé demandé mais profil InPrivate non effectif (runtime ancien) :
    // la WebView est libérée aussitôt, aucun onglet n'est ouvert.
    if kind.is_private() && !webview2::is_in_private(&view) {
        drop(view);
        crate::journal::avert(crate::journal::area::PRIVE, "Profil InPrivate non effectif : onglet privé refusé (runtime trop ancien)");
        return Err(wry::Error::Io(std::io::Error::new(std::io::ErrorKind::Unsupported, crate::private::UNSUPPORTED)));
    }

    let mut hooks = Hooks::default();
    if let Err(err) = webview2::install_content_hooks(&view, id, shared.clone(), secrets, proxy.clone(), &mut hooks) {
        // Sans ces hooks l'onglet fonctionne, mais sans blocage : on le dit.
        nyx_core::sec_log::emit(nyx_core::sec_log::Level::Warn, &format!("hooks WebView2 : {err}"));
        crate::journal::hresult(crate::journal::area::WEBVIEW, &format!("onglet {id} : gestionnaires NyxGuard"), err.code().0);
    }
    if let Err(err) = webview2::install_console(&view, id, proxy.clone(), &mut hooks) {
        // Onglet utilisable ; seule la console (lecture seule) restera vide.
        nyx_core::sec_log::emit(nyx_core::sec_log::Level::Warn, &format!("console WebView2 : {err}"));
        crate::journal::hresult(crate::journal::area::WEBVIEW, &format!("onglet {id} : console"), err.code().0);
    }
    // Journal de diagnostic : processus disparu, navigations en échec.
    webview2::install_diagnostic_hooks(&view, id, kind.is_private(), shared.clone(), proxy.clone(), &mut hooks);
    if kind.is_private() {
        crate::journal::info(crate::journal::area::PRIVE, format!("Onglet {id} : profil InPrivate « {} » vérifié", crate::private::PROFILE));
    }
    Ok(ContentView { _hooks: hooks, view, shared, zoom: std::cell::Cell::new(1.0) })
}

/// Permissions : jamais d'accord automatique. Caméra, micro, position,
/// notifications, presse-papiers, téléchargements multiples, fichiers →
/// question de Nyx sous la barre (`webview2`, `demandes` : jamais la bulle
/// d'Edge) ; capteurs, MIDI, polices locales, gestion des
/// fenêtres → refus silencieux. Lecture automatique (`Autoplay`) et
/// contenus protégés (DRM PlayReady / Widevine, `Other` : WebView2 n'expose
/// pas de type dédié) : comportement du runtime, jamais refusés ici.
fn permission(kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::Midi
        | PermissionKind::Sensors
        | PermissionKind::LocalFonts
        | PermissionKind::WindowManagement => PermissionResponse::Deny,
        _ => PermissionResponse::Default,
    }
}
