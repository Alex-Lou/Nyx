//! Seul module `unsafe` de nyx-win : accès COM WebView2 pour ce que wry
//! n'expose pas.
//!
//! • filtre `WebResourceRequested` (blocage pub/traqueurs des sous-ressources,
//!   réponses neutres `$redirect`, requêtes des service workers comprises) ;
//! • NyxGuard des onglets : canal `nyxguard` du script de page
//!   (`WebMessageReceived` du cadre principal et de chaque iframe suivie par
//!   `FrameCreated`), navigations décidées par la page (`NavigationStarting`
//!   annulée sur place), fenêtres (`NewWindowRequested`), dialogues JS
//!   (`ScriptDialogOpening`), amorçage des scriptlets ;
//! • prévention du pistage `Strict` (API Profile) ;
//! • `DownloadStarting` : fenêtre de téléchargement d'Edge jamais montrée
//!   (`Handled`), téléchargement suivi dans la page de Nyx
//!   (`telechargements` ; SmartScreen et MOTW restent appliqués par le
//!   moteur) ; exécutables et scripts retenus (report) jusqu'à
//!   « Télécharger quand même » ; pays bloqués refusés ;
//! • HTTPS d'abord : `NavigationCompleted` en échec sur la tentative
//!   https → page « pas de connexion chiffrée » ;
//! • rien d'Edge dans un onglet ([`set_nyx_only`]) : pages d'erreur
//!   intégrées, barre d'état, bulles mots de passe / saisie automatique
//!   coupées ;
//! • autres échecs de la navigation principale (réseau, certificat annulé
//!   par `ServerCertificateErrorDetected`, identifiants, page arrêtée par
//!   `ProcessFailed`) → page d'échec de Nyx (`hors_ligne`) ; son
//!   Actualiser / Réessayer et son Retour suivent l'historique (protocole
//!   DevTools, lecture et saut d'entrée seulement) ;
//! • anti-empreinte (`assets/nyxguard/fp.js`) en début de document ;
//! • `HistoryChanged` / `SourceChanged`, précédent/suivant/arrêt, titre ;
//! • raccourcis clavier (`AcceleratorKeyPressed`) ;
//! • console en lecture seule (événements du protocole DevTools : seuls
//!   `Runtime.enable` / `Log.enable` sont appelés, jamais d'évaluation) ;
//! • facteur de zoom courant ;
//! • découpe (région Win32) du chrome pendant que le menu ⋮ ou la liste
//!   des suggestions est ouvert ;
//! • onglets privés : profil InPrivate effectif relu après création ;
//!   vignettes de la vue des onglets (`CapturePreview`, PNG en mémoire) ;
//! • contenu : script « sites assombris » en début de document, favicon
//!   des pages (raccourcis de l'accueil : `FaviconChanged`, `GetFavicon`) ;
//! • boîtes de dernier recours (démarrage impossible, moteur web absent).
//!
//! SÛRETÉ : chaque appel COM porte sur une interface obtenue de wry (ou d'un
//! `cast` vérifié) et vivante pendant l'appel ; les chaînes sorties (`PWSTR`)
//! sont libérées par `take_pwstr`. Les callbacks s'exécutent sur le thread UI
//! (modèle de threading WebView2), comme le reste de la coquille. Aucune
//! politique ici : les décisions viennent de `adblock`, `guard`, `downloads`,
//! `keys`. Les gestionnaires d'un onglet sont retirés à sa fermeture
//! ([`Hooks`]) : aucune fermeture ne survit à la WebView.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    BasicAuthenticationRequestedEventHandler, LaunchingExternalUriSchemeEventHandler, NotificationReceivedEventHandler,
    PermissionRequestedEventHandler, BytesReceivedChangedEventHandler, StateChangedEventHandler,
    FindActiveMatchIndexChangedEventHandler, FindMatchCountChangedEventHandler,
    CallDevToolsProtocolMethodCompletedHandler, CapturePreviewCompletedHandler, ContainsFullScreenElementChangedEventHandler,
    ContextMenuRequestedEventHandler,
    DevToolsProtocolEventReceivedEventHandler,
    DownloadStartingEventHandler, FaviconChangedEventHandler, FrameChildFrameCreatedEventHandler, FrameCreatedEventHandler,
    FrameDestroyedEventHandler, FrameWebMessageReceivedEventHandler, GetFaviconCompletedHandler, HistoryChangedEventHandler,
    NavigationCompletedEventHandler, NavigationStartingEventHandler, NewWindowRequestedEventHandler, ScriptDialogOpeningEventHandler,
    ServerCertificateErrorDetectedEventHandler, SourceChangedEventHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler,
};
use windows::core::{w, IUnknown, Interface, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, RGN_OR};
use windows::Win32::System::Com::{IStream, STREAM_SEEK_END, STREAM_SEEK_SET};
use windows::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, SetWindowPos, HWND_TOP, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_YESNO, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE,
};
use wry::{WebView, WebViewExtWindows};

use crate::app::UserEvent;
use crate::downloads::{self, Plan};
use crate::guard::{self, DialogKind, MainNav, NavKind, NavVerdict, Secrets, TabGuard};
use crate::hors_ligne::Intercept;
use crate::tabs::TabId;
use crate::{adblock, console, keys};

/// Iframes suivies au plus par onglet (canal `nyxguard`) ; au-delà, leur
/// script de page garde ses défenses locales, sans filtrage cosmétique.
const MAX_FRAMES: usize = 128;
/// Message de page lu au plus (secret + message borné par `guard_api`).
const MAX_RAW_MESSAGE: usize = nyx_core::guard_api::MAX_PAGE_MESSAGE + 64;
/// Texte d'un dialogue JS transmis au chrome (caractères).
const MAX_DIALOG_TEXT: usize = 1000;

/// État d'un onglet partagé entre les handlers wry et COM (thread UI).
/// Emprunts toujours brefs, jamais tenus pendant un appel COM.
#[derive(Debug, Default)]
pub struct TabShared {
    /// URL de la page engagée (source des requêtes, frontière interne).
    pub current: RefCell<String>,
    /// URL de la navigation principale en cours (seul « document » jamais bloqué).
    pub pending_main: RefCell<String>,
    /// NyxGuard de l'onglet (compteurs, lien touché, fenêtres, dialogues).
    pub guard: RefCell<TabGuard>,
    /// Dialogue JS en attente d'une réponse du chrome.
    dialog: RefCell<Option<DialogReply>>,
    /// Scriptlets amorcés pour la prochaine page (un seul script à la fois).
    primed: RefCell<Option<Primed>>,
    /// Anti-empreinte enregistré (réinjecté quand les sites autorisés changent).
    fp: RefCell<Option<Primed>>,
    /// Téléchargement retenu en attente de « Télécharger quand même ».
    download: RefCell<Option<DownloadReply>>,
    /// Sites assombris : script de début de document de la page visée.
    dark: RefCell<Option<Primed>>,
    /// Économie de données : page économe, images cliquées (politique
    /// `nyx_core::datasaver`).
    pub datasaver: RefCell<nyx_core::datasaver::PageState>,
    /// Économie de données : script de début de document (réglage actif).
    datasaver_js: RefCell<Option<Primed>>,
    /// Page « hors ligne » : « Réessayer » demandé par Nyx, le retour
    /// vers l'entrée en échec qui suit est voulu (une fois).
    offline_retry: Cell<bool>,
    /// Certificat refusé pendant la navigation principale en cours
    /// (`ServerCertificateErrorDetected`, code 1 à 5 ; 0 : aucun) : la page
    /// Nyx « connexion pas sûre » même si WebView2 termine en « annulée ».
    cert_error: Cell<i32>,
    /// Clic droit en attente du menu de Nyx (report WebView2).
    ctx: RefCell<Option<CtxReply>>,
    /// Autorisation demandée par le site, en attente de la question de Nyx.
    perm: RefCell<Option<PermReply>>,
    /// Identifiant demandé par le site, en attente de la question de Nyx.
    auth: RefCell<Option<AuthReply>>,
}

impl TabShared {
    /// Répond au téléchargement retenu : `false` = annulé.
    pub fn answer_download(&self, accept: bool) {
        let reply = self.download.borrow_mut().take();
        if let Some(reply) = reply {
            reply.answer(accept);
        }
    }

    /// Répond au dialogue JS en attente (`accept`, saisie d'un `prompt()`).
    pub fn answer_dialog(&self, accept: bool, text: Option<&str>) {
        let reply = self.dialog.borrow_mut().take();
        if let Some(reply) = reply {
            reply.answer(accept, text);
        }
    }
}

impl TabShared {
    /// Menu du clic droit fermé : commande du moteur `name` à exécuter
    /// (copier, coller…), `None` : rien.
    pub fn answer_ctx(&self, name: Option<&str>) {
        let reply = self.ctx.borrow_mut().take();
        if let Some(reply) = reply {
            reply.answer(name);
        }
    }
}

/// Clic droit retenu (report WebView2) : le menu d'Edge n'est jamais
/// montré ; la commande choisie dans le menu de Nyx lui est rendue.
pub struct CtxReply {
    args: ICoreWebView2ContextMenuRequestedEventArgs,
    deferral: Option<ICoreWebView2Deferral>,
    /// Entrées du menu par défaut : `(nom, identifiant de commande)`.
    items: Vec<(String, i32)>,
}

impl std::fmt::Debug for CtxReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CtxReply")
    }
}

impl CtxReply {
    fn answer(mut self, name: Option<&str>) {
        let id = name.and_then(|n| self.items.iter().find(|(m, _)| m == n)).map(|(_, id)| *id);
        if let Some(d) = self.deferral.take() {
            // SAFETY : `args` et `deferral` viennent de l'événement
            // ContextMenuRequested de cet onglet, gardés vivants par ce
            // struct ; thread UI ; report terminé une seule fois.
            unsafe {
                if let Some(id) = id {
                    let _ = self.args.SetSelectedCommandId(id);
                }
                let _ = d.Complete();
            }
        }
    }
}

impl Drop for CtxReply {
    fn drop(&mut self) {
        if let Some(d) = self.deferral.take() {
            // SAFETY : report vivant (possédé), terminé une seule fois.
            let _ = unsafe { d.Complete() };
        }
    }
}

impl TabShared {
    /// Réponse à l'autorisation en attente (`false` : refusée).
    pub fn answer_permission(&self, allow: bool) {
        let reply = self.perm.borrow_mut().take();
        if let Some(mut reply) = reply {
            reply.finish(allow);
        }
    }

    /// Réponse à l'identifiant demandé (`None` : annulé).
    pub fn answer_login(&self, login: Option<(&str, &str)>) {
        let reply = self.auth.borrow_mut().take();
        if let Some(mut reply) = reply {
            reply.finish(login);
        }
    }
}

/// Autorisation retenue (report WebView2) ; sans réponse, refusée.
pub struct PermReply {
    args: ICoreWebView2PermissionRequestedEventArgs,
    deferral: Option<ICoreWebView2Deferral>,
}

impl std::fmt::Debug for PermReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PermReply")
    }
}

impl PermReply {
    fn finish(&mut self, allow: bool) {
        if let Some(d) = self.deferral.take() {
            let state = if allow { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DENY };
            // SAFETY : `args` et `deferral` viennent de l'événement
            // PermissionRequested de cet onglet, gardés vivants par ce
            // struct ; thread UI ; report terminé une seule fois.
            unsafe {
                let _ = self.args.SetState(state);
                let _ = d.Complete();
            }
        }
    }
}

