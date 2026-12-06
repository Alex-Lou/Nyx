//! Traduction URL moteur ↔ politique Nyx — pur, testé sur l'hôte.
//!
//! Sous Windows, wry sert le protocole personnalisé `nyx` à l'origine
//! `https://nyx.localhost/` (WebView2 ne connaît pas les schemes non
//! standards). La politique (`nyx_core::security`) raisonne, elle, en
//! `nyx://…` : ce module fait la conversion dans les deux sens et traduit le
//! `Verdict` en ce que la coquille exécute (navigation, page, action).

use std::borrow::Cow;

use nyx_core::nyxguard::NyxGuard;
use nyx_core::security::{self, MasterOp, Page, Verdict};
use nyx_core::state::settings::AppSettings;
use nyx_core::url;

use crate::console::Filter;
use crate::tabs::TabId;

/// Origine des pages internes (contenu). Toujours en minuscules : Chromium
/// normalise scheme et hôte.
pub const INTERNAL_ORIGIN: &str = "https://nyx.localhost/";
/// Page Nouvel onglet / Accueil.
pub const NEWTAB_URL: &str = "https://nyx.localhost/newtab";
/// Origine du chrome (barre d'outils), protocole distinct `nyxui` enregistré
/// uniquement sur la WebView du chrome.
pub const CHROME_ORIGIN: &str = "https://nyxui.localhost/";
pub const CHROME_URL: &str = "https://nyxui.localhost/index.html";

/// Pages internes servies par le protocole `nyx`.
pub const SETTINGS_URL: &str = "https://nyx.localhost/settings";
pub const BOOKMARKS_URL: &str = "https://nyx.localhost/bookmarks";
pub const HISTORY_URL: &str = "https://nyx.localhost/history";
/// Lien « Tout effacer » de la page historique (navigation principale).
pub const HISTORY_CLEAR_URL: &str = "https://nyx.localhost/history/clear";

/// Ce que la coquille doit faire d'une navigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nav {
    Allow,
    Deny,
    /// Annuler puis charger cette URL (page interne).
    Redirect(&'static str),
    /// Annuler puis exécuter cette action interne (page émettrice interne).
    Action(Action),
}

/// Action interne autorisée par `security::decide` (émetteur interne). Les
/// URL portées sont au format politique (`nyx://…`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Apply(String),
    MoveBookmark(String),
    ClearHistory,
    ImportChrome(String),
    ImportCapsule,
    /// Ouvrir le panneau d'import des mots de passe (CSV de Chrome ou
    /// Brave). Décidé ici (propre à Windows), même règle : émetteur interne.
    ImportPasswords,
    /// Ouvrir l'écran « Importer depuis un autre navigateur »
    /// (`nyx://import/browsers`). Même règle : émetteur interne.
    ImportBrowsers,
    /// Ouvrir le panneau du mot de passe principal (saisie dans le chrome).
    MasterPassword(MasterOp),
    /// Appareils liés (`nyx://devices/…`, analysé par `devices::DeviceOp`).
    Devices(String),
    /// « Effacer » de la console (`nyx://console/clear?tab=n&level=…`) :
    /// vide le tampon de Nyx pour cet onglet, puis réaffiche la console.
    /// Décidé ici (page propre à Windows), même règle : émetteur interne.
    ClearConsole(TabId, Filter),
    /// Mises à jour (`nyx://update/check|install|auto?on=0|1`, section
    /// « À propos » des Paramètres). Même règle : émetteur interne.
    Update(crate::update::UpdateOp),
    /// « Continuer quand même » / « Continuer en HTTP » de la page d'alerte
    /// NyxGuard (`nyx://nyxguard/proceed?k=…&u=…`), depuis elle seulement.
    GuardProceed { url: String, http: bool },
    /// Réglages › Pays bloqués : case d'un domaine national
    /// (`nyx://guard/tld?t=ru&on=1`). Émetteur interne.
    BlockedTld(String, bool),
    /// Réglages › Pays bloqués : retour à la présélection
    /// (`nyx://guard/tld-reset`). Émetteur interne.
    BlockedTldsReset,
    /// Adresses / sauvegarde du coffre (`nyx://coffre/…`, analysé par
    /// `coffre::CoffreOp`). Émetteur interne.
    Coffre(crate::coffre::CoffreOp),
    /// Réglages des onglets (`nyx://onglets/restore|remote?on=0|1`,
    /// analysé par `session::TabsOp`). Émetteur interne.
    Onglets(crate::session::TabsOp),
    /// Raccourcis de l'accueil, sites assombris (`nyx://confort/…`,
    /// analysé par `confort::ConfortOp`). Émetteur interne.
    Confort(crate::confort::ConfortOp),
    /// Journal de diagnostic (`nyx://journal/…`, analysé par
    /// `diagnostic::JournalOp`). Émetteur interne.
    Journal(crate::diagnostic::JournalOp),
    /// Section NyxGuard des Paramètres (`nyx://bouclier/…`, analysé par
    /// `bouclier::BouclierOp`). Émetteur interne.
    Bouclier(crate::bouclier::BouclierOp),
    /// Paramètres en catégories : recherche, animation d'ouverture, page
    /// « Mots de passe », téléchargements (`nyx://reglages/…`, analysé par
    /// `reglages::ReglagesOp`). Émetteur interne.
    Reglages(crate::reglages::ReglagesOp),
    /// Page des téléchargements de Nyx (`nyx://telechargements/dossier|annuler?id=n`,
    /// analysé par `telechargements::Op`). Émetteur interne.
    Telechargements(crate::telechargements::Op),
}

