//! Nyx natif Windows — coquille mince au-dessus de WebView2 (wry + tao).
//!
//! Même philosophie que l'app Android : AUCUNE politique ici. Navigation
//! (`nyx_core::security`), saisie d'adresse (`nyx_core::url`), blocage
//! (`NyxGuard` + `AdFilter`), noms de téléchargement (`download_policy`) et
//! palette (`theme`) viennent de `nyx-core`.
//!
//! Modules purs (compilés et testés partout) : `ipc`, `content_ipc`, `tabs`,
//! `nav`, `protocol`, `pages`, `adblock`, `guard` (NyxGuard des onglets), `downloads`, `keys`, `chrome`,
//! `secret`, `paths`, `menu` (menu ⋮, zoom), `source` (visualiseur du code
//! source), `console` (console en lecture seule).
//! Onglets (testés partout) : `session` (session chiffrée DPAPI, « Fermé
//! récemment »), `private` (règles des onglets privés InPrivate),
//! `suggest` (liste des suggestions), `overview` (vue des onglets,
//! vignettes en mémoire) ; exécution dans `app::onglets` (Windows).
//! Coffre (phase 2, testés partout avec de vrais coffres SQLCipher) :
//! `store` (favoris/réglages), `capture`, `autofill`, `history`, `migrate`
//! (capsule WSL), `import_chrome`.
//! Appareils liés (testés partout, vrais coffres + sockets locales) :
//! `sync_service` (thread de synchronisation), `devices` (actions et
//! section Réglages), `qr` (QR de l'offre d'appairage en SVG).
//! Mises à jour intégrées (testées partout) : `update` (bandeau, section
//! « À propos », remplacement de l'exe) ; confiance dans `nyx-update`,
//! réseau dans `app::update` (Windows).
//! Modules Windows : `app` (fenêtre, boucle, onglets ; `app::vault` :
//! déverrouillage, capture, actions internes), `content` (WebView
//! d'onglet), `webview2`, `dpapi` et `file_dialog` (seuls modules
//! `unsafe` : COM WebView2, scellement DPAPI de la clé d'appareil du
//! coffre, sélecteur de fichier natif).
//! Import des mots de passe exportés de Chrome/Brave (testé partout) :
//! `pw_import`.
//! Contenu, parité avec Android (testés partout) : `reader` (mode
//! lecture), `darken` (sites assombris), `home` (raccourcis de l'accueil),
//! `confort` (actions des Paramètres) ; exécution dans `app::contenu`.

#![cfg_attr(windows, windows_subsystem = "windows")]
// Hors Windows, seuls les tests utilisent les modules purs.
#![cfg_attr(not(windows), allow(dead_code))]

mod adblock;
mod autofill;
mod capture;
mod chrome;
/// Adresses, sauvegarde du coffre, envoi d'onglets (actions, sections, textes).
mod coffre;
mod console;
mod content_ipc;
mod devices;
mod downloads;
/// Dépannage des appareils liés : profil réseau, règle de pare-feu (UAC).
mod firewall;
/// NyxGuard dans les onglets (script de page, popups, navigations, dialogues).
mod guard;
mod history;
mod import_chrome;
mod ipc;
mod keys;
mod lists;
mod menu;
mod migrate;
mod nav;
/// Vue des onglets : vignettes en mémoire (bornées), grille.
mod overview;
mod pages;
mod paths;
/// Onglets privés : règles (profil InPrivate, aucune trace).
mod private;
mod protocol;
/// Import des mots de passe exportés de Chrome ou Brave (CSV, par lots).
mod pw_import;
mod qr;
mod secret;
/// Session d'onglets chiffrée (DPAPI) et « Fermé récemment ».
mod session;
mod source;
mod store;
/// Suggestions de la barre d'adresse (liste déroulante).
mod suggest;
mod sync_service;
mod tabs;
mod update;
// ── Contenu (parité avec Android), modules purs testés partout ──────────
/// Mode lecture : extraction, articles en mémoire, page sans script.
mod reader;
/// Sites assombris : exceptions, script de début de document.
mod darken;
/// Raccourcis de l'accueil (pont de la page Nouvel onglet, icônes).
mod home;
/// Actions des Paramètres `nyx://confort/…`.
mod confort;
/// Journal de plantage local (panique, exception native), montré une fois.
mod crash;

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod content;
#[cfg(windows)]
mod dpapi;
/// Sélecteur de fichier natif (`IFileOpenDialog`, module `unsafe` confiné).
#[cfg(windows)]
mod file_dialog;
#[cfg(windows)]
mod webview2;

#[cfg(windows)]
fn main() {
    install_crash_journal();
    if let Err(err) = app::run() {
        webview2::error_box(&format!(
            "Nyx n'a pas pu démarrer.\n\n{err}\n\nVérifiez que le runtime Microsoft Edge WebView2 est installé."
        ));
        std::process::exit(1);
    }
}

/// Journal de plantage : crochet de panique (avant toute autre chose),
/// filtre d'exception native, puis rapport du dernier plantage s'il n'a
/// pas encore été montré.
#[cfg(windows)]
fn install_crash_journal() {
    let Some(path) = crash::log_path(std::env::var("LOCALAPPDATA").ok().as_deref()) else { return };
    let version = NYX_VERSION;
    let previous = crash::take_unread(&path);
    let hook_path = path.clone();
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(sans message)".into());
        let location = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("?").to_owned();
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let report = crash::panic_report(version, unix_now(), &thread, &message, &location, &backtrace);
        crash::append(&hook_path, &report);
        default(info);
    }));
    webview2::install_native_crash_filter(path, version);
    if let Some(report) = previous {
        webview2::info_box(&format!(
            "Nyx s'est fermé de façon inattendue la dernière fois.\n\n\
             Le rapport (sans aucune adresse visitée) est dans\n%LOCALAPPDATA%\\Nyx\\crash.log.lu\n\n\
             Envoie-le à Cybwu pour qu'il corrige.\n\n{report}"
        ));
    }
}

/// Version de Nyx (fichier VERSION du dépôt), pas celle du paquet Rust.
#[cfg(windows)]
const NYX_VERSION: &str = include_str!("../../../VERSION");

#[cfg(windows)]
fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(not(windows))]
fn main() {
    eprintln!("nyx-win est réservé à Windows (WebView2). Sous Linux : cargo run -p nyx");
}