impl Drop for PermReply {
    fn drop(&mut self) {
        self.finish(false);
    }
}

/// Identifiant demandé par un site, retenu (report WebView2) ; sans
/// réponse, annulé (le site montre sa page « non autorisé »).
pub struct AuthReply {
    args: ICoreWebView2BasicAuthenticationRequestedEventArgs,
    deferral: Option<ICoreWebView2Deferral>,
}

impl std::fmt::Debug for AuthReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AuthReply")
    }
}

impl AuthReply {
    fn finish(&mut self, login: Option<(&str, &str)>) {
        if let Some(d) = self.deferral.take() {
            // SAFETY : `args` et `deferral` viennent de l'événement
            // BasicAuthenticationRequested de cet onglet, gardés vivants par
            // ce struct ; chaînes possédées le temps de l'appel ; thread UI ;
            // report terminé une seule fois.
            unsafe {
                let filled = login.and_then(|(user, pass)| {
                    let response = self.args.Response().ok()?;
                    response.SetUserName(&HSTRING::from(user)).ok()?;
                    response.SetPassword(&HSTRING::from(pass)).ok()
                });
                if filled.is_none() {
                    let _ = self.args.SetCancel(true);
                }
                let _ = d.Complete();
            }
        }
    }
}

impl Drop for AuthReply {
    fn drop(&mut self) {
        self.finish(None);
    }
}

/// Lit une chaîne COM optionnelle (`has` faux : vide).
fn read_opt(
    has: impl FnOnce(&mut BOOL) -> windows::core::Result<()>,
    get: impl FnOnce(&mut PWSTR) -> windows::core::Result<()>,
) -> String {
    let mut on = BOOL::default();
    if has(&mut on).is_err() || !on.as_bool() {
        return String::new();
    }
    let mut s = PWSTR::null();
    if get(&mut s).is_err() {
        return String::new();
    }
    take_pwstr(s)
}

/// Script d'amorçage enregistré (`id` : `None` tant que WebView2 ne l'a pas
/// confirmé).
#[derive(Debug)]
struct Primed {
    js: String,
    id: Option<String>,
}

/// Dialogue JS retenu (report WebView2) ; sans réponse, il est fermé
/// (annulé) quand la réponse est abandonnée.
pub struct DialogReply {
    args: ICoreWebView2ScriptDialogOpeningEventArgs,
    deferral: Option<ICoreWebView2Deferral>,
}

impl std::fmt::Debug for DialogReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DialogReply")
    }
}

impl DialogReply {
    fn answer(mut self, accept: bool, text: Option<&str>) {
        // SAFETY : `args` et `deferral` viennent de l'événement
        // ScriptDialogOpening de cet onglet, gardés vivants par ce struct ;
        // thread UI.
        unsafe {
            if accept {
                if let Some(text) = text {
                    let _ = self.args.SetResultText(&HSTRING::from(text));
                }
                let _ = self.args.Accept();
            }
            if let Some(d) = self.deferral.take() {
                let _ = d.Complete();
            }
        }
    }
}

impl Drop for DialogReply {
    fn drop(&mut self) {
        if let Some(d) = self.deferral.take() {
            // SAFETY : report vivant (possédé), terminé une seule fois.
            let _ = unsafe { d.Complete() };
        }
    }
}

/// Téléchargement retenu (report WebView2) ; sans réponse, il est annulé.
pub struct DownloadReply {
    args: ICoreWebView2DownloadStartingEventArgs,
    deferral: Option<ICoreWebView2Deferral>,
    /// Suivi dans la page des téléchargements, lancé si accepté.
    track: Option<Box<dyn FnOnce()>>,
}

impl std::fmt::Debug for DownloadReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DownloadReply")
    }
}

impl DownloadReply {
    fn answer(mut self, accept: bool) {
        self.finish(accept);
    }

    fn finish(&mut self, accept: bool) {
        if let Some(track) = self.track.take().filter(|_| accept) {
            track();
        }
        if let Some(d) = self.deferral.take() {
            // SAFETY : `args` et `deferral` viennent de l'événement
            // DownloadStarting de cet onglet, gardés vivants par ce struct ;
            // thread UI ; report terminé une seule fois.
            unsafe {
                if !accept {
                    let _ = self.args.SetCancel(true);
                }
                let _ = d.Complete();
            }
        }
    }
}

impl Drop for DownloadReply {
    fn drop(&mut self) {
        self.finish(false);
    }
}

/// Retrait d'un gestionnaire COM (interface + jeton capturés).
type Remover = Box<dyn FnOnce()>;

/// Gestionnaires COM d'un onglet. À la fermeture (drop, AVANT la WebView),
/// chacun est retiré : les fermetures (qui tiennent l'état de l'onglet)
/// sont libérées, aucune ne survit à l'onglet.
#[derive(Default)]
pub struct Hooks {
    removers: Vec<Remover>,
    frames: Option<Rc<FrameCtx>>,
}

impl std::fmt::Debug for Hooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Hooks({})", self.removers.len())
    }
}

impl Drop for Hooks {
    /// Onglet fermé : les gestionnaires ne sont PAS retirés un à un. La
    /// WebView est fermée juste après (champ suivant de `ContentView`) et
    /// WebView2 libère alors elle-même tous ses gestionnaires. Les retirer
    /// à la main, surtout sur des iframes déjà détruites par la page (pubs),
    /// arrêtait net le moteur (0x80000003 dans EmbeddedBrowserWebView.dll,
    /// pile traduite : `Hooks::drop` → retrait d'un gestionnaire).
    fn drop(&mut self) {
        if let Some(ctx) = self.frames.take() {
            ctx.forget_all();
        }
        // Références COM rendues sans aucun appel au moteur.
        self.removers.clear();
    }
}

/// Iframes suivies d'un onglet (canal `nyxguard` de chacune).
struct FrameCtx {
    shared: Rc<TabShared>,
    secrets: Rc<Secrets>,
    /// Cadres vivants : identité COM (IUnknown) → retraits.
    live: RefCell<Vec<(*mut c_void, Vec<Remover>)>>,
    /// Retraits des cadres détruits, exécutés hors de leurs propres
    /// gestionnaires (au prochain cadre créé, ou à la fermeture).
    dead: RefCell<Vec<Remover>>,
}

impl FrameCtx {
    /// Fermeture de l'onglet : tout est oublié sans appeler le moteur.
    fn forget_all(&self) {
        let live: Vec<_> = self.live.borrow_mut().drain(..).collect();
        drop(live);
        let dead: Vec<Remover> = self.dead.borrow_mut().drain(..).collect();
        drop(dead);
    }

    /// Cadres détruits par la page : leurs gestionnaires sont déjà libérés
    /// par WebView2 ; appeler `remove_*` sur un cadre détruit arrête le
    /// moteur. On rend seulement nos références.
    fn release_dead(&self) {
        let dead: Vec<Remover> = self.dead.borrow_mut().drain(..).collect();
        drop(dead);
    }

    /// Cadre détruit : ses retraits passent à la file des morts.
    fn forget(&self, key: *mut c_void) {
        let mut live = self.live.borrow_mut();
        if let Some(pos) = live.iter().position(|(k, _)| *k == key) {
            let (_, removers) = live.swap_remove(pos);
            drop(live);
            self.dead.borrow_mut().extend(removers);
        }
    }
}

/// Identité COM d'un objet (pointeur IUnknown, stable pour un objet).
fn identity<I: Interface>(obj: &I) -> Option<*mut c_void> {
    obj.cast::<IUnknown>().ok().map(|u| u.as_raw())
}

/// Lit `(URL du document émetteur, message texte)` ; `None` si le message
/// n'est pas une chaîne ou dépasse la taille admise.
fn message_of(args: &ICoreWebView2WebMessageReceivedEventArgs) -> Option<(String, String)> {
    let (mut source, mut text) = (PWSTR::null(), PWSTR::null());
    // SAFETY : `args` vient de l'événement en cours ; chaînes rendues par
    // WebView2 et libérées par `take_pwstr`.
    unsafe {
        args.Source(&mut source).ok()?;
        let source = take_pwstr(source);
        args.TryGetWebMessageAsString(&mut text).ok()?;
        let text = take_pwstr(text);
        (text.len() <= MAX_RAW_MESSAGE).then_some((source, text))
    }
}

/// Compteur de la page changé : bouclier de la barre rafraîchi (au plus
/// deux fois par seconde, cf. `TabGuard::take_notify`).
fn notify_count(shared: &TabShared, proxy: &EventLoopProxy<UserEvent>, tab: TabId) {
    if shared.guard.borrow_mut().take_notify(Instant::now()) {
        let _ = proxy.send_event(UserEvent::Guard(crate::app::bouclier::Event::Counted { tab }));
    }
}

/// Message de l'économie de données (`nyxdatasaver`) : `Some(réponse
/// éventuelle)` s'il en est un, `None` s'il s'agit d'un message NyxGuard.
fn datasaver_reply(shared: &TabShared, secrets: &Secrets, source: &str, raw: &str) -> Option<Option<String>> {
    let body = secrets.datasaver(raw)?;
    let payload = shared.datasaver.borrow_mut().message(body);
    Some(payload.and_then(|p| secrets.outbound_datasaver(source, &p)))
}

