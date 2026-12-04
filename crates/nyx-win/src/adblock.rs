//! Blocage réseau — décisions de `nyx_core::guard_api`, les mêmes
//! qu'Android (moteur Brave + règles intégrées `NyxGuard`, réponses
//! `$redirect`, « Autoriser ce site »).
//!
//! `NyxGuard` (règles intégrées) s'applique dès le démarrage. Le moteur
//! (EasyList + EasyPrivacy intégrées + listes téléchargées du catalogue
//! partagé `nyx_core::filter_lists`, niveau Standard ou Strict) vit sur le
//! fil `nyx-adfilter` : cache sérialisé relu s'il correspond, sinon
//! reconstruit ; puis listes téléchargées en arrière-plan au démarrage et
//! quand elles sont dues (sécurité : chaque jour, pubs : chaque semaine),
//! ou à la demande (« Mettre à jour les listes », changement de niveau).
//! Chaque reconstruction se fait sur ce fil, l'ancien moteur servant
//! jusqu'à l'échange atomique (`guard_api::install`) ; un échec garde le
//! moteur précédent.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use nyx_core::filter_lists::Level;
use nyx_core::guard_api;
use nyx_core::nyxguard::NyxGuard;

use crate::bouclier::ListsStatus;
use crate::lists::Store;

const EASYLIST: &[u8] = include_bytes!("../../../assets/filterlists/easylist.txt.gz");
const EASYPRIVACY: &[u8] = include_bytes!("../../../assets/filterlists/easyprivacy.txt.gz");
const BUNDLED: [&[u8]; 2] = [EASYLIST, EASYPRIVACY];

/// Commande envoyée au fil des listes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    /// « Mettre à jour les listes » : toutes, tout de suite.
    UpdateNow,
    /// Niveau changé : listes manquantes téléchargées, moteur reconstruit.
    Level(Level),
}

/// Garde partagée (politique de navigation + blocage), unique par processus.
pub fn guard() -> &'static NyxGuard {
    guard_api::guard()
}

static STARTED: AtomicBool = AtomicBool::new(false);
static COMMANDS: OnceLock<Mutex<Sender<Cmd>>> = OnceLock::new();
static STATUS: Mutex<ListsStatus> = Mutex::new(ListsStatus { updating: false, updated_at: 0, failed: Vec::new() });
/// Prévenu (fil des listes) à chaque changement d'état ; posé par l'app.
type Notify = Box<dyn Fn() + Send>;
static NOTIFY: Mutex<Option<Notify>> = Mutex::new(None);

/// État des listes (Paramètres).
pub fn status() -> ListsStatus {
    STATUS.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Appelé à chaque changement d'état des listes (depuis le fil des listes).
pub fn set_notifier(f: impl Fn() + Send + 'static) {
    if let Ok(mut n) = NOTIFY.lock() {
        *n = Some(Box::new(f));
    }
}

fn set_status(f: impl FnOnce(&mut ListsStatus)) {
    if let Ok(mut s) = STATUS.lock() {
        f(&mut s);
    }
    if let Ok(n) = NOTIFY.lock() {
        if let Some(n) = n.as_ref() {
            n();
        }
    }
}

/// Envoie une commande au fil des listes (sans effet s'il n'existe pas).
pub fn command(cmd: Cmd) {
    if let Some(tx) = COMMANDS.get().and_then(|m| m.lock().ok()) {
        let _ = tx.send(cmd);
    }
}

/// Niveau enregistré (préférences locales), Standard par défaut.
fn saved_level() -> Level {
    crate::paths::guard_prefs_path(std::env::var("LOCALAPPDATA").ok().as_deref())
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| crate::bouclier::Prefs::parse(&t).level)
        .unwrap_or_default()
}

