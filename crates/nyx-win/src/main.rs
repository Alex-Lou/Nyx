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
//! Import depuis les autres navigateurs (testé partout) : `pw_import`
//! (fichier CSV de mots de passe), `browser_import` (écran « Importer depuis
//! un autre navigateur » : favoris, historique, guides des mots de passe) ;
//! exécution dans `app::browser_import`.
//! Contenu, parité avec Android (testés partout) : `reader` (mode
//! lecture), `darken` (sites assombris), `home` (raccourcis de l'accueil),
//! `confort` (actions des Paramètres) ; exécution dans `app::contenu`.
//! Messages (testés partout) : `messages` — tout ce que Nyx dit passe par
//! une bulle du chrome (`chrome/messages.js`) ; boîtes de Windows en
//! dernier recours seulement (aucune fenêtre possible) ; exécution dans
//! `app::messages`.

#![cfg_attr(windows, windows_subsystem = "windows")]
// Hors Windows, seuls les tests utilisent les modules purs.
#![cfg_attr(not(windows), allow(dead_code))]

mod adblock;
mod autofill;
/// Import depuis un autre navigateur (favoris, historique, guides CSV).
mod browser_import;
mod capture;
mod chrome;
/// Adresses, sauvegarde du coffre, envoi d'onglets (actions, sections, textes).
mod coffre;
mod console;
mod content_ipc;
mod devices;
mod dns;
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
/// Messages de Nyx : bulles du chrome (plantage, fermeture évitée, petites
/// infos), textes des boîtes natives de dernier recours.
mod messages;
/// Journal de diagnostic (`%LOCALAPPDATA%\Nyx\logs\nyx.log`, fil d'écriture).
mod journal;
/// Page « Journal de diagnostic », section des Paramètres, actions.
mod diagnostic;
/// Pages d'échec de Nyx à la place des pages d'erreur d'Edge (réseau,
/// certificat, identifiant, page arrêtée ; Retour / Réessayer).
mod hors_ligne;
/// Menu du clic droit de Nyx à la place de celui d'Edge (modèle pur).
mod ctxmenu;
/// Demandes des sites (autorisations, identifiant, application externe,
/// notifications) posées par Nyx, jamais par Edge (textes purs).
mod demandes;
/// Téléchargements de Nyx (`nyx://telechargements`) à la place de la
/// fenêtre et du panneau d'Edge (liste, états, page).
mod telechargements;
// ── NyxGuard et vidéo au niveau d'Android, modules purs testés partout ──
/// Préférences NyxGuard, section des Paramètres, bouclier de la barre,
/// note « Signaler un problème » ; exécution dans `app::bouclier`.
mod bouclier;
/// Vidéo : arguments du runtime (son automatique, touches multimédia),
/// incrustation, plein écran.
mod media;
/// Paramètres en catégories : actions de la page, recherche, page « Mots
/// de passe », animation d'ouverture ; exécution dans `app::reglages`.
mod reglages;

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
    start_journal();
    install_crash_journal();
    if let Err(err) = app::run() {
        journal::erreur(journal::area::DEMARRAGE, format!("Démarrage impossible : {err}"));
        if let Some(j) = journal::get() {
            j.flush(std::time::Duration::from_secs(1));
        }
        startup_failed(&err);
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
    crash::set_log_path(path.clone());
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
        crash::set_last_panic(format!("{} ({location})", crash::sanitize(&message)));
        let report = crash::panic_report(version, unix_now(), &thread, &message, &location, &backtrace);
        crash::append(&hook_path, &report);
        // Journal de diagnostic : résumé (pile complète dans crash.log).
        journal::erreur(journal::area::PLANTAGE, format!("Panique dans le fil « {thread} » : {message} ({location})"));
        if let Some(j) = journal::get() {
            j.flush(std::time::Duration::from_millis(500));
        }
        default(info);
    }));
    webview2::install_native_crash_filter(path, version);
    if let Some(report) = previous {
        crash::set_previous_crashed();
        journal::avert(journal::area::PLANTAGE, format!("Le lancement précédent s'est terminé par un plantage : {}", crash_summary(&report)));
        // Montré dans une bulle de Nyx dès que la fenêtre est prête
        // (`app::messages`), plus jamais dans une boîte de Windows. Le
        // fichier reste dans %LOCALAPPDATA%\Nyx\crash.log.lu.
        crash::set_unread_report(report);
    }
}

/// Démarrage impossible : aucune fenêtre de Nyx n'existe, seule une boîte
/// de Windows peut parler (dernier recours), dans le ton de Nyx. Moteur web
/// absent : proposer de l'installer depuis la page de Microsoft.
#[cfg(windows)]
fn startup_failed(err: &str) {
    if webview2::runtime_available() {
        webview2::error_box(&messages::startup_failed_text(err));
    } else if webview2::ask_box(messages::WEBVIEW2_MISSING) {
        // Navigateur par défaut de Windows (aucune dépendance).
        let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", messages::WEBVIEW2_URL]).spawn();
    }
}

/// Version de Nyx (fichier VERSION du dépôt), pas celle du paquet Rust.
#[cfg(windows)]
const NYX_VERSION: &str = include_str!("../../../VERSION");

/// Journal de diagnostic (`%LOCALAPPDATA%\Nyx\logs`), ouvert avant tout
/// le reste ; `%USERPROFILE%` y est masqué.
#[cfg(windows)]
fn start_journal() {
    let local = std::env::var("LOCALAPPDATA").ok();
    if journal::init(local.as_deref(), std::env::var("USERPROFILE").ok()) {
        let version = diagnostic::version();
        journal::info(journal::area::DEMARRAGE, format!("Démarrage de Nyx {version} (Windows, {})", std::env::consts::ARCH));
    }
}

/// Lignes utiles d'un rapport de `crash.log` (message ou code, emplacement).
#[cfg(windows)]
fn crash_summary(report: &str) -> String {
    let keep = ["message :", "emplacement :", "code :", "adresse :"];
    report.lines().filter(|l| keep.iter().any(|k| l.starts_with(k))).collect::<Vec<_>>().join(" ; ")
}

#[cfg(windows)]
fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(not(windows))]
fn main() {
    eprintln!("nyx-win est réservé à Windows (WebView2). Sous Linux : cargo run -p nyx");
}