/// Branche le canal `nyxguard` d'une iframe (et de ses enfants, si le
/// runtime le permet). Bornes : [`MAX_FRAMES`] cadres vivants par onglet.
fn wire_frame(frame: ICoreWebView2Frame, ctx: &Rc<FrameCtx>) -> windows::core::Result<()> {
    ctx.release_dead();
    let Some(key) = identity(&frame) else { return Ok(()) };
    if ctx.live.borrow().len() >= MAX_FRAMES {
        return Ok(());
    }
    let mut removers: Vec<Remover> = Vec::new();
    let mut token = 0i64;
    // SAFETY : `frame` vient de FrameCreated (vivant) ; gestionnaires
    // retirés par `FrameCtx` (destruction du cadre ou fermeture d'onglet).
    let result = unsafe {
        (|| -> windows::core::Result<()> {
            let frame2: ICoreWebView2Frame2 = frame.cast()?;
            let c = ctx.clone();
            frame2.add_WebMessageReceived(
                &FrameWebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
                    crate::crash::crumb("wv:FrameWebMessageReceivedEventHandler");
                    let (Some(sender), Some(args)) = (sender, args) else { return Ok(()) };
                    let Some((source, raw)) = message_of(&args) else { return Ok(()) };
                    let page = c.shared.current.borrow().clone();
                    let reply = match datasaver_reply(&c.shared, &c.secrets, &source, &raw) {
                        Some(reply) => reply,
                        None => c.shared.guard.borrow_mut().message(&c.secrets, &source, &page, false, &raw, Instant::now()),
                    };
                    if let Some(reply) = reply {
                        sender.cast::<ICoreWebView2Frame2>()?.PostWebMessageAsString(&HSTRING::from(reply))?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let (f, t) = (frame2.clone(), token);
            removers.push(Box::new(move || {
                let _ = f.remove_WebMessageReceived(t);
            }));

            if let Ok(frame7) = frame.cast::<ICoreWebView2Frame7>() {
                let c = ctx.clone();
                frame7.add_FrameCreated(
                    &FrameChildFrameCreatedEventHandler::create(Box::new(move |_, args| {
                        crate::crash::crumb("wv:FrameChildFrameCreatedEventHandler");
                        if let Some(args) = args {
                            let _ = wire_frame(args.Frame()?, &c);
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                let t = token;
                removers.push(Box::new(move || {
                    let _ = frame7.remove_FrameCreated(t);
                }));
            }

            let c = ctx.clone();
            frame.add_Destroyed(
                &FrameDestroyedEventHandler::create(Box::new(move |sender, _| {
                    crate::crash::crumb("wv:FrameDestroyedEventHandler");
                    if let Some(key) = sender.as_ref().and_then(identity) {
                        c.forget(key);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let (f, t) = (frame.clone(), token);
            removers.push(Box::new(move || {
                let _ = f.remove_Destroyed(t);
            }));
            Ok(())
        })()
    };
    // Même en cas d'échec partiel : ce qui a été branché sera retiré.
    if !removers.is_empty() {
        ctx.live.borrow_mut().push((key, removers));
    }
    result
}

/// Amorçage : scriptlets de `target` en début de document pour son
/// origine, remplaçant ceux de la page précédente (au plus un script, plus
/// un en cours d'enregistrement). Rien si le site est autorisé, le
/// bouclier coupé, ou aucun scriptlet ne vise cet hôte.
fn prime(core: &ICoreWebView2, shared: &Rc<TabShared>, target: &str) {
    replace_script(core, shared, |s| &s.primed, guard::prime_script(target));
}

/// Anti-empreinte (`guard_api::fp_script`, sites autorisés à jour) en début
/// de document, tous les cadres ; remplace le précédent.
pub fn set_fp_script(view: &WebView, shared: &Rc<TabShared>) {
    crate::crash::crumb("wv:set_fp_script");
    let js = nyx_core::guard_api::fp_script();
    replace_script(&view.webview(), shared, |s| &s.fp, Some(js));
}

/// Sites assombris (`darken::script_for`) : script de début de document
/// pour `target`, remplaçant le précédent (retiré si sans objet).
pub fn set_dark_script(view: &WebView, shared: &Rc<TabShared>, target: &str) {
    crate::crash::crumb("wv:set_dark_script");
    replace_script(&view.webview(), shared, |s| &s.dark, crate::darken::script_for(target));
}

/// Économie de données réglée (Paramètres) : script posé ou retiré pour les
/// prochains documents ; coupée, les images de la page passent aussitôt.
pub fn set_datasaver(view: &WebView, shared: &Rc<TabShared>) {
    crate::crash::crumb("wv:set_datasaver");
    if !guard::datasaver_enabled() {
        shared.datasaver.borrow_mut().disable();
    }
    replace_script(&view.webview(), shared, |s| &s.datasaver_js, guard::datasaver_script());
}

/// Remplace le script de début de document gardé dans `slot` (au plus un
/// script, plus un en cours d'enregistrement).
fn replace_script(
    core: &ICoreWebView2,
    shared: &Rc<TabShared>,
    slot: fn(&TabShared) -> &RefCell<Option<Primed>>,
    js: Option<String>,
) {
    if slot(shared).borrow().as_ref().map(|p| &p.js) == js.as_ref() {
        return;
    }
    let old = slot(shared).replace(js.clone().map(|js| Primed { js, id: None }));
    // SAFETY : `core` est la WebView vivante de l'onglet (émetteur de
    // l'événement en cours) ; identifiants rendus par WebView2.
    unsafe {
        if let Some(Primed { id: Some(id), .. }) = old {
            let _ = core.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id));
        }
        let Some(js) = js else { return };
        let (state, owner, mine) = (shared.clone(), core.clone(), js.clone());
        let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |result, id| {
            crate::crash::crumb("wv:AddScriptToExecuteOnDocumentCreatedCompletedHandler");
            if result.is_err() {
                return Ok(());
            }
            let current = {
                let mut primed = slot(&state).borrow_mut();
                match primed.as_mut() {
                    Some(p) if p.js == mine && p.id.is_none() => {
                        p.id = Some(id.clone());
                        true
                    }
                    _ => false,
                }
            };
            // Déjà remplacé par une page suivante : retiré aussitôt.
            if !current {
                let _ = owner.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id));
            }
            Ok(())
        }));
        let _ = core.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(js), &handler);
    }
}

fn dialog_kind(kind: COREWEBVIEW2_SCRIPT_DIALOG_KIND) -> Option<DialogKind> {
    Some(match kind {
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT => DialogKind::Alert,
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM => DialogKind::Confirm,
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT => DialogKind::Prompt,
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD => DialogKind::BeforeUnload,
        _ => return None,
    })
}

fn clip(text: String) -> String {
    match text.char_indices().nth(MAX_DIALOG_TEXT) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text,
    }
}

/// Branche les hooks COM d'un onglet de contenu. Chaque gestionnaire posé
/// est inscrit dans `hooks` (retiré à la fermeture), même si un suivant
/// échoue.
pub fn install_content_hooks(
    view: &WebView,
    tab: TabId,
    shared: Rc<TabShared>,
    secrets: Rc<Secrets>,
    proxy: EventLoopProxy<UserEvent>,
    hooks: &mut Hooks,
) -> windows::core::Result<()> {
    crate::crash::crumb("wv:install_content_hooks");
    let core = view.webview();
    let env = view.environment();
    set_nyx_only(&core);
    set_strict_tracking_prevention(&core);
    set_fp_script(view, &shared);
    // Économie de données : posée ici (hors de tout gestionnaire), puis
    // par `set_datasaver` quand le réglage change.
    set_datasaver(view, &shared);
    let mut token = 0i64;
    // Inscrit le retrait d'un gestionnaire posé sur `$obj` (appelé dans le
    // bloc `unsafe` ci-dessous : interface gardée vivante par la fermeture,
    // jeton rendu par l'ajout correspondant).
    macro_rules! keep {
        ($obj:expr, $remove:ident) => {{
            let (obj, t) = ($obj.clone(), token);
            hooks.removers.push(Box::new(move || {
                let _ = obj.$remove(t);
            }));
        }};
    }
    // SAFETY : `core`, `env` viennent de wry (WebView vivante pendant
    // l'appel) ; les gestionnaires tournent sur le thread UI et sont
    // retirés par `hooks` avant la destruction de la WebView. Aucune
    // fermeture ne capture `core` (cycle) : elles utilisent l'émetteur.
    unsafe {
        // ── Blocage des sous-ressources (service workers compris) ────────
        match core.cast::<ICoreWebView2_22>() {
            Ok(core22) => core22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?,
            Err(_) => core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
        }
        let blocker = shared.clone();
        let count_proxy = proxy.clone();
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                crate::crash::crumb("wv:WebResourceRequestedEventHandler");
                let Some(args) = args else { return Ok(()) };
                let mut uri = PWSTR::null();
                args.Request()?.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                args.ResourceContext(&mut context)?;
                // Économie de données : image d'une page économe, jamais
                // cliquée → réponse vide (le script pose un cadre à cliquer).
                let image = context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE;
                if image && blocker.datasaver.borrow().blocks(&uri, true) {
                    args.SetResponse(&env.CreateWebResourceResponse(None, 403, w!("Data saver"), w!(""))?)?;
                    return Ok(());
                }
                let kind = resource_type(context, &uri, &blocker.pending_main.borrow());
                let page = blocker.current.borrow().clone();
                let Some(decision) = adblock::block(&uri, &page, kind) else { return Ok(()) };
                blocker.guard.borrow_mut().count();
                notify_count(&blocker, &count_proxy, tab);
                // `$redirect` : réponse neutre servie à la place (le script
                // de la page trouve ce qu'il attend) ; sinon refus.
                let response = match nyx_core::adfilter::redirect_parts(&decision) {
                    Some((mime, body)) => {
                        let stream = SHCreateMemStream(Some(&body));
                        let headers = HSTRING::from(format!("Content-Type: {mime}\r\nAccess-Control-Allow-Origin: *"));
                        env.CreateWebResourceResponse(stream.as_ref(), 200, w!("OK"), &headers)?
                    }
                    None => env.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?,
                };
                args.SetResponse(&response)?;
                Ok(())
            })),
            &mut token,
        )?;
        keep!(core, remove_WebResourceRequested);

        // ── Téléchargements : nom assaini, UI native conservée ───────────
        let core4 = core.cast::<ICoreWebView2_4>()?;
        let dl_proxy = proxy.clone();
        let dl_shared = shared.clone();
        core4.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                crate::crash::crumb("wv:DownloadStartingEventHandler");
                let Some(args) = args else { return Ok(()) };
                // Jamais la petite fenêtre de téléchargement d'Edge : page
                // des téléchargements de Nyx (SmartScreen et la marque
                // « venu d'internet » restent appliqués par le moteur).
                args.SetHandled(true)?;
                let op = args.DownloadOperation()?;
                let (mut uri, mut mime, mut path) = (PWSTR::null(), PWSTR::null(), PWSTR::null());
                op.Uri(&mut uri)?;
                op.MimeType(&mut mime)?;
                args.ResultFilePath(&mut path)?;
                let (uri, mime, path) = (take_pwstr(uri), take_pwstr(mime), PathBuf::from(take_pwstr(path)));
                let fallback = std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Downloads"));
                let event = match downloads::plan(&path, &uri, &mime, fallback.as_deref(), Path::exists) {
                    Plan::Save { name, path: chosen } => {
                        if let Some(chosen) = &chosen {
                            args.SetResultFilePath(&HSTRING::from(chosen.as_os_str()))?;
                        }
                        let track: Box<dyn FnOnce()> = {
                            let (op, proxy, name) = (op.clone(), dl_proxy.clone(), name.clone());
                            let file = chosen.unwrap_or(path);
                            Box::new(move || track_download(op, name, &file, proxy))
                        };
                        // NyxGuard : pays bloqué → refusé en silence ;
                        // exécutable / script → retenu jusqu'à la réponse.
                        let page = dl_shared.current.borrow().clone();
                        let typed = dl_shared.guard.borrow().typed.clone();
                        let alert = nyx_core::guard_api::download_alert(&name, &mime, &uri, &page, &typed);
                        if alert == "block" {
                            args.SetCancel(true)?;
                            dl_shared.guard.borrow_mut().count();
                            return Ok(());
                        }
                        if !alert.is_empty() {
                            let deferral = Some(args.GetDeferral()?);
                            let reply = DownloadReply { args: args.clone(), deferral, track: Some(track) };
                            // Une alerte précédente sans réponse : annulée.
                            let previous = dl_shared.download.replace(Some(reply));
                            drop(previous);
                            let _ = dl_proxy.send_event(UserEvent::DownloadAsk { tab, alert });
                            return Ok(());
                        }
                        track();
                        UserEvent::Download { name, blocked: false }
                    }
                    Plan::Cancel { name } => {
                        args.SetCancel(true)?;
                        UserEvent::Download { name, blocked: true }
                    }
                };
                let _ = dl_proxy.send_event(event);
                Ok(())
            })),
            &mut token,
        )?;
        keep!(core4, remove_DownloadStarting);

        // ── URL / historique (y compris pushState des SPA) ───────────────
        let history_proxy = proxy.clone();
        core.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |_, _| {
                crate::crash::crumb("wv:HistoryChangedEventHandler");
                let _ = history_proxy.send_event(UserEvent::History { tab });
                Ok(())
            })),
            &mut token,
        )?;
        keep!(core, remove_HistoryChanged);
        let source_proxy = proxy.clone();
        core.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |_, _| {
                crate::crash::crumb("wv:SourceChangedEventHandler");
                let _ = source_proxy.send_event(UserEvent::History { tab });
                Ok(())
            })),
            &mut token,
        )?;
        keep!(core, remove_SourceChanged);

        // ── Plein écran HTML (vidéo) : le chrome de Nyx se retire ────────
        let fs_proxy = proxy.clone();
        core.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
                crate::crash::crumb("wv:ContainsFullScreenElementChangedEventHandler");
                let Some(sender) = sender else { return Ok(()) };
                let mut on = BOOL::default();
                sender.ContainsFullScreenElement(&mut on)?;
                let event = crate::app::bouclier::Event::Fullscreen { tab, on: on.as_bool() };
                let _ = fs_proxy.send_event(UserEvent::Guard(event));
                Ok(())
            })),
            &mut token,
        )?;
        keep!(core, remove_ContainsFullScreenElementChanged);

        // ── NyxGuard : navigations décidées par la page ──────────────────
        // Après le gestionnaire de wry (politique interne) : une navigation
        // déjà refusée n'est pas réexaminée. Annulée sur place : la page
        // (et sa vidéo) reste, l'historique ne bouge pas.
        let nav_shared = shared.clone();
        let nav_proxy = proxy.clone();
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |sender, args| {
                crate::crash::crumb("wv:NavigationStartingEventHandler");
                let Some(args) = args else { return Ok(()) };
                let mut cancel = BOOL::default();
                args.Cancel(&mut cancel)?;
                if cancel.as_bool() {
                    return Ok(());
                }
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                let (mut user, mut id) = (BOOL::default(), 0u64);
                args.IsUserInitiated(&mut user)?;
                args.NavigationId(&mut id)?;
                let kind = args.cast::<ICoreWebView2NavigationStartingEventArgs3>().ok().and_then(|a| {
                    let mut k = COREWEBVIEW2_NAVIGATION_KIND::default();
                    a.NavigationKind(&mut k).ok().map(|()| k)
                });
                let kind = match kind {
                    Some(COREWEBVIEW2_NAVIGATION_KIND_RELOAD) => NavKind::Reload,
                    Some(COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD) => NavKind::BackOrForward,
                    _ => NavKind::NewDocument,
                };
                let from = nav_shared.current.borrow().clone();
                // Page « hors ligne » : Actualiser / Réessayer = nouvel essai
                // de l'adresse en échec ; Retour saute l'entrée en échec.
                if let Some(take) = crate::hors_ligne::intercept(&uri, &from, kind) {
                    let wanted = matches!(take, Intercept::Back(_)) && nav_shared.offline_retry.replace(false);
                    if !wanted {
                        args.SetCancel(true)?;
                        *nav_shared.pending_main.borrow_mut() = from;
                        if let Some(core) = sender {
                            offline_history(core, nav_shared.clone(), take);
                        }
                        return Ok(());
                    }
                }
                let nav = MainNav { url: &uri, from: &from, gesture: user.as_bool(), id, kind };
                let verdict = nav_shared.guard.borrow_mut().navigation(nav, Instant::now());
                if verdict == NavVerdict::Allow {
                    // Économie de données : décidée pour ce document.
                    let saving = guard::datasaver_enabled() && !crate::nav::is_internal(&uri);
                    nav_shared.datasaver.borrow_mut().new_page(saving);
                    if let Some(core) = sender {
                        prime(&core, &nav_shared, &uri);
                        // (v0.15.3) Plus de réenregistrement du script « sites
                        // assombris » dans NavigationStarting : suspect du
                        // plantage WebView2 ; appliqué après chargement.
                        // Même règle pour l'économie de données : script posé
                        // à la création de l'onglet et quand le réglage change
                        // (`set_datasaver`), jamais ici.
                    }
                    return Ok(());
                }
                args.SetCancel(true)?;
                // wry l'avait notée comme document principal en cours.
                *nav_shared.pending_main.borrow_mut() = from;
                let event = match verdict {
                    NavVerdict::Alert(kind) => Some(UserEvent::Malware { tab, url: uri, kind }),
                    NavVerdict::Forbidden(kind) => Some(UserEvent::Forbidden { tab, url: uri, kind }),
                    NavVerdict::Replace(url) => Some(UserEvent::Replace { tab, url }),
                    NavVerdict::Allow | NavVerdict::Blocked => None,
                };
                if let Some(event) = event {
                    let _ = nav_proxy.send_event(event);
                }
                Ok(())
            })),
            &mut token,
        )?;
        keep!(core, remove_NavigationStarting);

        // ── HTTPS d'abord : échec de la tentative https ──────────────────
        let done_shared = shared.clone();
        let done_proxy = proxy.clone();
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                crate::crash::crumb("wv:NavigationCompletedEventHandler");
                let Some(args) = args else { return Ok(()) };
                let (mut ok, mut id) = (BOOL::default(), 0u64);
                args.IsSuccess(&mut ok)?;
                args.NavigationId(&mut id)?;
                let cert = done_shared.cert_error.replace(0);
                if ok.as_bool() {
                    done_shared.guard.borrow_mut().nav_done(id);
                    return Ok(());
                }
                let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                args.WebErrorStatus(&mut status)?;
                // Certificat refusé par Nyx (`ServerCertificateErrorDetected`) :
                // son vrai code, même si WebView2 termine en « annulée ».
                let status = if cert != 0 && matches!(status.0, 0 | 14) { cert } else { status.0 };
                let mut http = 0i32;
                if let Ok(args2) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                    let _ = args2.HttpStatusCode(&mut http);
                }
                // Navigation devenue téléchargement dans un onglet resté
                // vide (lien ouvert dans un nouvel onglet) : onglet refermé.
                if status == 9 && matches!(done_shared.current.borrow().as_str(), "" | "about:blank") {
                    let _ = done_proxy.send_event(UserEvent::DownloadOnlyTab { tab });
                    return Ok(());
                }
                if crate::hors_ligne::keeps_previous(status, http) {
                    return Ok(());
                }
                let page = done_shared.guard.borrow_mut().https_failed(id, status);
                // Sinon : page d'échec de Nyx (pages d'Edge coupées).
                let page = page.or_else(|| {
                    let page = crate::hors_ligne::page_url(status, &done_shared.pending_main.borrow())?;
                    done_shared.guard.borrow_mut().app_load(&page);
                    Some(page)
                });
                if let Some(url) = page {
                    let _ = done_proxy.send_event(UserEvent::Replace { tab, url });
                }
                Ok(())
            })),
            &mut token,
        )?;
        keep!(core, remove_NavigationCompleted);

        // ── Certificat refusé : annulé avant tout écran d'Edge ───────────
        // Jamais de « Continuer quand même » : la requête est annulée, la
        // navigation principale finit sur la page Nyx « connexion pas sûre »
        // (`hors_ligne`). Runtime trop ancien : rien (page d'Edge).
        if let Ok(core14) = core.cast::<ICoreWebView2_14>() {
            let cert_shared = shared.clone();
            core14.add_ServerCertificateErrorDetected(
                &ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, args| {
                    crate::crash::crumb("wv:ServerCertificateErrorDetectedEventHandler");
                    let Some(args) = args else { return Ok(()) };
                    args.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL)?;
                    let mut uri = PWSTR::null();
                    args.RequestUri(&mut uri)?;
                    let uri = take_pwstr(uri);
                    let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                    args.ErrorStatus(&mut status)?;
                    let host = nyx_core::url::host_of(&uri);
                    let main = host.is_some() && host == nyx_core::url::host_of(&cert_shared.pending_main.borrow());
                    if main {
                        cert_shared.cert_error.set(if (1..=5).contains(&status.0) { status.0 } else { 5 });
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            keep!(core14, remove_ServerCertificateErrorDetected);
        }

        // ── Clic droit : menu de Nyx, jamais celui d'Edge ────────────────
        // Menu par défaut marqué « traité » et retenu (report) le temps que
        // la personne choisisse dans le menu de Nyx (`ctxmenu`) ; la
        // commande d'édition choisie est rendue au moteur par son
        // identifiant. Runtime sans cet événement : menu d'Edge coupé.
        match core.cast::<ICoreWebView2_11>() {
            Ok(core11) => {
                let ctx_shared = shared.clone();
                let ctx_proxy = proxy.clone();
                core11.add_ContextMenuRequested(
                    &ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
                        crate::crash::crumb("wv:ContextMenuRequestedEventHandler");
                        let Some(args) = args else { return Ok(()) };
                        args.SetHandled(true)?;
                        let t = args.ContextMenuTarget()?;
                        let mut kind = COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND::default();
                        t.Kind(&mut kind)?;
                        let mut editable = BOOL::default();
                        t.IsEditable(&mut editable)?;
                        let target = crate::ctxmenu::Target {
                            link: crate::ctxmenu::web_link(&read_opt(|b| t.HasLinkUri(b), |s| t.LinkUri(s))),
                            image: kind == COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_IMAGE,
                            selection: read_opt(|b| t.HasSelection(b), |s| t.SelectionText(s)),
                            editable: editable.as_bool(),
                        };
                        let list = args.MenuItems()?;
                        let mut count = 0u32;
                        list.Count(&mut count)?;
                        let (mut items, mut engine) = (Vec::new(), Vec::new());
                        for i in 0..count.min(64) {
                            let item = list.GetValueAtIndex(i)?;
                            let (mut name, mut id, mut on) = (PWSTR::null(), 0i32, BOOL::default());
                            item.Name(&mut name)?;
                            item.CommandId(&mut id)?;
                            item.IsEnabled(&mut on)?;
                            let name = take_pwstr(name);
                            engine.push((name.clone(), on.as_bool()));
                            items.push((name, id));
                        }
                        let mut at = windows::Win32::Foundation::POINT::default();
                        args.Location(&mut at)?;
                        let reply = CtxReply { args: args.clone(), deferral: Some(args.GetDeferral()?), items };
                        // Un clic droit précédent sans réponse : fermé (rien).
                        let previous = ctx_shared.ctx.replace(Some(reply));
                        drop(previous);
                        let event = UserEvent::ContextMenu { tab, x: at.x, y: at.y, target, engine };
                        let _ = ctx_proxy.send_event(event);
                        Ok(())
                    })),
                    &mut token,
                )?;
                keep!(core11, remove_ContextMenuRequested);
            }
            Err(_) => {
                let _ = core.Settings().and_then(|s| s.SetAreDefaultContextMenusEnabled(false));
            }
        }

        // ── Autorisations : question de Nyx, jamais la bulle d'Edge ──────
        // Après le gestionnaire de wry (`content::permission` : refus sans
        // question) ; seules les demandes laissées « par défaut » et listées
        // par `demandes::ask_of` sont retenues (report), jamais écrites dans
        // le profil WebView2 (`SavesInProfile = false`).
        let perm_shared = shared.clone();
        let perm_proxy = proxy.clone();
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                crate::crash::crumb("wv:PermissionRequestedEventHandler");
                let Some(args) = args else { return Ok(()) };
                let mut state = COREWEBVIEW2_PERMISSION_STATE::default();
                args.State(&mut state)?;
                let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                args.PermissionKind(&mut kind)?;
                if state != COREWEBVIEW2_PERMISSION_STATE_DEFAULT || crate::demandes::ask_of(kind.0).is_none() {
                    return Ok(());
                }
                if let Ok(args3) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                    let _ = args3.SetSavesInProfile(false);
                }
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                let reply = PermReply { args: args.clone(), deferral: Some(args.GetDeferral()?) };
                // Une demande précédente sans réponse : refusée.
                let previous = perm_shared.perm.replace(Some(reply));
                drop(previous);
                let _ = perm_proxy.send_event(UserEvent::Permission { tab, uri, kind: kind.0 });
                Ok(())
            })),
            &mut token,
        )?;
        keep!(core, remove_PermissionRequested);

        // ── Identifiant demandé par le site : question de Nyx ────────────
        if let Ok(core10) = core.cast::<ICoreWebView2_10>() {
            let auth_shared = shared.clone();
            let auth_proxy = proxy.clone();
            core10.add_BasicAuthenticationRequested(
                &BasicAuthenticationRequestedEventHandler::create(Box::new(move |_, args| {
                    crate::crash::crumb("wv:BasicAuthenticationRequestedEventHandler");
                    let Some(args) = args else { return Ok(()) };
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let uri = take_pwstr(uri);
                    let reply = AuthReply { args: args.clone(), deferral: Some(args.GetDeferral()?) };
                    let previous = auth_shared.auth.replace(Some(reply));
                    drop(previous);
                    let _ = auth_proxy.send_event(UserEvent::Login { tab, uri });
                    Ok(())
                })),
                &mut token,
            )?;
            keep!(core10, remove_BasicAuthenticationRequested);
        }

        // ── Application externe : refusée, petite info de Nyx ────────────
        // (jamais la boîte « Ouvrir cette application ? » d'Edge ; même
        // règle que pour la page elle-même, `nyx_core::security`).
        if let Ok(core18) = core.cast::<ICoreWebView2_18>() {
            let ext_proxy = proxy.clone();
            core18.add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(move |_, args| {
                    crate::crash::crumb("wv:LaunchingExternalUriSchemeEventHandler");
                    let Some(args) = args else { return Ok(()) };
                    args.SetCancel(true)?;
                    let mut origin = PWSTR::null();
                    args.InitiatingOrigin(&mut origin)?;
                    let text = crate::demandes::external_text(&take_pwstr(origin));
                    let _ = ext_proxy.send_event(UserEvent::SiteNotice { tab, title: String::new(), text });
                    Ok(())
                })),
                &mut token,
            )?;
            keep!(core18, remove_LaunchingExternalUriScheme);
        }

        // ── Notifications d'un site autorisé : petite info de Nyx ────────
        if let Ok(core24) = core.cast::<ICoreWebView2_24>() {
            let note_proxy = proxy.clone();
            core24.add_NotificationReceived(
                &NotificationReceivedEventHandler::create(Box::new(move |_, args| {
                    crate::crash::crumb("wv:NotificationReceivedEventHandler");
                    let Some(args) = args else { return Ok(()) };
                    args.SetHandled(true)?;
                    let note = args.Notification()?;
                    let (mut origin, mut title, mut body) = (PWSTR::null(), PWSTR::null(), PWSTR::null());
                    args.SenderOrigin(&mut origin)?;
                    note.Title(&mut title)?;
                    note.Body(&mut body)?;
                    let (title, text) =
                        crate::demandes::notification(&take_pwstr(origin), &take_pwstr(title), &take_pwstr(body));
                    let _ = note.ReportShown();
                    let _ = note_proxy.send_event(UserEvent::SiteNotice { tab, title, text });
                    Ok(())
                })),
                &mut token,
            )?;
            keep!(core24, remove_NotificationReceived);
        }

        // ── NyxGuard : nouvelles fenêtres ────────────────────────────────
        // wry refuse toujours la fenêtre native ; la décision (onglet ou
        // rien) se prend ici, où WebView2 dit si un geste l'a demandée.
        let popup_shared = shared.clone();
        let popup_proxy = proxy.clone();
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                crate::crash::crumb("wv:NewWindowRequestedEventHandler");
                let Some(args) = args else { return Ok(()) };
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                let mut user = BOOL::default();
                args.IsUserInitiated(&mut user)?;
                args.SetHandled(true)?;
                let opener = popup_shared.current.borrow().clone();
                let open =
                    popup_shared.guard.borrow_mut().popup(&uri, &opener, user.as_bool(), adblock::guard(), Instant::now());
                if let Some(url) = open {
                    let _ = popup_proxy.send_event(UserEvent::OpenTab { url, from: tab });
                }
                Ok(())
            })),
            &mut token,
        )?;
        keep!(core, remove_NewWindowRequested);

        // ── NyxGuard : canal du script de page, cadre principal ──────────
        let msg_shared = shared.clone();
        let msg_secrets = secrets.clone();
        let msg_proxy = proxy.clone();
        core.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
                crate::crash::crumb("wv:WebMessageReceivedEventHandler");
                let (Some(sender), Some(args)) = (sender, args) else { return Ok(()) };
                let Some((source, raw)) = message_of(&args) else { return Ok(()) };
                let page = msg_shared.current.borrow().clone();
                let reply = match datasaver_reply(&msg_shared, &msg_secrets, &source, &raw) {
                    Some(reply) => reply,
                    None => msg_shared.guard.borrow_mut().message(&msg_secrets, &source, &page, true, &raw, Instant::now()),
                };
                if let Some(reply) = reply {
                    sender.PostWebMessageAsString(&HSTRING::from(reply))?;
                }
                notify_count(&msg_shared, &msg_proxy, tab);
                Ok(())
            })),
            &mut token,
        )?;
        keep!(core, remove_WebMessageReceived);

        // ── NyxGuard : canal des iframes ─────────────────────────────────
        let ctx = Rc::new(FrameCtx {
            shared: shared.clone(),
            secrets: secrets.clone(),
            live: RefCell::new(Vec::new()),
            dead: RefCell::new(Vec::new()),
        });
        hooks.frames = Some(ctx.clone());
        core4.add_FrameCreated(
            &FrameCreatedEventHandler::create(Box::new(move |_, args| {
                crate::crash::crumb("wv:FrameCreatedEventHandler");
                if let Some(args) = args {
                    let _ = wire_frame(args.Frame()?, &ctx);
                }
                Ok(())
            })),
            &mut token,
        )?;
        keep!(core4, remove_FrameCreated);

        // ── NyxGuard : dialogues JS ──────────────────────────────────────
        // Dialogues natifs coupés : chacun passe par `dialog_allowed`, puis
        // par la barre du chrome (report WebView2) ; tu sinon (alerte
        // acquittée, confirmation / saisie annulées, départ accepté).
        // Runtime qui refuse le réglage : dialogues natifs, sans NyxGuard.
        if core.Settings().and_then(|s| s.SetAreDefaultScriptDialogsEnabled(false)).is_ok() {
            let dlg_shared = shared.clone();
            let dlg_proxy = proxy.clone();
            core.add_ScriptDialogOpening(
                &ScriptDialogOpeningEventHandler::create(Box::new(move |_, args| {
                    crate::crash::crumb("wv:ScriptDialogOpeningEventHandler");
                    let Some(args) = args else { return Ok(()) };
                    let mut raw_kind = COREWEBVIEW2_SCRIPT_DIALOG_KIND::default();
                    args.Kind(&mut raw_kind)?;
                    let Some(kind) = dialog_kind(raw_kind) else { return Ok(()) };
                    let (mut uri, mut message, mut default) = (PWSTR::null(), PWSTR::null(), PWSTR::null());
                    args.Uri(&mut uri)?;
                    args.Message(&mut message)?;
                    args.DefaultText(&mut default)?;
                    let (uri, message, default) = (take_pwstr(uri), take_pwstr(message), take_pwstr(default));
                    let page = dlg_shared.current.borrow().clone();
                    let shown = dlg_shared.guard.borrow_mut().dialog(kind, &uri, &page, Instant::now());
                    if !shown {
                        if kind.muted_accepts() {
                            args.Accept()?;
                        }
                        return Ok(());
                    }
                    let reply = DialogReply { args: args.clone(), deferral: Some(args.GetDeferral()?) };
                    // Un dialogue précédent sans réponse est fermé (annulé).
                    let previous = dlg_shared.dialog.replace(Some(reply));
                    drop(previous);
                    let event = UserEvent::Dialog { tab, kind, frame: uri, message: clip(message), default: clip(default) };
                    let _ = dlg_proxy.send_event(event);
                    Ok(())
                })),
                &mut token,
            )?;
            keep!(core, remove_ScriptDialogOpening);
        }
    }
    // Suspendu (v0.15.3) : suspect du plantage WebView2 0x80000003 sur PC.
    // Les raccourcis de l'accueil gardent leur lettre en attendant.
    let _ = install_favicon_hook;
    // Recherche dans la page : barre de Nyx (jamais celle d'Edge).
    install_find_hooks(&core, tab, &proxy, hooks);
    hooks.removers.push(install_shortcuts(view, proxy)?);
    Ok(())
}

