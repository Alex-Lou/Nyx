//! Blocage réseau — décisions de `nyx_core::guard_api`, les mêmes
//! qu'Android (moteur Brave + règles intégrées `NyxGuard`, réponses
//! `$redirect`, « Autoriser ce site »).
//!
//! `NyxGuard` (règles intégrées) s'applique dès le démarrage ; le moteur
//! EasyList/EasyPrivacy est construit sur un thread d'arrière-plan puis
//! installé d'un coup (`guard_api::init_bundled`).

use nyx_core::guard_api;
use nyx_core::nyxguard::NyxGuard;

const EASYLIST: &[u8] = include_bytes!("../../../assets/filterlists/easylist.txt.gz");
const EASYPRIVACY: &[u8] = include_bytes!("../../../assets/filterlists/easyprivacy.txt.gz");

/// Garde partagée (politique de navigation + blocage), unique par processus.
pub fn guard() -> &'static NyxGuard {
    guard_api::guard()
}

/// Lance la construction du moteur hors du thread UI (~1 s). Idempotent ;
/// un échec de thread laisse simplement `NyxGuard` seul.
///
/// Puis, sur ce même fil (priorité normale, endormi entre deux passes) :
/// listes de malveillance et d'hameçonnage téléchargées (`lists`), au
/// démarrage puis chaque jour ; moteur reconstruit seulement si l'une a
/// changé. Sans `LOCALAPPDATA` : listes intégrées seules.
pub fn init_in_background() {
    if guard_api::engine().is_some() {
        return;
    }
    let store = crate::lists::Store::default_dir(std::env::var("LOCALAPPDATA").ok().as_deref()).map(crate::lists::Store::new);
    let spawned = std::thread::Builder::new().name("nyx-adfilter".into()).spawn(move || {
        let Some(store) = store else {
            guard_api::init_bundled(&[EASYLIST.to_vec(), EASYPRIVACY.to_vec()]);
            return;
        };
        if !store.load_cache() && !store.build(&[EASYLIST, EASYPRIVACY]) {
            guard_api::init_bundled(&[EASYLIST.to_vec(), EASYPRIVACY.to_vec()]);
        }
        refresh_forever(&store);
    });
    if spawned.is_err() {
        nyx_core::sec_log::emit(nyx_core::sec_log::Level::Warn, "adfilter: thread non lancé");
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Listes de sécurité : téléchargées quand elles sont dues, moteur
/// reconstruit si l'une a changé. Ne rend jamais la main (fil du moteur).
#[cfg(windows)]
fn refresh_forever(store: &crate::lists::Store) {
    use std::time::Duration;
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
    loop {
        if store.update(now_secs(), &mut fetch) {
            store.build(&[EASYLIST, EASYPRIVACY]);
        }
        std::thread::sleep(Duration::from_secs(store.next_check(now_secs())));
    }
}

/// Hors Windows (tests, outils) : pas de téléchargement.
#[cfg(not(windows))]
fn refresh_forever(store: &crate::lists::Store) {
    let _ = (store, now_secs());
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
}