/// Visualiseurs en lecture seule propres à la coquille Windows.
pub const SOURCE_PATH: &str = "source";
pub const CONSOLE_PATH: &str = "console";
const CONSOLE_CLEAR_PATH: &str = "console/clear";
const UPDATE_PREFIX: &str = "update/";
/// Réglages › Importer › mots de passe (CSV de Chrome ou Brave).
const IMPORT_PASSWORDS_PATH: &str = "import/passwords";
/// Réglages › Importer depuis un autre navigateur.
const IMPORT_BROWSERS_PATH: &str = "import/browsers";
/// Page d'alerte NyxGuard et ses deux liens.
const BLOCKED_PATH: &str = "nyxguard/blocked";
const PROCEED_PATH: &str = "nyxguard/proceed";
const COUNTRIES_PATH: &str = "nyxguard/countries";
/// Réglages › Pays bloqués.
const TLD_PATH: &str = "guard/tld";
const TLD_RESET_PATH: &str = "guard/tld-reset";
/// Section « Pays bloqués » des Paramètres.
pub const COUNTRIES_URL: &str = "https://nyx.localhost/settings#pays";

/// Valeur du paramètre `key` d'une query (`a=1&b=2`), sans décodage : les
/// paramètres attendus ici sont numériques ou des identifiants ASCII.
pub fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v))
}

/// Paramètre `tab` (identifiant d'onglet).
pub fn tab_param(query: &str) -> Option<TabId> {
    query_param(query, "tab").and_then(|t| t.parse().ok())
}

/// URL du visualiseur de source de l'onglet `tab`.
pub fn source_url(tab: TabId) -> String {
    format!("{INTERNAL_ORIGIN}{SOURCE_PATH}?tab={tab}")
}

/// Pages et action propres à Windows (hors `security::decide`, qui les
/// renverrait vers Nouvel onglet) : visualiseurs lisibles depuis partout
/// (lecture seule, comme les autres pages internes), « Effacer » réservé
/// aux pages internes.
fn local_decide(target: &str, current: &str) -> Option<Nav> {
    if !is_internal(target) {
        return None;
    }
    let rest = target[INTERNAL_ORIGIN.len()..].split('#').next().unwrap_or("");
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    match path.trim_end_matches('/') {
        SOURCE_PATH | CONSOLE_PATH | crate::reader::READER_PATH => Some(Nav::Allow),
        CONSOLE_CLEAR_PATH => {
            if !is_trusted(current) {
                nyx_core::sec_log::emit(
                    nyx_core::sec_log::Level::Block,
                    "nyx://console/clear from remote page",
                );
                return Some(Nav::Deny);
            }
            let filter = Filter::parse(query_param(query, "level").unwrap_or(""));
            Some(tab_param(query).map_or(Nav::Deny, |tab| Nav::Action(Action::ClearConsole(tab, filter))))
        }
        BLOCKED_PATH => Some(Nav::Allow),
        // Page « hors ligne » : texte seulement (domaine échappé).
        crate::hors_ligne::PATH => Some(Nav::Allow),
        // Note « Signaler un problème » : page locale, paramètres en texte.
        crate::bouclier::REPORT_PATH => Some(Nav::Allow),
        p if p.starts_with(crate::bouclier::PREFIX) => {
            if !is_trusted(current) {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://bouclier from remote page");
                return Some(Nav::Deny);
            }
            Some(crate::bouclier::BouclierOp::parse(p, query).map_or(Nav::Deny, |op| Nav::Action(Action::Bouclier(op))))
        }
        // Liens de la page d'alerte : depuis elle seulement.
        PROCEED_PATH | COUNTRIES_PATH if !crate::guard::is_blocked_page(current) => {
            nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://nyxguard/* hors page d'alerte");
            Some(Nav::Deny)
        }
        COUNTRIES_PATH => Some(Nav::Redirect(COUNTRIES_URL)),
        PROCEED_PATH => {
            let target = url::form_decode(query_param(query, "u").unwrap_or(""));
            let http = query_param(query, "k") == Some("http");
            let web = matches!(url::scheme_of(&target).as_deref(), Some("http" | "https"));
            Some(if web { Nav::Action(Action::GuardProceed { url: target, http }) } else { Nav::Deny })
        }
        TLD_PATH | TLD_RESET_PATH if !is_trusted(current) => {
            nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://guard/tld from remote page");
            Some(Nav::Deny)
        }
        TLD_RESET_PATH => Some(Nav::Action(Action::BlockedTldsReset)),
        TLD_PATH => {
            let tld = url::form_decode(query_param(query, "t").unwrap_or(""));
            Some(Nav::Action(Action::BlockedTld(tld, query_param(query, "on") == Some("1"))))
        }
        IMPORT_PASSWORDS_PATH => {
            if !is_trusted(current) {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://import/passwords from remote page");
                return Some(Nav::Deny);
            }
            Some(Nav::Action(Action::ImportPasswords))
        }
        IMPORT_BROWSERS_PATH => {
            if !is_trusted(current) {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://import/browsers from remote page");
                return Some(Nav::Deny);
            }
            Some(Nav::Action(Action::ImportBrowsers))
        }
        p if p.starts_with(crate::coffre::PREFIX) => {
            if !is_trusted(current) {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://coffre from remote page");
                return Some(Nav::Deny);
            }
            Some(crate::coffre::CoffreOp::parse(p, query).map_or(Nav::Deny, |op| Nav::Action(Action::Coffre(op))))
        }
        p if p.starts_with(crate::session::PREFIX) => {
            if !is_trusted(current) {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://onglets from remote page");
                return Some(Nav::Deny);
            }
            Some(crate::session::TabsOp::parse(p, query).map_or(Nav::Deny, |op| Nav::Action(Action::Onglets(op))))
        }
        p if p.starts_with(crate::confort::PREFIX) => {
            if !is_trusted(current) {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://confort from remote page");
                return Some(Nav::Deny);
            }
            Some(crate::confort::ConfortOp::parse(p, query).map_or(Nav::Deny, |op| Nav::Action(Action::Confort(op))))
        }
        // Téléchargements de Nyx : page lisible, actions (dossier, annuler)
        // réservées aux pages internes.
        crate::telechargements::PATH => Some(Nav::Allow),
        p @ (crate::telechargements::SHOW_PATH | crate::telechargements::CANCEL_PATH) => {
            if !is_trusted(current) {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://telechargements from remote page");
                return Some(Nav::Deny);
            }
            Some(crate::telechargements::Op::parse(p, query).map_or(Nav::Deny, |op| Nav::Action(Action::Telechargements(op))))
        }
        // Journal de diagnostic : pages lisibles partout (lecture seule),
        // actions réservées aux pages internes.
        p if crate::diagnostic::is_page(p) => Some(Nav::Allow),
        p if p.starts_with(crate::diagnostic::PREFIX) => {
            if !is_trusted(current) {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://journal from remote page");
                return Some(Nav::Deny);
            }
            Some(crate::diagnostic::JournalOp::parse(p, query).map_or(Nav::Deny, |op| Nav::Action(Action::Journal(op))))
        }
        // Page « Mots de passe » : ouverte depuis une page interne seulement
        // (sites et noms d'utilisateur, jamais les secrets).
        crate::reglages::PASSWORDS_PATH => {
            if !is_trusted(current) {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://motsdepasse from remote page");
                return Some(Nav::Deny);
            }
            Some(Nav::Allow)
        }
        p if p.starts_with(crate::reglages::PREFIX) => {
            if !is_trusted(current) {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://reglages from remote page");
                return Some(Nav::Deny);
            }
            Some(crate::reglages::ReglagesOp::parse(p, query).map_or(Nav::Deny, |op| Nav::Action(Action::Reglages(op))))
        }
        p if p.starts_with(UPDATE_PREFIX) => {
            if !is_trusted(current) {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Block, "nyx://update from remote page");
                return Some(Nav::Deny);
            }
            Some(crate::update::UpdateOp::parse(p, query).map_or(Nav::Deny, |op| Nav::Action(Action::Update(op))))
        }
        _ => None,
    }
}