/// Raccourcis de l'accueil : favicon de la page changée (`FaviconChanged`,
/// runtime récent ; sinon rien, les raccourcis gardent leur lettre).
fn install_favicon_hook(view: &WebView, tab: TabId, proxy: EventLoopProxy<UserEvent>, hooks: &mut Hooks) {
    let Ok(core15) = view.webview().cast::<ICoreWebView2_15>() else { return };
    let mut token = 0i64;
    let handler = FaviconChangedEventHandler::create(Box::new(move |_, _| {
        crate::crash::crumb("wv:FaviconChangedEventHandler");
        let event = crate::app::contenu::Event::FaviconChanged { tab };
        let _ = proxy.send_event(UserEvent::Contenu(event));
        Ok(())
    }));
    // SAFETY : WebView vivante (wry) ; gestionnaire sur le thread UI, retiré
    // par `hooks` (fermeture de l'onglet) avant la destruction de la WebView.
    if unsafe { core15.add_FaviconChanged(&handler, &mut token) }.is_ok() {
        hooks.removers.push(Box::new(move || {
            // SAFETY : interface gardée vivante par la fermeture ; jeton de l'ajout.
            let _ = unsafe { core15.remove_FaviconChanged(token) };
        }));
    }
}

/// Favicon courante de l'onglet en PNG (au plus `max` octets), rendue à
/// `done` sur le thread UI. Rien si le runtime est trop ancien, si la page
/// n'a pas d'icône ou si elle est trop lourde. L'icône est celle que
/// WebView2 a déjà chargée pour la page : aucune requête vers un tiers.
pub fn favicon_png(view: &WebView, max: usize, done: impl FnOnce(Vec<u8>) + 'static) {
    crate::crash::crumb("wv:favicon_png");
    let Ok(core15) = view.webview().cast::<ICoreWebView2_15>() else { return };
    let handler = GetFaviconCompletedHandler::create(Box::new(move |result, stream| {
        crate::crash::crumb("wv:GetFaviconCompletedHandler");
        // Une panique ici traverserait COM et fermerait Nyx d'un coup.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            if result.is_ok() {
                if let Some(bytes) = stream.and_then(|s| read_stream_bounded(&s, max)) {
                    done(bytes);
                }
            }
        }));
        Ok(())
    }));
    // SAFETY : WebView vivante (wry) ; le gestionnaire (une fois, thread UI)
    // ne tient que `done`, libéré après l'appel.
    let _ = unsafe { core15.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &handler) };
}