/// Lance le fil des listes (moteur puis téléchargements). Idempotent ; un
/// échec de fil laisse simplement `NyxGuard` seul. Sans `LOCALAPPDATA` :
/// listes intégrées seules.
pub fn init_in_background() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let store = Store::default_dir(std::env::var("LOCALAPPDATA").ok().as_deref()).map(Store::new);
    let (tx, rx) = mpsc::channel();
    let _ = COMMANDS.set(Mutex::new(tx));
    let level = saved_level();
    let spawned = std::thread::Builder::new().name("nyx-adfilter".into()).spawn(move || {
        let Some(store) = store else {
            guard_api::init_bundled(&[EASYLIST.to_vec(), EASYPRIVACY.to_vec()]);
            return;
        };
        set_status(|s| s.updated_at = store.updated_at());
        if !store.load_cache(level) && !store.build(level, &BUNDLED) {
            guard_api::init_bundled(&[EASYLIST.to_vec(), EASYPRIVACY.to_vec()]);
        }
        refresh_forever(&store, level, rx);
    });
    if spawned.is_err() {
        nyx_core::sec_log::emit(nyx_core::sec_log::Level::Warn, "adfilter: thread non lancé");
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Boucle du fil des listes. `fetch` : transport HTTPS borné ; `build` :
/// reconstruction + installation du moteur (injectés pour les tests).
/// Rend la main quand plus aucune commande ne peut arriver.
pub fn run_worker(
    store: &Store,
    mut level: Level,
    rx: &Receiver<Cmd>,
    fetch: &mut dyn FnMut(&str, usize) -> Result<String, String>,
    build: &mut dyn FnMut(&Store, Level) -> bool,
    now: &dyn Fn() -> u64,
) {
    let mut force = false;
    let mut rebuild = false;
    loop {
        if force || rebuild || store.any_due(level, now()) {
            set_status(|s| s.updating = true);
            let pass = store.update(level, now(), force, fetch);
            if pass.changed || rebuild {
                build(store, level);
            }
            let failed: Vec<String> = pass.failed.iter().map(|s| (*s).to_owned()).collect();
            let updated_at = store.updated_at();
            set_status(|s| {
                s.updating = false;
                s.updated_at = updated_at;
                if pass.tried > 0 {
                    s.failed = failed;
                }
            });
        }
        force = false;
        rebuild = false;
        match rx.recv_timeout(Duration::from_secs(store.next_check(level, now()))) {
            Ok(Cmd::UpdateNow) => force = true,
            Ok(Cmd::Level(l)) => {
                rebuild = true;
                if l != level {
                    level = l;
                    // Rien à télécharger (listes déjà là) : moteur reconstruit
                    // tout de suite, sans passe réseau.
                    if !store.missing(level) && !store.any_due(level, now()) {
                        set_status(|s| s.updating = true);
                        build(store, level);
                        set_status(|s| s.updating = false);
                        rebuild = false;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Fil des listes sous Windows : transport `ureq` (HTTPS seul, gzip,
/// taille bornée après décompression). Ne rend jamais la main.
#[cfg(windows)]
fn refresh_forever(store: &Store, level: Level, rx: Receiver<Cmd>) {
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(5)
        .user_agent("Nyx")
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .new_agent();
    let mut fetch = |url: &str, limit: usize| -> Result<String, String> {
        agent
            .get(url)
            .header("Accept", "text/plain,*/*;q=0.5")
            .call()
            .and_then(|mut r| r.body_mut().with_config().limit(limit as u64).read_to_string())
            .map_err(|e| e.to_string())
    };
    let mut build = |s: &Store, l: Level| s.build(l, &BUNDLED);
    run_worker(store, level, &rx, &mut fetch, &mut build, &now_secs);
}

/// Hors Windows (tests, outils) : pas de téléchargement.
#[cfg(not(windows))]
fn refresh_forever(store: &Store, level: Level, rx: Receiver<Cmd>) {
    let _ = (store, level, rx, now_secs());
}

/// Sous-ressource `target` demandée par la page `page` (page engagée de
/// l'onglet : source ET page de premier niveau, comme Android). `None` =
/// laisser passer, `Some("")` = bloquer, `Some("data:…")` = réponse
/// neutre. Jamais un document principal ni un scheme non-http(s).
pub fn block(target: &str, page: &str, resource_type: &str) -> Option<String> {
    guard_api::block_response(target, page, resource_type, page)
}

/// WebView2 range les documents principaux ET les (i)frames sous le même
/// contexte `DOCUMENT`. Seule la navigation principale en cours
/// (`pending_main`) est un « document » ; le reste est une `subdocument`.
/// L'ancre (`#…`) n'est jamais envoyée au réseau : on l'ignore.
pub fn document_type(uri: &str, pending_main: &str) -> &'static str {
    if uri.split('#').next() == pending_main.split('#').next() {
        "document"
    } else {
        "subdocument"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_core::adfilter::AdFilter;
    use nyx_core::filter_lists;

    #[test]
    fn frames_are_subdocuments() {
        let main = "https://news.example/article";
        assert_eq!(document_type(main, main), "document");
        assert_eq!(document_type(main, "https://news.example/article#comments"), "document");
        assert_eq!(document_type("https://ad.doubleclick.net/frame", main), "subdocument");
        assert_eq!(block(main, "", document_type(main, main)), None);
        let frame = "https://ad.doubleclick.net/frame";
        assert_eq!(block(frame, main, document_type(frame, main)).as_deref(), Some(""));
    }

    #[test]
    fn builtin_rules_apply_before_init() {
        let page = "https://news.example/";
        assert_eq!(block("https://ad.doubleclick.net/x.js", page, "script").as_deref(), Some(""));
        assert_eq!(block("https://ad.doubleclick.net/", "", "document"), None);
        assert_eq!(block("data:text/javascript,1", "", "script"), None);
        assert_eq!(block("https://nyx.localhost/newtab", "", "other"), None);
        assert_eq!(block("https://duckduckgo.com/", "", "xmlhttprequest"), None);
        // Pages internes : jamais filtrées.
        assert_eq!(block("https://ad.doubleclick.net/x.js", "https://nyx.localhost/newtab", "script"), None);
    }

    #[test]
    fn embedded_lists_build() {
        // Construit le vrai moteur (listes embarquées) : vérifie que les
        // fichiers gz sont lisibles et qu'une règle EasyList connue matche.
        let f = AdFilter::from_gz_lists([EASYLIST, EASYPRIVACY]);
        assert!(f.should_block("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js", "https://news.example/", "script"));
        assert!(!f.should_block("https://news.example/app.js", "https://news.example/", "script"));
    }

    #[test]
    fn worker_follows_commands() {
        let dir = std::env::temp_dir().join(format!("nyx-win-worker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::new(dir.clone());
        let (tx, rx) = mpsc::channel();
        let fetched = std::cell::RefCell::new(Vec::<String>::new());
        let builds = std::cell::RefCell::new(Vec::<Level>::new());
        let mut fetch = |u: &str, _: usize| -> Result<String, String> {
            fetched.borrow_mut().push(u.to_owned());
            Ok(format!("||x{}.example^\n", fetched.borrow().len()))
        };
        // Moteur jamais installé ici (état global des autres tests).
        let mut build = |_: &Store, l: Level| {
            builds.borrow_mut().push(l);
            true
        };
        tx.send(Cmd::UpdateNow).unwrap();
        tx.send(Cmd::Level(Level::Strict)).unwrap();
        tx.send(Cmd::Level(Level::Standard)).unwrap();
        drop(tx);
        run_worker(&store, Level::Standard, &rx, &mut fetch, &mut build, &|| 1_000_000);
        let standard = filter_lists::active(Level::Standard).count();
        let strict_only = filter_lists::CATALOG.len() - standard;
        // Démarrage (tout manque), « Mettre à jour » (toutes), passage en
        // Strict (désagréments seulement), retour en Standard (rien à télécharger).
        assert_eq!(fetched.borrow().len(), standard * 2 + strict_only);
        assert_eq!(*builds.borrow(), [Level::Standard, Level::Standard, Level::Strict, Level::Standard]);
        let s = status();
        assert!(!s.updating && s.updated_at == 1_000_000 && s.failed.is_empty(), "{s:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