/// URL moteur canonique d'une page interne.
pub fn page_url(page: &Page) -> &'static str {
    match page {
        Page::Settings => SETTINGS_URL,
        Page::Bookmarks => BOOKMARKS_URL,
        Page::History => HISTORY_URL,
        Page::NewTab => NEWTAB_URL,
    }
}

/// `true` si `url` appartient à l'origine `origin` (préfixe exact, casse
/// ignorée sur la partie origine).
fn has_origin(url: &str, origin: &str) -> bool {
    url.get(..origin.len()).is_some_and(|p| p.eq_ignore_ascii_case(origin))
}

/// Page interne de confiance (servie par notre protocole `nyx`) ?
pub fn is_internal(url: &str) -> bool {
    has_origin(url, INTERNAL_ORIGIN)
}

/// Page interne dont le contenu est écrit par Nyx : seules celles-ci
/// peuvent demander une action interne. La page de lecture est servie par
/// le protocole `nyx` mais affiche le texte et les liens d'un site : elle
/// est traitée comme une page web.
pub fn is_trusted(url: &str) -> bool {
    is_internal(url) && !is_reader(url)
}

/// Page de lecture (`https://nyx.localhost/lecture…`) ?
pub fn is_reader(url: &str) -> bool {
    is_internal(url)
        && url[INTERNAL_ORIGIN.len()..]
            .split(['?', '#'])
            .next()
            .is_some_and(|p| p.trim_end_matches('/').eq_ignore_ascii_case(crate::reader::READER_PATH))
}

/// URL issue du chrome ?
pub fn is_chrome(url: &str) -> bool {
    has_origin(url, CHROME_ORIGIN)
}

/// URL moteur → URL politique : `https://nyx.localhost/x` → `nyx://x`.
pub fn to_policy_url(url: &str) -> Cow<'_, str> {
    if is_internal(url) {
        Cow::Owned(format!("nyx://{}", &url[INTERNAL_ORIGIN.len()..]))
    } else {
        Cow::Borrowed(url)
    }
}

/// URL politique → URL moteur : `nyx://x` → `https://nyx.localhost/x`.
pub fn to_engine_url(url: &str) -> Cow<'_, str> {
    const NYX: &str = "nyx://";
    if has_origin(url, NYX) {
        Cow::Owned(format!("{INTERNAL_ORIGIN}{}", &url[NYX.len()..]))
    } else {
        Cow::Borrowed(url)
    }
}

/// `true` pour la page Nouvel onglet (avec ou sans `/newtab`, query, ancre).
pub fn is_newtab(url: &str) -> bool {
    if !is_internal(url) {
        return false;
    }
    let path = url[INTERNAL_ORIGIN.len()..].split(['?', '#']).next().unwrap_or("");
    matches!(path, "" | "newtab" | "newtab/")
}