/// Lit tout `stream`, `None` au-delà de `max` octets ou en cas d'erreur.
fn read_stream_bounded(stream: &IStream, max: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let mut read = 0u32;
        // SAFETY : `buf` est un tampon valide de `buf.len()` octets, `read`
        // reçoit le nombre d'octets écrits ; flux vivant pendant l'appel.
        let hr = unsafe { stream.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut read)) };
        if hr.is_err() {
            return None;
        }
        let n = (read as usize).min(buf.len());
        if n == 0 {
            return Some(out);
        }
        out.extend_from_slice(&buf[..n]);
        if out.len() > max {
            return None;
        }
    }
}

/// Type adblock d'une requête. Un document qui n'est pas la navigation
/// principale en cours est une (i)frame : `subdocument`, donc filtrable.
fn resource_type(context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT, uri: &str, pending_main: &str) -> &'static str {
    match context {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => adblock::document_type(uri, pending_main),
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => {
            "xmlhttprequest"
        }
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        _ => "other",
    }
}

/// Rien d'Edge dans un onglet (réglages `ICoreWebView2Settings*`) :
/// • pages d'erreur intégrées coupées (« Hmmm… », « connexion pas privée »,
///   page triste) : pages de Nyx à la place (`hors_ligne`) ;
/// • barre d'état coupée (adresse du lien survolé en bas à gauche) ;
/// • bulles d'Edge « Enregistrer le mot de passe » et saisie automatique
///   coupées : coffre et capture de Nyx, saisie des adresses de Nyx.
///
/// Best effort : un runtime trop ancien garde ses réglages par défaut.
fn set_nyx_only(core: &ICoreWebView2) {
    crate::crash::crumb("wv:set_nyx_only");
    // SAFETY : interface vivante (wry), réglages lus et posés sur le thread UI.
    unsafe {
        let Ok(settings) = core.Settings() else { return };
        let _ = settings.SetIsBuiltInErrorPageEnabled(false);
        let _ = settings.SetIsStatusBarEnabled(false);
        if let Ok(s4) = settings.cast::<ICoreWebView2Settings4>() {
            let _ = s4.SetIsPasswordAutosaveEnabled(false);
            let _ = s4.SetIsGeneralAutofillEnabled(false);
        }
    }
}

/// Prévention du pistage WebView2 au niveau `Strict` (profil partagé).
/// Best effort : un runtime trop ancien ignore simplement le réglage.
fn set_strict_tracking_prevention(core: &ICoreWebView2) {
    let _ = unsafe {
        core.cast::<ICoreWebView2_13>()
            .and_then(|c| c.Profile())
            .and_then(|p| p.cast::<ICoreWebView2Profile3>())
            .and_then(|p| p.SetPreferredTrackingPreventionLevel(COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT))
    };
}

/// Raccourcis globaux (chrome et contenu) → `UserEvent::Shortcut`. Rend
/// le retrait du gestionnaire (onglet fermé ; le chrome vit jusqu'au bout).
pub fn install_shortcuts(view: &WebView, proxy: EventLoopProxy<UserEvent>) -> windows::core::Result<Remover> {
    crate::crash::crumb("wv:install_shortcuts");
    let controller = view.controller();
    let mut token = 0i64;
    // SAFETY : contrôleur vivant (wry) ; gestionnaire sur le thread UI.
    unsafe {
        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                crate::crash::crumb("wv:AcceleratorKeyPressedEventHandler");
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                args.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                    return Ok(());
                }
                let mut vk = 0u32;
                args.VirtualKey(&mut vk)?;
                let ctrl = GetKeyState(i32::from(VK_CONTROL.0)) < 0;
                let shift = GetKeyState(i32::from(VK_SHIFT.0)) < 0;
                if let Some(shortcut) = keys::shortcut(vk, ctrl, shift) {
                    // Échap reste à la page (et au plein écran de WebView2).
                    if shortcut.handled() {
                        args.SetHandled(true)?;
                    }
                    let _ = proxy.send_event(UserEvent::Shortcut(shortcut));
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(Box::new(move || {
        // SAFETY : contrôleur gardé vivant par la fermeture ; jeton de l'ajout.
        let _ = unsafe { controller.remove_AcceleratorKeyPressed(token) };
    }))
}

/// `(peut reculer, peut avancer)`.
pub fn history_state(view: &WebView) -> (bool, bool) {
    crate::crash::crumb("wv:history_state");
    let core = view.webview();
    let (mut back, mut forward) = (BOOL::default(), BOOL::default());
    unsafe {
        let _ = core.CanGoBack(&mut back);
        let _ = core.CanGoForward(&mut forward);
    }
    (back.as_bool(), forward.as_bool())
}

/// Titre courant du document principal (historique à la fin du chargement).
pub fn document_title(view: &WebView) -> String {
    crate::crash::crumb("wv:document_title");
    let mut title = PWSTR::null();
    match unsafe { view.webview().DocumentTitle(&mut title) } {
        Ok(()) => take_pwstr(title),
        Err(_) => String::new(),
    }
}

pub fn go_back(view: &WebView) {
    crate::crash::crumb("wv:go_back");
    let _ = unsafe { view.webview().GoBack() };
}

/// Page « hors ligne » : Réessayer (`retry`) ou Retour, décidés sur
/// l'historique réel de l'onglet (`hors_ligne::retry_step` / `back_step`).
/// Protocole DevTools, deux méthodes de lecture / navigation dans
/// l'historique seulement (`Page.getNavigationHistory`,
/// `Page.navigateToHistoryEntry`) : aucune évaluation de script.
fn offline_history(core: ICoreWebView2, shared: Rc<TabShared>, take: Intercept) {
    use crate::hors_ligne::{back_step, retry_step, Step};
    crate::crash::crumb("wv:offline_history");
    let (retry, target) = match take {
        Intercept::Retry(t) => (true, t),
        Intercept::Back(t) => (false, t),
    };
    let webview = core.clone();
    // Gestionnaire à usage unique : il garde l'interface le temps de la
    // réponse, rien de plus (aucun état de l'app, aucun cycle).
    let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, json| {
        crate::crash::crumb("wv:offline_history(done)");
        let json = if result.is_ok() { json } else { String::new() };
        let step = if retry { retry_step(&json, &target) } else { back_step(&json, &target) };
        match step {
            Step::Entry(id) => {
                shared.offline_retry.set(retry);
                let params = HSTRING::from(format!("{{\"entryId\":{id}}}"));
                let ignore = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
                // SAFETY : interface vivante (gardée par la fermeture), thread UI.
                unsafe { webview.CallDevToolsProtocolMethod(w!("Page.navigateToHistoryEntry"), &params, &ignore) }?;
            }
            Step::Load(url) => {
                // Historique inattendu : nouveau chargement de l'adresse,
                // avec les vérifications NyxGuard d'une adresse tapée.
                let load = shared.guard.borrow_mut().user_load(&url);
                // SAFETY : comme ci-dessus.
                unsafe { webview.Navigate(&HSTRING::from(load)) }?;
            }
            Step::Stay => {}
        }
        Ok(())
    }));
    // SAFETY : interface reçue de l'événement en cours, thread UI.
    let _ = unsafe { core.CallDevToolsProtocolMethod(w!("Page.getNavigationHistory"), w!("{}"), &done) };
}

pub fn go_forward(view: &WebView) {
    crate::crash::crumb("wv:go_forward");
    let _ = unsafe { view.webview().GoForward() };
}

pub fn stop(view: &WebView) {
    crate::crash::crumb("wv:stop");
    let _ = unsafe { view.webview().Stop() };
}

// ── Recherche dans la page : barre de Nyx (`app::recherche`) ────────────

/// Recherche dans la page possible (API `Find`, runtime récent) ?
pub fn find_supported(view: &WebView) -> bool {
    view.webview().cast::<ICoreWebView2_28>().is_ok()
}

/// Lance (ou relance) la recherche de `term`, sans la barre d'Edge
/// (`SuppressDefaultFindDialog`), toutes les occurrences surlignées.
/// Le nombre de résultats revient par `UserEvent::FindCount`.
pub fn find_start(view: &WebView, term: &str) {
    crate::crash::crumb("wv:find_start");
    // SAFETY : WebView et environnement vivants (wry), interfaces obtenues
    // par `cast` vérifié ; gestionnaire de fin à usage unique, sans état ;
    // thread UI.
    let _ = unsafe {
        view.webview().cast::<ICoreWebView2_28>().and_then(|core| {
            let options = view.environment().cast::<ICoreWebView2Environment15>()?.CreateFindOptions()?;
            options.SetFindTerm(&HSTRING::from(term))?;
            options.SetSuppressDefaultFindDialog(true)?;
            options.SetShouldHighlightAllMatches(true)?;
            options.SetIsCaseSensitive(false)?;
            let done = webview2_com::FindStartCompletedHandler::create(Box::new(|_| Ok(())));
            core.Find()?.Start(&options, &done)
        })
    };
}

/// Résultat suivant (`forward`) ou précédent.
pub fn find_step(view: &WebView, forward: bool) {
    crate::crash::crumb("wv:find_step");
    // SAFETY : comme `find_start`.
    let _ = unsafe {
        view.webview().cast::<ICoreWebView2_28>().and_then(|core| {
            let find = core.Find()?;
            if forward { find.FindNext() } else { find.FindPrevious() }
        })
    };
}

/// Fin de la recherche (surlignage retiré).
pub fn find_stop(view: &WebView) {
    crate::crash::crumb("wv:find_stop");
    // SAFETY : comme `find_start`.
    let _ = unsafe { view.webview().cast::<ICoreWebView2_28>().and_then(|core| core.Find()?.Stop()) };
}

/// Nombre de résultats et résultat actif de la recherche → barre de Nyx.
fn install_find_hooks(core: &ICoreWebView2, tab: TabId, proxy: &EventLoopProxy<UserEvent>, hooks: &mut Hooks) {
    // SAFETY : WebView vivante (wry), `cast` vérifié ; gestionnaires sur le
    // thread UI, retirés par `hooks` (interface gardée par la fermeture).
    unsafe {
        let Ok(find) = core.cast::<ICoreWebView2_28>().and_then(|c| c.Find()) else { return };
        let read = |f: &ICoreWebView2Find| {
            let (mut active, mut count) = (0i32, 0i32);
            let _ = f.ActiveMatchIndex(&mut active);
            let _ = f.MatchCount(&mut count);
            (active, count)
        };
        let (count_proxy, active_proxy) = (proxy.clone(), proxy.clone());
        let mut token = 0i64;
        let on_count = FindMatchCountChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(f) = sender {
                let (active, count) = read(&f);
                let _ = count_proxy.send_event(UserEvent::FindCount { tab, active, count });
            }
            Ok(())
        }));
        if find.add_MatchCountChanged(&on_count, &mut token).is_ok() {
            let (obj, t) = (find.clone(), token);
            hooks.removers.push(Box::new(move || {
                let _ = obj.remove_MatchCountChanged(t);
            }));
        }
        let on_active = FindActiveMatchIndexChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(f) = sender {
                let (active, count) = read(&f);
                let _ = active_proxy.send_event(UserEvent::FindCount { tab, active, count });
            }
            Ok(())
        }));
        if find.add_ActiveMatchIndexChanged(&on_active, &mut token).is_ok() {
            let (obj, t) = (find.clone(), token);
            hooks.removers.push(Box::new(move || {
                let _ = obj.remove_ActiveMatchIndexChanged(t);
            }));
        }
    }
}