/// URL affichée dans la barre d'adresse : vide pour Nouvel onglet (le
/// placeholder s'affiche), adresse demandée pour la page « hors ligne »,
/// `nyx://…` pour les autres pages internes.
pub fn display_url(url: &str) -> String {
    if is_newtab(url) || url == "about:blank" {
        String::new()
    } else if let Some(target) = crate::hors_ligne::target_of(url) {
        target
    } else {
        to_policy_url(url).into_owned()
    }
}

/// Saisie de la barre d'adresse → URL moteur à charger, ou `None` si la
/// saisie n'est pas navigable (vide, `file://`…). Moteur de recherche des
/// réglages de l'utilisateur.
pub fn resolve_address(text: &str, settings: &AppSettings) -> Option<String> {
    let resolved = url::resolve_input(text, settings);
    url::is_navigable(&resolved).then(|| to_engine_url(&resolved).into_owned())
}

/// Page d'accueil des réglages (URL moteur) ; Nouvel onglet si absente ou
/// non navigable.
pub fn home_url(settings: &AppSettings) -> String {
    let home = settings.home_url.trim();
    if home.is_empty() || !url::is_navigable(home) {
        return NEWTAB_URL.to_string();
    }
    to_engine_url(home).into_owned()
}

/// Verdict → action interne (les autres verdicts ne sont pas des actions).
fn action_of(verdict: Verdict, policy_url: &str) -> Option<Action> {
    Some(match verdict {
        Verdict::ApplySettings => Action::Apply(policy_url.to_string()),
        Verdict::MoveBookmark => Action::MoveBookmark(policy_url.to_string()),
        Verdict::ClearHistory => Action::ClearHistory,
        Verdict::ImportChrome => Action::ImportChrome(policy_url.to_string()),
        Verdict::ImportCapsule => Action::ImportCapsule,
        Verdict::MasterPassword(op) => Action::MasterPassword(op),
        Verdict::Devices => Action::Devices(policy_url.to_string()),
        _ => return None,
    })
}

/// Action interne demandée par `target` depuis la page `current` (canal
/// natif des pages internes) — `None` si ce n'est pas une action autorisée.
pub fn internal_action(target: &str, current: &str, guard: &NyxGuard) -> Option<Action> {
    if let Some(nav) = local_decide(&to_engine_url(target), current) {
        return match nav {
            Nav::Action(action) => Some(action),
            _ => None,
        };
    }
    let policy = to_policy_url(target);
    if url::scheme_of(&policy).as_deref() != Some("nyx") {
        return None;
    }
    action_of(security::decide(&policy, is_trusted(current), guard), &policy)
}

/// Décide d'une navigation de contenu (`target`) depuis la page `current`.
/// Toute la politique vit dans `nyx_core::security::decide` ; ici on ne fait
/// que traduire le verdict.
pub fn decide(target: &str, current: &str, guard: &NyxGuard) -> Nav {
    if let Some(nav) = local_decide(target, current) {
        return nav;
    }
    let policy = to_policy_url(target);
    match security::decide(&policy, is_trusted(current), guard) {
        Verdict::Allow => Nav::Allow,
        Verdict::Block | Verdict::BlockFileAccess => Nav::Deny,
        // Page interne : servie telle quelle à son URL canonique, sinon
        // redirigée vers elle (`nyx://settings`, `/settingsX`…).
        Verdict::Load(page) => {
            let canonical = page_url(&page);
            let path = target.split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
            let exact = path.eq_ignore_ascii_case(canonical) || (page == Page::NewTab && is_newtab(target));
            if exact {
                Nav::Allow
            } else {
                Nav::Redirect(canonical)
            }
        }
        verdict => action_of(verdict, &policy).map_or(Nav::Deny, Nav::Action),
    }
}

/// Navigation principale d'un onglet. Comme [`decide`], mais une action
/// interne n'est exécutée que si la navigation précédente autorisée
/// (`last_target`) était elle-même interne : une redirection HTTP depuis un
/// site (lien de l'historique → `evil.com` → 302 `…/history/clear`) arrive
/// alors que la page engagée est encore interne, sans en venir.
pub fn decide_main(target: &str, current: &str, last_target: &str, guard: &NyxGuard) -> Nav {
    match decide(target, current, guard) {
        Nav::Action(_) if !is_trusted(last_target) => Nav::Deny,
        nav => nav,
    }
}