// ── Téléchargements de Nyx (`telechargements`) ─────────────────────────

thread_local! {
    /// Téléchargements en cours (identifiant Nyx, opération WebView2) :
    /// « Annuler » de la page. Retirés à leur fin.
    static DOWNLOADS: RefCell<Vec<(u32, ICoreWebView2DownloadOperation)>> = const { RefCell::new(Vec::new()) };
    static NEXT_DOWNLOAD: Cell<u32> = const { Cell::new(0) };
}

/// Progression postée au plus toutes les… (la page se relit chaque seconde).
const DOWNLOAD_TICK: std::time::Duration = std::time::Duration::from_millis(400);

/// État courant d'une opération de téléchargement.
fn download_state(op: &ICoreWebView2DownloadOperation) -> windows::core::Result<crate::telechargements::State> {
    let (mut state, mut reason) = (COREWEBVIEW2_DOWNLOAD_STATE::default(), COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default());
    let (mut received, mut total) = (0i64, 0i64);
    // SAFETY : opération vivante (reçue de l'événement), thread UI.
    unsafe {
        op.State(&mut state)?;
        op.InterruptReason(&mut reason)?;
        op.BytesReceived(&mut received)?;
        op.TotalBytesToReceive(&mut total)?;
    }
    Ok(crate::telechargements::state_of(state.0, reason.0, received, total))
}

/// Suit un téléchargement accepté : il entre dans la page des
/// téléchargements de Nyx (`UserEvent::DownloadStarted`), puis chaque
/// changement d'état et la progression (bornée à [`DOWNLOAD_TICK`]) y
/// sont postés. Les gestionnaires ne tiennent que l'émetteur et
/// l'identifiant (aucun cycle) ; ils meurent avec l'opération.
fn track_download(op: ICoreWebView2DownloadOperation, name: String, file: &Path, proxy: EventLoopProxy<UserEvent>) {
    crate::crash::crumb("wv:track_download");
    let id = NEXT_DOWNLOAD.with(|n| {
        let id = n.get().wrapping_add(1).max(1);
        n.set(id);
        id
    });
    let _ = proxy.send_event(UserEvent::DownloadStarted { id, name, path: file.display().to_string() });
    let state_proxy = proxy.clone();
    let on_state = StateChangedEventHandler::create(Box::new(move |sender, _| {
        crate::crash::crumb("wv:DownloadStateChanged");
        let Some(op) = sender else { return Ok(()) };
        let state = download_state(&op)?;
        if !state.running() {
            DOWNLOADS.with(|d| d.borrow_mut().retain(|(i, _)| *i != id));
        }
        let _ = state_proxy.send_event(UserEvent::DownloadState { id, state });
        Ok(())
    }));
    let last = Cell::new(Instant::now());
    let on_bytes = BytesReceivedChangedEventHandler::create(Box::new(move |sender, _| {
        let Some(op) = sender else { return Ok(()) };
        if last.get().elapsed() < DOWNLOAD_TICK {
            return Ok(());
        }
        last.set(Instant::now());
        let state = download_state(&op)?;
        let _ = proxy.send_event(UserEvent::DownloadState { id, state });
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY : opération vivante (gardée dans DOWNLOADS), gestionnaires sur
    // le thread UI, libérés avec l'opération.
    unsafe {
        let _ = op.add_StateChanged(&on_state, &mut token);
        let _ = op.add_BytesReceivedChanged(&on_bytes, &mut token);
    }
    DOWNLOADS.with(|d| d.borrow_mut().push((id, op)));
}

/// « Annuler » de la page des téléchargements (rien s'il est déjà fini).
pub fn cancel_download(id: u32) {
    crate::crash::crumb("wv:cancel_download");
    let op = DOWNLOADS.with(|d| d.borrow().iter().find(|(i, _)| *i == id).map(|(_, op)| op.clone()));
    if let Some(op) = op {
        // SAFETY : opération vivante (clone compté), thread UI ; aucun
        // emprunt de DOWNLOADS tenu pendant l'appel (son gestionnaire
        // d'état peut s'exécuter aussitôt).
        let _ = unsafe { op.Cancel() };
    }
}

/// Console en lecture seule : abonnement natif au protocole DevTools de
/// l'onglet (jamais de script injecté dans la page, aucune commande autre
/// que `*.enable`). Chaque événement est converti par `console::parse_event`
/// sur le thread UI, puis posté à la boucle principale.
pub fn install_console(
    view: &WebView,
    tab: TabId,
    proxy: EventLoopProxy<UserEvent>,
    hooks: &mut Hooks,
) -> windows::core::Result<()> {
    let core = view.webview();
    let mut token = 0i64;
    // SAFETY : WebView vivante (wry) ; récepteurs gardés par leurs retraits,
    // exécutés à la fermeture de l'onglet.
    unsafe {
        for event in console::EVENTS {
            let receiver = core.GetDevToolsProtocolEventReceiver(&HSTRING::from(event))?;
            let proxy = proxy.clone();
            receiver.add_DevToolsProtocolEventReceived(
                &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                    crate::crash::crumb("wv:DevToolsProtocolEventReceivedEventHandler");
                    let Some(args) = args else { return Ok(()) };
                    let mut json = PWSTR::null();
                    args.ParameterObjectAsJson(&mut json)?;
                    let json = take_pwstr(json);
                    let time = chrono::Local::now().format("%H:%M:%S").to_string();
                    if let Some(entry) = console::parse_event(event, &json, &time) {
                        let _ = proxy.send_event(UserEvent::Console { tab, entry });
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let t = token;
            // Retrait : récepteur gardé vivant par la fermeture.
            hooks.removers.push(Box::new(move || {
                let _ = receiver.remove_DevToolsProtocolEventReceived(t);
            }));
        }
        for method in console::ENABLE {
            core.CallDevToolsProtocolMethod(
                &HSTRING::from(method),
                w!("{}"),
                &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(()))),
            )?;
        }
    }
    Ok(())
}

/// Menu ⋮ : découpe la WebView du chrome aux rectangles donnés (pixels
/// physiques, relatifs au chrome) et la place devant les onglets ; `None`
/// retire la découpe. Le système devient propriétaire de la région passée
/// à `SetWindowRgn` (libérée par nous seulement en cas d'échec).
pub fn set_chrome_region(view: &WebView, rects: Option<&[(i32, i32, i32, i32)]>) {
    crate::crash::crumb("wv:set_chrome_region");
    let mut hwnd = HWND::default();
    if unsafe { view.controller().ParentWindow(&mut hwnd) }.is_err() || hwnd.is_invalid() {
        return;
    }
    unsafe {
        let Some(rects) = rects else {
            SetWindowRgn(hwnd, None, true);
            return;
        };
        let region = CreateRectRgn(0, 0, 0, 0);
        if region.is_invalid() {
            return;
        }
        for &(x, y, w, h) in rects {
            let part = CreateRectRgn(x, y, x + w, y + h);
            if !part.is_invalid() {
                CombineRgn(Some(region), Some(region), Some(part), RGN_OR);
                let _ = DeleteObject(part.into());
            }
        }
        if SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
            return;
        }
        let _ = SetWindowPos(hwnd, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

// ── Onglets : onglets privés, vignettes (`app::onglets`) ────────────────

/// Capture lue au plus (octets) : une capture PNG plein écran 4K tient
/// largement dessous ; au-delà, elle est ignorée.
const MAX_CAPTURE: u64 = 48 * 1024 * 1024;

/// L'onglet tourne-t-il VRAIMENT dans un profil InPrivate ? wry demande
/// `IsInPrivateModeEnabled` à la création, mais retombe sans rien dire sur
/// le contrôleur par défaut si le runtime ne connaît pas les options de
/// contrôleur : on relit donc le profil effectif. `false` en cas de doute.
pub fn is_in_private(view: &WebView) -> bool {
    crate::crash::crumb("wv:is_in_private");
    let mut private = BOOL::default();
    // SAFETY : WebView vivante (wry) ; interfaces obtenues par `cast`
    // vérifié, gardées vivantes le temps de l'appel ; thread UI.
    let read = unsafe {
        view.webview()
            .cast::<ICoreWebView2_13>()
            .and_then(|c| c.Profile())
            .and_then(|p| p.IsInPrivateModeEnabled(&mut private))
    };
    read.is_ok() && private.as_bool()
}

/// Vignette : capture PNG de ce que montre l'onglet (`CapturePreview`),
/// rendue à `done` sur le thread UI (`None` : échec). Le gestionnaire est
/// à usage unique (libéré par WebView2 après l'appel, aucun jeton à
/// retirer) et ne tient que le flux mémoire et `done` : rien ne retient la
/// WebView, fermer l'onglet pendant la capture ne fuit rien.
pub fn capture_preview(view: &WebView, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    crate::crash::crumb("wv:capture_preview");
    // Appelé une seule fois : par le gestionnaire, ou ici si l'appel échoue.
    type Done = Box<dyn FnOnce(Option<Vec<u8>>)>;
    let slot: Rc<RefCell<Option<Done>>> = Rc::new(RefCell::new(Some(Box::new(done))));
    let finish = |slot: &Rc<RefCell<Option<Done>>>, png: Option<Vec<u8>>| {
        let done = slot.borrow_mut().take();
        if let Some(done) = done {
            done(png);
        }
    };
    // SAFETY : flux mémoire COM possédé (`IStream` compté) ; WebView vivante
    // pendant l'appel ; le gestionnaire tourne sur le thread UI.
    unsafe {
        let Some(stream) = SHCreateMemStream(None) else { return finish(&slot, None) };
        let (reader, mine) = (stream.clone(), slot.clone());
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            crate::crash::crumb("wv:CapturePreviewCompletedHandler");
            // Une panique ici traverserait COM et fermerait Nyx d'un coup.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                finish(&mine, result.ok().and_then(|()| read_stream(&reader)));
            }));
            Ok(())
        }));
        if view.webview().CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &handler).is_err() {
            finish(&slot, None);
        }
    }
}

/// Contenu complet d'un flux mémoire (borné par [`MAX_CAPTURE`]).
fn read_stream(stream: &IStream) -> Option<Vec<u8>> {
    let mut end = 0u64;
    // SAFETY : flux possédé ; tampon de `len` octets écrit par `Read`
    // (au plus `len`, longueur réelle rendue dans `got`).
    unsafe {
        stream.Seek(0, STREAM_SEEK_END, Some(&mut end)).ok()?;
        if end == 0 || end > MAX_CAPTURE {
            return None;
        }
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let len = usize::try_from(end).ok()?;
        let mut buf = vec![0u8; len];
        let mut filled = 0usize;
        while filled < len {
            let mut got = 0u32;
            let want = u32::try_from(len - filled).unwrap_or(u32::MAX);
            let hr = stream.Read(buf[filled..].as_mut_ptr().cast(), want, Some(&mut got));
            if hr.is_err() || got == 0 {
                break;
            }
            filled += got as usize;
        }
        buf.truncate(filled);
        (!buf.is_empty()).then_some(buf)
    }
}

/// Moteur web WebView2 installé ? (consulté seulement quand Nyx n'a pas
/// pu démarrer, pour dire la vraie raison simplement).
pub fn runtime_available() -> bool {
    let mut version = PWSTR::null();
    // SAFETY : fonction du chargeur WebView2 ; chaîne sortie libérée par
    // `take_pwstr` (nulle si aucun moteur).
    let ok = unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) }.is_ok();
    let version = if version.is_null() { String::new() } else { take_pwstr(version) };
    ok && !version.is_empty()
}

/// Question Oui / Non de dernier recours (aucune fenêtre de Nyx possible).
pub fn ask_box(text: &str) -> bool {
    // SAFETY : appel Win32 synchrone, chaînes possédées le temps de l'appel.
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Nyx"), MB_YESNO | MB_ICONINFORMATION) == IDYES }
}

/// Journal des plantages natifs (exception non gérée : COM, WebView2…) :
/// code et adresse ajoutés à `path`, puis comportement normal de Windows.
pub fn install_native_crash_filter(path: std::path::PathBuf, version: &'static str) {
    let _ = CRASH_TARGET.set((path, version));
    // SAFETY : filtre de processus, fonction `extern "system"` statique.
    unsafe {
        SetUnhandledExceptionFilter(Some(native_crash_filter));
    }
}

static CRASH_TARGET: std::sync::OnceLock<(std::path::PathBuf, &'static str)> = std::sync::OnceLock::new();

unsafe extern "system" fn native_crash_filter(info: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY : pointeurs fournis par Windows pour la durée du filtre ;
    // lus seulement s'ils ne sont pas nuls. Aucun verrou pris ici.
    let (code, address) = unsafe {
        match info.as_ref().and_then(|p| p.ExceptionRecord.as_ref()) {
            Some(r) => (r.ExceptionCode.0 as u32, r.ExceptionAddress as usize),
            None => (0, 0),
        }
    };
    if let Some((path, version)) = CRASH_TARGET.get() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        // D'abord l'essentiel (code, adresse), puis les balises : si la
        // seconde écriture échoue, la première est déjà sur le disque.
        crate::crash::append(path, &crate::crash::native_head(version, now, code, address));
        // Pile native (module+décalage de chaque appel) : dit QUELLE
        // fonction de Nyx a mené à l'arrêt, même au fond de WebView2.
        // SAFETY : contexte fourni par Windows pour la durée du filtre.
        let stack = unsafe { info.as_ref().map(|p| native_stack(p.ContextRecord)).unwrap_or_default() };
        crate::crash::append(path, &stack);
        crate::crash::append(path, &crate::crash::trail());
        crate::crash::append(path, "\n");
    }
    // Journal de diagnostic : écriture directe (sans verrou ni fil).
    if let Some(journal) = crate::journal::get() {
        let text = format!("Exception native 0x{code:08X} ({}) à 0x{address:X}", crate::crash::code_name(code));
        journal.append_direct(nyx_core::journal::Level::Erreur, crate::journal::area::PLANTAGE, &text);
    }
    0 // EXCEPTION_CONTINUE_SEARCH : Windows termine le processus comme avant.
}

/// « module+0xDÉCALAGE » d'une adresse de code (module chargé du processus).
fn module_offset(pc: u64) -> String {
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::Diagnostics::Debug::RtlPcToFileHeader;
    use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
    let mut base = std::ptr::null_mut();
    // SAFETY : simple consultation de la table des modules chargés.
    unsafe { RtlPcToFileHeader(pc as *const core::ffi::c_void, &mut base) };
    if base.is_null() {
        return format!("0x{pc:X}");
    }
    let mut buf = [0u16; 260];
    // SAFETY : tampon local, longueur passée par la tranche.
    let n = unsafe { GetModuleFileNameW(Some(HMODULE(base)), &mut buf) } as usize;
    let full = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
    let name = full.rsplit(['\\', '/']).next().unwrap_or("?");
    format!("{name}+0x{:X}", pc - base as u64)
}

/// Pile d'appels du fil fautif, déroulée depuis le contexte de l'exception
/// (tables de déroulement x64, sans dbghelp ni symboles). Bornée.
#[cfg(target_arch = "x86_64")]
unsafe fn native_stack(ctx: *const windows::Win32::System::Diagnostics::Debug::CONTEXT) -> String {
    use windows::Win32::System::Diagnostics::Debug::{RtlLookupFunctionEntry, RtlVirtualUnwind, UNW_FLAG_NHANDLER};
    let Some(start) = (unsafe { ctx.as_ref() }) else { return String::new() };
    let mut c = *start;
    let mut out = String::from("pile native :\n");
    for _ in 0..28 {
        let pc = c.Rip;
        if pc == 0 {
            break;
        }
        out.push_str("  ");
        out.push_str(&module_offset(pc));
        out.push('\n');
        let mut base = 0u64;
        // SAFETY : lecture des tables de déroulement du module de `pc`.
        let entry = unsafe { RtlLookupFunctionEntry(pc, &mut base, None) };
        if entry.is_null() {
            // Fonction feuille : l'adresse de retour est au sommet de pile.
            if c.Rsp == 0 {
                break;
            }
            // SAFETY : pile du fil fautif, encore en place pendant le filtre.
            c.Rip = unsafe { *(c.Rsp as *const u64) };
            c.Rsp += 8;
        } else {
            let mut data = std::ptr::null_mut();
            let mut frame = 0u64;
            // SAFETY : entrée et contexte valides ; déroulement d'un cadre.
            unsafe { RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, pc, entry, &mut c, &mut data, &mut frame, None) };
        }
    }
    out
}

#[cfg(not(target_arch = "x86_64"))]
unsafe fn native_stack(_ctx: *const windows::Win32::System::Diagnostics::Debug::CONTEXT) -> String {
    String::new()
}

/// Boîte d'erreur de dernier recours (le binaire n'a pas de console, et
/// aucune fenêtre de Nyx n'existe) : texte simple, détail technique en fin.
pub fn error_box(text: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("Nyx"), MB_OK | MB_ICONERROR);
    }
}

// ── Journal de diagnostic (`crate::journal`) ────────────────────────────

/// Version du runtime WebView2 de l'environnement de `view` (ex.
/// « 131.0.2903.70 »), `None` si illisible.
pub fn runtime_version(view: &WebView) -> Option<String> {
    let env = view.environment();
    let mut version = PWSTR::null();
    // SAFETY : environnement vivant (wry) ; chaîne sortie libérée par
    // `take_pwstr` ; thread UI.
    unsafe { env.BrowserVersionString(&mut version) }.ok()?;
    let version = take_pwstr(version);
    (!version.is_empty()).then_some(version)
}

/// Journal d'un onglet : processus de rendu disparu (`ProcessFailed` :
/// nature, raison, code de sortie) et échecs de navigation (statut ;
/// certificat refusé : hôte seul ; onglet privé : adresse masquée). Une
/// ligne par événement, jamais par requête. Gestionnaires retirés par
/// `hooks` à la fermeture de l'onglet.
///
/// Version prudente (v0.15.4) : ces gestionnaires ne font que journaliser.
/// Ils lisent leurs `args` et l'état Rust de l'onglet (`shared`), sans
/// jamais rappeler la WebView (ni `Source`, ni script, ni capture).
pub fn install_diagnostic_hooks(
    view: &WebView,
    tab: TabId,
    private: bool,
    shared: Rc<TabShared>,
    proxy: EventLoopProxy<UserEvent>,
    hooks: &mut Hooks,
) {
    crate::crash::crumb("wv:install_diagnostic_hooks");
    let core = view.webview();
    let mut token = 0i64;
    let crash_shared = shared.clone();
    let failed = webview2_com::ProcessFailedEventHandler::create(Box::new(move |_, args| {
        crate::crash::crumb("wv:ProcessFailedEventHandler(journal)");
        let Some(args) = args else { return Ok(()) };
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
        // SAFETY : `args` vient de l'événement en cours (vivant pendant
        // l'appel) ; `cast` vérifié ; chaîne sortie libérée par `take_pwstr`.
        let (reason, exit, description) = unsafe {
            args.ProcessFailedKind(&mut kind)?;
            match args.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
                Ok(a2) => {
                    let mut reason = COREWEBVIEW2_PROCESS_FAILED_REASON::default();
                    let (mut exit, mut desc) = (0i32, PWSTR::null());
                    let _ = a2.Reason(&mut reason);
                    let _ = a2.ExitCode(&mut exit);
                    let desc = if a2.ProcessDescription(&mut desc).is_ok() { take_pwstr(desc) } else { String::new() };
                    (Some(reason.0), Some(exit), desc)
                }
                Err(_) => (None, None, String::new()),
            }
        };
        let text = crate::diagnostic::process_failed_text(tab, kind.0, reason, exit, &description);
        crate::journal::erreur(crate::journal::area::WEBVIEW, text);
        // Page de l'onglet arrêtée (page triste d'Edge coupée) : page Nyx
        // « Cette page s'est arrêtée » (page web) ou page interne rechargée.
        // Seulement un événement posté : la WebView n'est pas rappelée ici.
        if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
            let current = crash_shared.current.borrow().clone();
            let url = match crate::hors_ligne::page_url(crate::hors_ligne::CRASHED, &current) {
                Some(page) => {
                    crash_shared.guard.borrow_mut().app_load(&page);
                    page
                }
                None if crate::nav::is_internal(&current) => current,
                None => return Ok(()),
            };
            let _ = proxy.send_event(UserEvent::Replace { tab, url });
        }
        Ok(())
    }));
    // SAFETY : WebView vivante (wry) ; gestionnaire sur le thread UI, retiré
    // par `hooks` avant la destruction de la WebView ; il ne capture rien
    // qui retienne la WebView.
    if unsafe { core.add_ProcessFailed(&failed, &mut token) }.is_ok() {
        let (obj, t) = (core.clone(), token);
        hooks.removers.push(Box::new(move || {
            // SAFETY : interface gardée vivante par la fermeture ; jeton de l'ajout.
            let _ = unsafe { obj.remove_ProcessFailed(t) };
        }));
    } else {
        crate::journal::avert(crate::journal::area::WEBVIEW, format!("onglet {tab} : suivi ProcessFailed indisponible"));
    }
    let done = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
        crate::crash::crumb("wv:NavigationCompletedEventHandler(journal)");
        let Some(args) = args else { return Ok(()) };
        let mut ok = BOOL::default();
        let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
        // SAFETY : `args` vient de l'événement en cours (vivant pendant l'appel).
        unsafe {
            args.IsSuccess(&mut ok)?;
            if ok.as_bool() {
                return Ok(());
            }
            args.WebErrorStatus(&mut status)?;
        }
        // Adresse visée : état Rust de l'onglet (navigation principale en
        // cours), jamais relue dans la WebView depuis le gestionnaire.
        let url = shared.pending_main.borrow().clone();
        if let Some((level, text)) = crate::diagnostic::navigation_failed_text(tab, status.0, &url, private) {
            crate::journal::log(level, crate::journal::area::RESEAU, text);
        }
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY : comme ci-dessus.
    if unsafe { core.add_NavigationCompleted(&done, &mut token) }.is_ok() {
        let (obj, t) = (core.clone(), token);
        hooks.removers.push(Box::new(move || {
            // SAFETY : interface gardée vivante par la fermeture ; jeton de l'ajout.
            let _ = unsafe { obj.remove_NavigationCompleted(t) };
        }));
    }
}