/// Le chrome ne quitte jamais sa propre origine.
pub fn chrome_may_navigate(target: &str) -> bool {
    is_chrome(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g() -> NyxGuard {
        NyxGuard::new()
    }

    #[test]
    fn origin_mapping_round_trips() {
        assert_eq!(to_policy_url("https://nyx.localhost/newtab"), "nyx://newtab");
        assert_eq!(to_policy_url("HTTPS://NYX.LOCALHOST/apply?x=1"), "nyx://apply?x=1");
        assert_eq!(to_policy_url("https://nyx.localhost.evil.com/"), "https://nyx.localhost.evil.com/");
        assert_eq!(to_policy_url("http://nyx.localhost/newtab"), "http://nyx.localhost/newtab");
        assert_eq!(to_engine_url("nyx://newtab"), NEWTAB_URL);
        assert_eq!(to_engine_url("NYX://settings"), "https://nyx.localhost/settings");
        assert_eq!(to_engine_url("https://a.b/"), "https://a.b/");
        assert_eq!(to_engine_url("ny"), "ny");
        assert_eq!(to_policy_url(""), "");
    }

    #[test]
    fn newtab_detection() {
        assert!(is_newtab(NEWTAB_URL));
        assert!(is_newtab("https://nyx.localhost/"));
        assert!(is_newtab("https://nyx.localhost/newtab?q=1#x"));
        assert!(!is_newtab("https://nyx.localhost/settings"));
        assert!(!is_newtab("https://example.com/newtab"));
        assert_eq!(display_url(NEWTAB_URL), "");
        assert_eq!(display_url("about:blank"), "");
        assert_eq!(display_url("https://nyx.localhost/history"), "nyx://history");
        assert_eq!(display_url("https://a.b/c"), "https://a.b/c");
        // Page « hors ligne » : l'adresse demandée reste dans la barre.
        assert_eq!(display_url("https://nyx.localhost/hors-ligne?c=7&u=https%3A%2F%2Fa.lat%2Fx"), "https://a.lat/x");
        assert_eq!(display_url("https://nyx.localhost/hors-ligne"), "nyx://hors-ligne");
        let g = NyxGuard::default();
        assert_eq!(decide("https://nyx.localhost/hors-ligne?c=7", "https://a.lat/", &g), Nav::Allow);
    }

    #[test]
    fn address_bar() {
        let s = AppSettings::default();
        assert_eq!(resolve_address("github.com", &s).as_deref(), Some("https://github.com"));
        assert_eq!(resolve_address("nyx://newtab", &s).as_deref(), Some(NEWTAB_URL));
        assert_eq!(resolve_address("nyx://settings", &s).as_deref(), Some(SETTINGS_URL));
        assert!(resolve_address("rust async", &s).is_some_and(|u| u.starts_with("https://duckduckgo.com/")));
        assert_eq!(resolve_address("file:///C:/Windows/win.ini", &s), None);
        assert_eq!(resolve_address("   ", &s), None);
        assert!(resolve_address("javascript:alert(1)", &s).is_some_and(|u| u.contains("duckduckgo.com")));
        let brave = AppSettings { search_engine: nyx_core::state::settings::SearchEngine::Brave, ..AppSettings::default() };
        assert!(resolve_address("rust", &brave).is_some_and(|u| u.starts_with("https://search.brave.com/")));
    }

    #[test]
    fn home_page() {
        let mut s = AppSettings::default();
        assert_eq!(home_url(&s), NEWTAB_URL);
        s.home_url = "https://exemple.fr/".into();
        assert_eq!(home_url(&s), "https://exemple.fr/");
        s.home_url = "nyx://bookmarks".into();
        assert_eq!(home_url(&s), BOOKMARKS_URL);
        s.home_url = "javascript:alert(1)".into();
        assert_eq!(home_url(&s), NEWTAB_URL);
        s.home_url = String::new();
        assert_eq!(home_url(&s), NEWTAB_URL);
    }

    #[test]
    fn content_navigation() {
        let remote = "https://example.com/";
        assert_eq!(decide("https://rust-lang.org/", remote, &g()), Nav::Allow);
        assert_eq!(decide("https://rust-lang.org/", NEWTAB_URL, &g()), Nav::Allow);
        // Première navigation d'une WebView neuve (page courante vide).
        assert_eq!(decide(NEWTAB_URL, "", &g()), Nav::Allow);
        assert_eq!(decide("about:blank", "", &g()), Nav::Allow);
        // Pages internes servies à leur URL canonique (lecture seule : un
        // lien depuis le web est permis, comme sur le desktop).
        assert_eq!(decide(SETTINGS_URL, remote, &g()), Nav::Allow);
        assert_eq!(decide("https://nyx.localhost/history/", remote, &g()), Nav::Allow);
        assert_eq!(decide(BOOKMARKS_URL, NEWTAB_URL, &g()), Nav::Allow);
        assert_eq!(decide("nyx://bookmarks", remote, &g()), Nav::Redirect(BOOKMARKS_URL));
        assert_eq!(decide("https://nyx.localhost/settingsX", remote, &g()), Nav::Redirect(SETTINGS_URL));
        assert_eq!(decide("https://nyx.localhost/wat", remote, &g()), Nav::Redirect(NEWTAB_URL));
        // Pub / tracker en navigation principale : refusé par la politique.
        assert_eq!(decide("https://ad.doubleclick.net/x", remote, &g()), Nav::Deny);
    }

    #[test]
    fn security_boundaries() {
        let remote = "https://evil.example/";
        // file:// jamais depuis le web.
        assert_eq!(decide("file:///C:/Users/me/.ssh/id_rsa", remote, &g()), Nav::Deny);
        assert_eq!(decide("FILE:///C:/Windows/System32/config", remote, &g()), Nav::Deny);
        // Actions internes : refusées depuis le web…
        for action in ["apply?adblock=false", "move?idx=0", "history/clear", "import/chrome", "import/capsule"] {
            assert_eq!(decide(&format!("nyx://{action}"), remote, &g()), Nav::Deny, "{action}");
            assert_eq!(decide(&format!("{INTERNAL_ORIGIN}{action}"), remote, &g()), Nav::Deny, "{action}");
            assert_eq!(decide(&format!("{INTERNAL_ORIGIN}{action}"), "", &g()), Nav::Deny, "{action}");
            assert_eq!(internal_action(&format!("nyx://{action}"), remote, &g()), None, "{action}");
            // … exécutées depuis une page interne.
            assert!(matches!(decide(&format!("{INTERNAL_ORIGIN}{action}"), HISTORY_URL, &g()), Nav::Action(_)), "{action}");
        }
        assert_eq!(decide(HISTORY_CLEAR_URL, HISTORY_URL, &g()), Nav::Action(Action::ClearHistory));
        // Page de lecture : contenu d'un site, jamais « de confiance ».
        let reader = "https://nyx.localhost/lecture?a=0123456789abcdef0123456789abcdef";
        assert!(is_reader(reader) && is_reader("HTTPS://NYX.LOCALHOST/Lecture/#x") && !is_reader(SETTINGS_URL));
        assert!(is_internal(reader) && !is_trusted(reader) && is_trusted(SETTINGS_URL));
        assert_eq!(decide(reader, remote, &g()), Nav::Allow, "page de lecture : ouverte depuis l'onglet");
        for action in ["apply?adblock=false", "history/clear", "import/passwords", "update/check", "coffre/export", "guard/tld-reset"] {
            assert_eq!(decide(&format!("{INTERNAL_ORIGIN}{action}"), reader, &g()), Nav::Deny, "{action}");
            assert_eq!(internal_action(&format!("nyx://{action}"), reader, &g()), None, "{action}");
        }
        assert_eq!(decide_main(HISTORY_CLEAR_URL, HISTORY_URL, reader, &g()), Nav::Deny);
        // Réglages du contenu : depuis les Paramètres seulement.
        let mode = "https://nyx.localhost/confort/raccourcis?mode=off";
        assert!(matches!(decide(mode, SETTINGS_URL, &g()), Nav::Action(Action::Confort(_))));
        for from in [remote, reader, ""] {
            assert_eq!(decide(mode, from, &g()), Nav::Deny, "{from}");
        }
        assert_eq!(decide("https://nyx.localhost/confort/raccourcis?mode=x", SETTINGS_URL, &g()), Nav::Deny);
        // Téléchargements de Nyx : page lisible, actions depuis une page interne seulement.
        let dl = crate::telechargements::PAGE;
        assert_eq!(decide(dl, remote, &g()), Nav::Allow);
        let show = "https://nyx.localhost/telechargements/dossier?id=3";
        assert_eq!(decide(show, dl, &g()), Nav::Action(Action::Telechargements(crate::telechargements::Op::Show(3))));
        let cancel = "https://nyx.localhost/telechargements/annuler?id=3";
        assert_eq!(decide(cancel, dl, &g()), Nav::Action(Action::Telechargements(crate::telechargements::Op::Cancel(3))));
        for from in [remote, reader, ""] {
            assert_eq!(decide(show, from, &g()), Nav::Deny, "{from}");
            assert_eq!(decide(cancel, from, &g()), Nav::Deny, "{from}");
        }
        assert_eq!(decide("https://nyx.localhost/telechargements/annuler?id=x", dl, &g()), Nav::Deny);
        // Journal de diagnostic : pages lisibles, actions depuis une page interne seulement.
        assert_eq!(decide(crate::diagnostic::VIEW_URL, remote, &g()), Nav::Allow);
        assert_eq!(decide(crate::diagnostic::EXPORT_URL, SETTINGS_URL, &g()), Nav::Allow);
        let clear = "https://nyx.localhost/journal/effacer";
        assert!(matches!(decide(clear, crate::diagnostic::VIEW_URL, &g()), Nav::Action(Action::Journal(_))));
        for from in [remote, reader, ""] {
            assert_eq!(decide(clear, from, &g()), Nav::Deny, "{from}");
        }
        assert!(matches!(internal_action("nyx://journal/detaille?on=1", SETTINGS_URL, &g()), Some(Action::Journal(_))));
        assert_eq!(
            decide("https://nyx.localhost/move?idx=1&to=A", BOOKMARKS_URL, &g()),
            Nav::Action(Action::MoveBookmark("nyx://move?idx=1&to=A".into()))
        );
        assert_eq!(internal_action("nyx://import/capsule", SETTINGS_URL, &g()), Some(Action::ImportCapsule));
        assert_eq!(internal_action("nyx://import/passwords", SETTINGS_URL, &g()), Some(Action::ImportPasswords));
        assert_eq!(
            internal_action("nyx://devices/revoke?id=ab", SETTINGS_URL, &g()),
            Some(Action::Devices("nyx://devices/revoke?id=ab".into()))
        );
        assert_eq!(internal_action("nyx://devices/pair", "https://evil.com/", &g()), None);
        assert_eq!(internal_action("https://example.com/", SETTINGS_URL, &g()), None);
        assert_eq!(internal_action("nyx://settings", SETTINGS_URL, &g()), None);
        // Un sous-domaine piège n'est pas « interne ».
        assert!(!is_internal("https://nyx.localhost.evil.com/newtab"));
        assert!(!is_internal("https://nyx.localhostevil.com/"));
    }

    #[test]
    fn redirected_actions_are_denied() {
        // Clic direct sur « Tout effacer » : précédente navigation = la page.
        assert_eq!(decide_main(HISTORY_CLEAR_URL, HISTORY_URL, HISTORY_URL, &g()), Nav::Action(Action::ClearHistory));
        // Lien vers un site qui redirige vers l'action : refusé.
        assert_eq!(decide_main(HISTORY_CLEAR_URL, HISTORY_URL, "https://evil.example/r", &g()), Nav::Deny);
        assert_eq!(decide_main("https://nyx.localhost/apply?adblock=false", SETTINGS_URL, "", &g()), Nav::Deny);
        // Le reste est inchangé.
        assert_eq!(decide_main("https://a.org/", HISTORY_URL, "https://evil.example/", &g()), Nav::Allow);
        assert_eq!(decide_main("nyx://settings", "", "", &g()), Nav::Redirect(SETTINGS_URL));
    }

    #[test]
    fn import_browsers_is_internal_only() {
        let url = format!("{INTERNAL_ORIGIN}import/browsers");
        assert_eq!(decide(&url, SETTINGS_URL, &g()), Nav::Action(Action::ImportBrowsers));
        assert_eq!(internal_action("nyx://import/browsers", SETTINGS_URL, &g()), Some(Action::ImportBrowsers));
        let reader = "https://nyx.localhost/lecture?a=0123456789abcdef0123456789abcdef";
        for from in ["https://evil.example/", reader, ""] {
            assert_eq!(decide(&url, from, &g()), Nav::Deny, "{from}");
            assert_eq!(internal_action("nyx://import/browsers", from, &g()), None, "{from}");
        }
    }

    #[test]
    fn reglages_are_internal_only() {
        use crate::reglages::ReglagesOp;
        let search = "nyx://reglages/chercher?n=1&q=mdp";
        assert_eq!(
            internal_action(search, SETTINGS_URL, &g()),
            Some(Action::Reglages(ReglagesOp::Chercher { n: 1, q: "mdp".into() }))
        );
        let passwords = crate::reglages::PASSWORDS_URL;
        assert_eq!(decide(passwords, SETTINGS_URL, &g()), Nav::Allow);
        assert_eq!(decide(&format!("{passwords}#p3"), passwords, &g()), Nav::Allow, "rechargement");
        let reader = "https://nyx.localhost/lecture?a=0123456789abcdef0123456789abcdef";
        for from in ["https://evil.example/", reader, ""] {
            assert_eq!(internal_action(search, from, &g()), None, "{from}");
            assert_eq!(decide(&format!("{INTERNAL_ORIGIN}reglages/splash?v=maree"), from, &g()), Nav::Deny, "{from}");
            assert_eq!(decide(passwords, from, &g()), Nav::Deny, "page des mots de passe depuis {from}");
        }
    }

    #[test]
    fn import_passwords_is_internal_only() {
        let remote = "https://evil.example/";
        let url = format!("{INTERNAL_ORIGIN}import/passwords");
        assert_eq!(decide(&url, SETTINGS_URL, &g()), Nav::Action(Action::ImportPasswords));
        assert_eq!(decide(&url, remote, &g()), Nav::Deny);
        assert_eq!(decide(&url, "", &g()), Nav::Deny);
        assert_eq!(internal_action("nyx://import/passwords", remote, &g()), None);
        assert!(!matches!(decide("nyx://import/passwords", remote, &g()), Nav::Action(_)));
    }

    #[test]
    fn update_actions_are_internal_only() {
        use crate::update::UpdateOp;
        let remote = "https://evil.example/";
        assert_eq!(internal_action("nyx://update/check", SETTINGS_URL, &g()), Some(Action::Update(UpdateOp::Check)));
        assert_eq!(
            internal_action("nyx://update/auto?on=0", SETTINGS_URL, &g()),
            Some(Action::Update(UpdateOp::Auto(false)))
        );
        assert_eq!(
            decide_main("https://nyx.localhost/update/install", SETTINGS_URL, SETTINGS_URL, &g()),
            Nav::Action(Action::Update(UpdateOp::Install))
        );
        for op in ["update/check", "update/install", "update/auto?on=1"] {
            assert_eq!(internal_action(&format!("nyx://{op}"), remote, &g()), None, "{op}");
            assert_eq!(decide(&format!("{INTERNAL_ORIGIN}{op}"), remote, &g()), Nav::Deny, "{op}");
            assert_eq!(decide(&format!("{INTERNAL_ORIGIN}{op}"), "", &g()), Nav::Deny, "{op}");
            assert_eq!(decide_main(&format!("{INTERNAL_ORIGIN}{op}"), SETTINGS_URL, remote, &g()), Nav::Deny, "{op}");
        }
        assert_eq!(decide("https://nyx.localhost/update/run", SETTINGS_URL, &g()), Nav::Deny);
        assert_eq!(internal_action("nyx://update/auto?on=x", SETTINGS_URL, &g()), None);
    }

    #[test]
    fn tab_settings_are_internal_only() {
        use crate::session::TabsOp;
        let remote = "https://evil.example/";
        assert_eq!(
            internal_action("nyx://onglets/restore?on=0", SETTINGS_URL, &g()),
            Some(Action::Onglets(TabsOp::Restore(false)))
        );
        assert_eq!(
            internal_action("nyx://onglets/remote?on=1", SETTINGS_URL, &g()),
            Some(Action::Onglets(TabsOp::Remote(true)))
        );
        for op in ["onglets/restore?on=1", "onglets/remote?on=1"] {
            assert_eq!(internal_action(&format!("nyx://{op}"), remote, &g()), None, "{op}");
            assert_eq!(decide(&format!("{INTERNAL_ORIGIN}{op}"), remote, &g()), Nav::Deny, "{op}");
            assert_eq!(decide_main(&format!("{INTERNAL_ORIGIN}{op}"), SETTINGS_URL, remote, &g()), Nav::Deny, "{op}");
        }
        assert_eq!(internal_action("nyx://onglets/remote?on=oui", SETTINGS_URL, &g()), None);
    }

    #[test]
    fn viewer_pages_and_console_clear() {
        let remote = "https://evil.example/";
        let console = "https://nyx.localhost/console?tab=3&level=all";
        assert_eq!(decide(&source_url(3), remote, &g()), Nav::Allow);
        assert_eq!(decide(console, NEWTAB_URL, &g()), Nav::Allow);
        assert_eq!(decide("https://nyx.localhost/source/?tab=1#x", "", &g()), Nav::Allow);
        let clear = "https://nyx.localhost/console/clear?tab=3&level=errors";
        assert_eq!(decide_main(clear, console, console, &g()), Nav::Action(Action::ClearConsole(3, Filter::Errors)));
        // Depuis le web, ou redirigé depuis le web : refusé.
        assert_eq!(decide(clear, remote, &g()), Nav::Deny);
        assert_eq!(decide_main(clear, console, remote, &g()), Nav::Deny);
        assert_eq!(decide("https://nyx.localhost/console/clear?tab=x", console, &g()), Nav::Deny);
        assert_eq!(
            internal_action("nyx://console/clear?tab=7", console, &g()),
            Some(Action::ClearConsole(7, Filter::All))
        );
        assert_eq!(internal_action("nyx://console/clear?tab=7", remote, &g()), None);
        assert_eq!(internal_action("nyx://source?tab=7", console, &g()), None, "page, pas action");
        // Les sous-chemins inconnus suivent la politique commune.
        assert_eq!(decide("https://nyx.localhost/sourcex", remote, &g()), Nav::Redirect(NEWTAB_URL));
        assert!(!is_internal("https://nyx.localhost.evil.com/source?tab=1"));
        assert_eq!(query_param("tab=1&level=errors", "level"), Some("errors"));
        assert_eq!(query_param("xtab=1", "tab"), None);
        assert_eq!(tab_param("tab=-1"), None);
    }

    #[test]
    fn guard_alert_links() {
        let page = "https://nyx.localhost/nyxguard/blocked?k=lookalike&u=x";
        let settings = SETTINGS_URL;
        let remote = "https://evil.example/";
        assert_eq!(decide(page, remote, &g()), Nav::Allow, "page d'alerte servie");
        let go = "https://nyx.localhost/nyxguard/proceed?k=lookalike&u=https%3A%2F%2Fpaypa1.com%2Fa%3Fb%3D1";
        assert_eq!(
            decide_main(go, page, page, &g()),
            Nav::Action(Action::GuardProceed { url: "https://paypa1.com/a?b=1".into(), http: false })
        );
        let http = "https://nyx.localhost/nyxguard/proceed?k=http&u=http%3A%2F%2Fold.example%2F";
        assert_eq!(decide_main(http, page, page, &g()), Nav::Action(Action::GuardProceed { url: "http://old.example/".into(), http: true }));
        // Hors de la page d'alerte, ou vers autre chose que le web : refusé.
        assert_eq!(decide(go, remote, &g()), Nav::Deny);
        assert_eq!(decide(go, settings, &g()), Nav::Deny);
        assert_eq!(decide("https://nyx.localhost/nyxguard/proceed?u=javascript%3Aalert(1)", page, &g()), Nav::Deny);
        assert_eq!(decide("https://nyx.localhost/nyxguard/countries", page, &g()), Nav::Redirect(COUNTRIES_URL));
        assert_eq!(decide("https://nyx.localhost/nyxguard/countries", remote, &g()), Nav::Deny);
        // Pays bloqués : réglage depuis une page interne seulement.
        assert_eq!(internal_action("nyx://guard/tld?t=xn--p1ai&on=1", settings, &g()), Some(Action::BlockedTld("xn--p1ai".into(), true)));
        assert_eq!(internal_action("nyx://guard/tld?t=ru&on=0", settings, &g()), Some(Action::BlockedTld("ru".into(), false)));
        assert_eq!(internal_action("nyx://guard/tld-reset", settings, &g()), Some(Action::BlockedTldsReset));
        assert_eq!(internal_action("nyx://guard/tld?t=ru&on=0", remote, &g()), None);
        assert_eq!(decide("https://nyx.localhost/guard/tld?t=ru&on=0", remote, &g()), Nav::Deny);
    }

    #[test]
    fn bouclier_actions_and_report() {
        use crate::bouclier::BouclierOp;
        use nyx_core::filter_lists::Level;
        let settings = SETTINGS_URL;
        let remote = "https://evil.example/";
        assert_eq!(internal_action("nyx://bouclier/niveau?v=strict", settings, &g()), Some(Action::Bouclier(BouclierOp::Level(Level::Strict))));
        assert_eq!(internal_action("nyx://bouclier/listes", settings, &g()), Some(Action::Bouclier(BouclierOp::UpdateLists)));
        assert_eq!(internal_action("nyx://bouclier/sites/tout", settings, &g()), Some(Action::Bouclier(BouclierOp::AllowClear)));
        // Depuis une page distante : jamais.
        assert_eq!(internal_action("nyx://bouclier/sites/tout", remote, &g()), None);
        assert_eq!(decide("https://nyx.localhost/bouclier/economie?on=1", remote, &g()), Nav::Deny);
        assert_eq!(decide("https://nyx.localhost/bouclier/inconnu", settings, &g()), Nav::Deny);
        // Note « Signaler un problème » : servie depuis partout (texte seulement).
        assert_eq!(decide("https://nyx.localhost/nyxguard/report?u=x&n=1", remote, &g()), Nav::Allow);
    }

    #[test]
    fn chrome_is_pinned() {
        assert!(chrome_may_navigate(CHROME_URL));
        assert!(!chrome_may_navigate("https://example.com/"));
        assert!(!chrome_may_navigate(NEWTAB_URL));
        assert!(!chrome_may_navigate("https://nyxui.localhost.evil.com/"));
        assert!(!chrome_may_navigate("about:blank"));
    }
}
