//! Protocoles personnalisés — routage pur (testé sur l'hôte) + adaptation
//! `http::Response` pour wry (Windows uniquement).
//!
//! • `nyx`   → pages internes de contenu (`https://nyx.localhost/…`) ;
//! • `nyxui` → le chrome (`https://nyxui.localhost/…`), enregistré sur la
//!   seule WebView du chrome.
//!
//! wry intercepte tout `https://<protocole>.*` : on ne sert donc que l'hôte
//! exact `localhost`, le reste reçoit un 404. Les pages qui lisent le coffre
//! (réglages, favoris, historique) sont des [`Route::Dynamic`] : rendues par
//! l'app sur le thread UI (protocole asynchrone de wry).

use std::borrow::Cow;
use std::sync::LazyLock;

use nyx_core::security::Page;
use nyx_core::{newtab_assets, theme};

use crate::console::Filter;
use crate::tabs::TabId;
use crate::{chrome, nav};

const NEWTAB_TEMPLATE: &str = include_str!("../../../assets/newtab.html");
/// Page d'alerte NyxGuard, partagée avec Android.
const BLOCKED_TEMPLATE: &str = include_str!("../../../assets/nyxguard/blocked.html");

static NEWTAB: LazyLock<String> = LazyLock::new(|| theme::render_page(NEWTAB_TEMPLATE));
static BLOCKED: LazyLock<String> = LazyLock::new(|| theme::render_page(BLOCKED_TEMPLATE));
/// Note « Signaler un problème » (NyxGuard, Windows).
static REPORT: LazyLock<String> = LazyLock::new(|| theme::render_page(crate::bouclier::REPORT_HTML));
static CHROME_INDEX: LazyLock<String> = LazyLock::new(|| theme::render_page(chrome::INDEX_HTML));

/// CSP du chrome : uniquement ses propres fichiers (+ la palette inline).
const CHROME_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
                          img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// CSP des pages internes dynamiques : aucun accès réseau, scripts inline
/// des gabarits seulement, jamais intégrables dans un cadre.
pub const PAGE_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
                            img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Réponse d'un protocole interne, indépendante de la crate `http`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub status: u16,
    pub mime: &'static str,
    pub csp: Option<&'static str>,
    pub body: Cow<'static, str>,
}

impl Asset {
    fn ok(mime: &'static str, body: &'static str) -> Self {
        Self { status: 200, mime, csp: None, body: Cow::Borrowed(body) }
    }

    /// Page interne rendue dynamiquement.
    pub fn page(html: String) -> Self {
        Self::page_with_csp(html, PAGE_CSP)
    }

    /// Page interne avec sa propre CSP (visualiseurs : plus stricte).
    pub fn page_with_csp(html: String, csp: &'static str) -> Self {
        Self { status: 200, mime: "text/html; charset=utf-8", csp: Some(csp), body: Cow::Owned(html) }
    }

    pub fn not_found() -> Self {
        Self { status: 404, mime: "text/plain; charset=utf-8", csp: None, body: Cow::Borrowed("Introuvable") }
    }
}

/// Page rendue par l'app (thread UI).
#[derive(Debug, PartialEq, Eq)]
pub enum Dynamic {
    /// Page commune lisant le coffre (réglages, favoris, historique).
    Page(Page),
    /// Instantané du DOM de l'onglet (`nyx://source?tab=n`).
    Source(TabId),
    /// Console en lecture seule de l'onglet (`nyx://console?tab=n&level=…`).
    Console(TabId, Filter),
    /// Page de lecture (`nyx://lecture?a=<jeton>` ; jeton vide si invalide).
    Reader(String),
    /// « Mots de passe » (`nyx://motsdepasse`) : sites et noms
    /// d'utilisateur du coffre, jamais les secrets.
    Passwords,
    /// Téléchargements de la session (`nyx://telechargements`), à la place
    /// du panneau d'Edge.
    Downloads,
}

/// Routage du protocole `nyx`.
#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    /// Réponse immédiate (Nouvel onglet, 404).
    Static(Asset),
    /// Page rendue par l'app.
    Dynamic(Dynamic),
}

/// Protocole `nyx` : pages internes (`query` sans le `?`).
pub fn internal_route(host: &str, path: &str, query: &str) -> Route {
    if host != "localhost" {
        return Route::Static(Asset::not_found());
    }
    // Scripts des fonds animés de la page Nouvel onglet : liste blanche
    // exacte (nyx_core::newtab_assets), jamais un chemin construit.
    if let Some(js) = newtab_assets::script(path) {
        return Route::Static(Asset::ok(newtab_assets::MIME, js));
    }
    let tab = nav::tab_param(query);
    let route = match (path.trim_end_matches('/').trim_start_matches('/'), tab) {
        ("" | "newtab", _) => return Route::Static(Asset::ok("text/html; charset=utf-8", NEWTAB.as_str())),
        // Page d'alerte NyxGuard : paramètres lus par la page elle-même
        // (insérés en texte seulement), CSP des pages internes.
        ("nyxguard/blocked", _) => {
            let mut asset = Asset::ok("text/html; charset=utf-8", BLOCKED.as_str());
            asset.csp = Some(PAGE_CSP);
            return Route::Static(asset);
        }
        // Journal de diagnostic (lignes déjà masquées, cf. `crate::diagnostic`).
        (crate::diagnostic::VIEW_PATH | crate::diagnostic::EXPORT_PATH, _) => {
            return Route::Static(Asset::page(crate::diagnostic::render(path.trim_matches('/'))));
        }
        // Page « hors ligne » (échec réseau) : rendue ici, domaine échappé.
        (crate::hors_ligne::PATH, _) => return Route::Static(Asset::page(crate::hors_ligne::render(query))),
        // Note « Signaler un problème » : même modèle (texte seulement).
        (crate::bouclier::REPORT_PATH, _) => {
            let mut asset = Asset::ok("text/html; charset=utf-8", REPORT.as_str());
            asset.csp = Some(PAGE_CSP);
            return Route::Static(asset);
        }
        ("settings", _) => Dynamic::Page(Page::Settings),
        ("bookmarks", _) => Dynamic::Page(Page::Bookmarks),
        ("history", _) => Dynamic::Page(Page::History),
        (crate::reglages::PASSWORDS_PATH, _) => Dynamic::Passwords,
        (crate::telechargements::PATH, _) => Dynamic::Downloads,
        (nav::SOURCE_PATH, Some(tab)) => Dynamic::Source(tab),
        (crate::reader::READER_PATH, _) => Dynamic::Reader(crate::reader::token_param(query)),
        (nav::CONSOLE_PATH, Some(tab)) => {
            Dynamic::Console(tab, Filter::parse(nav::query_param(query, "level").unwrap_or("")))
        }
        _ => return Route::Static(Asset::not_found()),
    };
    Route::Dynamic(route)
}

/// Protocole `nyxui` : fichiers du chrome.
pub fn chrome_asset(host: &str, path: &str) -> Asset {
    if host != "localhost" {
        return Asset::not_found();
    }
    let mut asset = match path {
        "/" | "/index.html" => Asset::ok("text/html; charset=utf-8", CHROME_INDEX.as_str()),
        "/chrome.css" => Asset::ok("text/css; charset=utf-8", chrome::CSS),
        "/chrome.js" => Asset::ok("text/javascript; charset=utf-8", chrome::JS),
        // Onglets : suggestions, vue des onglets, onglets privés, annonce.
        "/onglets.css" => Asset::ok("text/css; charset=utf-8", chrome::ONGLETS_CSS),
        "/onglets.js" => Asset::ok("text/javascript; charset=utf-8", chrome::ONGLETS_JS),
        // NyxGuard : bouclier de la barre d'adresse et sa bulle.
        "/bouclier.css" => Asset::ok("text/css; charset=utf-8", chrome::BOUCLIER_CSS),
        "/bouclier.js" => Asset::ok("text/javascript; charset=utf-8", chrome::BOUCLIER_JS),
        // Importer depuis un autre navigateur.
        "/import.css" => Asset::ok("text/css; charset=utf-8", chrome::IMPORT_CSS),
        "/import.js" => Asset::ok("text/javascript; charset=utf-8", chrome::IMPORT_JS),
        // Animation d'ouverture (calque du démarrage) : liste blanche
        // partagée, nyx_core::newtab_assets.
        "/splash.js" => Asset::ok(newtab_assets::MIME, newtab_assets::SPLASH_JS),
        "/ouverture.js" => Asset::ok("text/javascript; charset=utf-8", chrome::OUVERTURE_JS),
        // Messages de Nyx (bulles).
        "/messages.css" => Asset::ok("text/css; charset=utf-8", chrome::MESSAGES_CSS),
        "/messages.js" => Asset::ok("text/javascript; charset=utf-8", chrome::MESSAGES_JS),
        _ => return Asset::not_found(),
    };
    asset.csp = Some(CHROME_CSP);
    asset
}

/// Requête wry → (hôte, chemin, query) si GET, sinon `None` (405).
#[cfg(windows)]
pub fn target(request: &wry::http::Request<Vec<u8>>) -> Option<(String, String, String)> {
    let uri = request.uri();
    (request.method() == wry::http::Method::GET).then(|| {
        (uri.host().unwrap_or("").to_string(), uri.path().to_string(), uri.query().unwrap_or("").to_string())
    })
}

/// Adaptation wry : `Asset` → réponse HTTP.
#[cfg(windows)]
pub fn to_response(asset: Asset) -> wry::http::Response<Cow<'static, [u8]>> {
    use wry::http::{header, Response};

    let mut builder = Response::builder()
        .status(asset.status)
        .header(header::CONTENT_TYPE, asset.mime)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-store");
    if let Some(csp) = asset.csp {
        builder = builder.header(header::CONTENT_SECURITY_POLICY, csp);
    }
    let body: Cow<'static, [u8]> = match asset.body {
        Cow::Borrowed(s) => Cow::Borrowed(s.as_bytes()),
        Cow::Owned(s) => Cow::Owned(s.into_bytes()),
    };
    builder.body(body).unwrap_or_else(|_| Response::new(Cow::Borrowed(&[][..])))
}

/// Réponse 405 (méthode autre que GET).
#[cfg(windows)]
pub fn method_not_allowed() -> Asset {
    Asset { status: 405, ..Asset::not_found() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(route: Route) -> Asset {
        match route {
            Route::Static(a) => a,
            Route::Dynamic(p) => panic!("dynamique : {p:?}"),
        }
    }

    #[test]
    fn newtab_routes() {
        for path in ["/", "", "/newtab", "/newtab/"] {
            let a = body(internal_route("localhost", path, ""));
            assert_eq!(a.status, 200, "{path}");
            assert!(a.body.contains("--nyx-aurora"), "palette injectée");
            assert!(!a.body.contains("{{TOKENS}}"));
        }
        assert_eq!(body(internal_route("evil.com", "/newtab", "")).status, 404);
        assert_eq!(body(internal_route("localhost", "/../../etc/passwd", "")).status, 404);
        assert_eq!(body(internal_route("localhost", "/history/clear", "")).status, 404, "action ≠ page");
    }

    #[test]
    fn newtab_scripts_whitelist() {
        for (name, src) in newtab_assets::SCRIPTS {
            let a = body(internal_route("localhost", &format!("/newtab/{name}"), ""));
            assert_eq!((a.status, a.mime), (200, "text/javascript; charset=utf-8"), "{name}");
            assert_eq!(a.body, *src);
        }
        let page = body(internal_route("localhost", "/newtab", ""));
        assert!(page.body.contains("<script defer src=\"/newtab/core.js\">"));
        for bad in ["/newtab/../newtab", "/newtab/evil.js", "/newtab/core.js/", "/newtab/newtab/core.js", "/core.js", "/newtab/CORE.js"] {
            assert_eq!(body(internal_route("localhost", bad, "")).status, 404, "{bad}");
        }
        assert_eq!(body(internal_route("evil.com", "/newtab/core.js", "")).status, 404);
    }

    #[test]
    fn dynamic_routes() {
        assert_eq!(internal_route("localhost", "/settings", ""), Route::Dynamic(Dynamic::Page(Page::Settings)));
        assert_eq!(internal_route("localhost", "/bookmarks/", ""), Route::Dynamic(Dynamic::Page(Page::Bookmarks)));
        assert_eq!(internal_route("localhost", "/history", ""), Route::Dynamic(Dynamic::Page(Page::History)));
        assert_eq!(body(internal_route("localhost.evil", "/settings", "")).status, 404);
        assert_eq!(internal_route("localhost", "/source", "tab=4"), Route::Dynamic(Dynamic::Source(4)));
        assert_eq!(
            internal_route("localhost", "/console", "tab=2&level=warnings"),
            Route::Dynamic(Dynamic::Console(2, Filter::Warnings))
        );
        assert_eq!(internal_route("localhost", "/console", "tab=2"), Route::Dynamic(Dynamic::Console(2, Filter::All)));
        let token = "0123456789abcdef0123456789abcdef";
        assert_eq!(
            internal_route("localhost", "/lecture", &format!("a={token}")),
            Route::Dynamic(Dynamic::Reader(token.into()))
        );
        assert_eq!(internal_route("localhost", "/lecture", "a=../x"), Route::Dynamic(Dynamic::Reader(String::new())));
        for (path, query) in [("/source", ""), ("/source", "tab=x"), ("/console", "level=all"), ("/console/clear", "tab=1")] {
            assert_eq!(body(internal_route("localhost", path, query)).status, 404, "{path}?{query}");
        }
        // Journal de diagnostic : rendu immédiat, CSP des pages internes.
        for path in ["/diagnostic", "/diagnostic/export"] {
            let asset = body(internal_route("localhost", path, ""));
            assert_eq!((asset.status, asset.csp), (200, Some(PAGE_CSP)), "{path}");
        }
        let viewer = Asset::page_with_csp(String::new(), crate::source::SOURCE_CSP);
        assert_eq!(viewer.csp, Some(crate::source::SOURCE_CSP));
        let page = Asset::page("<p>x</p>".into());
        assert!(page.csp.is_some_and(|c| c.contains("default-src 'none'") && c.contains("frame-ancestors 'none'")));
    }

    #[test]
    fn chrome_routes() {
        let index = chrome_asset("localhost", "/index.html");
        assert_eq!(index.status, 200);
        assert!(index.body.contains("--nyx-surface") && !index.body.contains("{{TOKENS}}"));
        assert!(index.csp.is_some_and(|c| c.contains("default-src 'none'")));
        assert_eq!(chrome_asset("localhost", "/chrome.js").mime, "text/javascript; charset=utf-8");
        assert_eq!(chrome_asset("localhost", "/chrome.css").status, 200);
        assert_eq!(chrome_asset("localhost", "/import.js").csp, Some(CHROME_CSP));
        assert_eq!(chrome_asset("localhost", "/import.css").status, 200);
        assert_eq!(chrome_asset("localhost", "/newtab").status, 404);
        assert_eq!(chrome_asset("localhost.evil", "/").status, 404);
        assert_eq!(chrome_asset("localhost", "/bouclier.js").mime, "text/javascript; charset=utf-8");
        assert_eq!(chrome_asset("localhost", "/bouclier.css").status, 200);
        assert_eq!(chrome_asset("localhost", "/messages.js").csp, Some(CHROME_CSP));
        assert_eq!(chrome_asset("localhost", "/messages.css").mime, "text/css; charset=utf-8");
        assert!(index.body.contains("src=\"messages.js\"") && index.body.contains("href=\"messages.css\""));
        assert!(index.body.contains("src=\"bouclier.js\"") && index.body.contains("href=\"bouclier.css\""));
    }

    /// Animation d'ouverture : seuls `splash.js` (liste blanche partagée,
    /// à l'octet près) et `ouverture.js`, sur l'origine du chrome.
    #[test]
    fn splash_routes() {
        let js = chrome_asset("localhost", "/splash.js");
        assert_eq!((js.status, js.mime, js.csp), (200, newtab_assets::MIME, Some(CHROME_CSP)));
        assert_eq!(js.body, newtab_assets::SPLASH_JS);
        let index = chrome_asset("localhost", "/index.html");
        assert!(index.body.contains("<script src=\"splash.js\" defer></script>"));
        assert!(index.body.contains("<script src=\"ouverture.js\" defer></script>"));
        assert_eq!(chrome_asset("localhost", "/ouverture.js").body, chrome::OUVERTURE_JS);
        for bad in ["/splash/splash.js", "/splash.html", "/splash/splash.html", "/thumb-maree.jpg", "/splash.js/", "/SPLASH.JS"] {
            assert_eq!(chrome_asset("localhost", bad).status, 404, "{bad}");
        }
        // Côté contenu (nyx.localhost) : pas de fichier du splash.
        assert_eq!(body(internal_route("localhost", "/splash/splash.js", "")).status, 404);
    }

    /// Page « Mots de passe » rendue par l'app.
    #[test]
    fn passwords_route() {
        assert_eq!(internal_route("localhost", "/motsdepasse", ""), Route::Dynamic(Dynamic::Passwords));
        assert_eq!(internal_route("localhost", "/telechargements", ""), Route::Dynamic(Dynamic::Downloads));
        assert_eq!(internal_route("localhost", "/telechargements/dossier", "id=1"), Route::Static(Asset::not_found()));
        assert_eq!(body(internal_route("evil", "/motsdepasse", "")).status, 404);
    }

    #[test]
    fn offline_page_route() {
        let a = body(internal_route("localhost", "/hors-ligne", "c=7&u=https%3A%2F%2Fjuststreami.lat%2F"));
        assert_eq!((a.status, a.csp), (200, Some(PAGE_CSP)));
        assert!(a.body.contains("Ce site ne répond pas depuis ta connexion") && a.body.contains("juststreami.lat"));
        assert_eq!(body(internal_route("evil", "/hors-ligne", "c=7")).status, 404);
    }

    #[test]
    fn report_note_is_static_text() {
        let a = body(internal_route("localhost", "/nyxguard/report", "u=https%3A%2F%2Fa.example%2F&n=3"));
        assert_eq!((a.status, a.csp), (200, Some(PAGE_CSP)));
        assert!(a.body.contains("Signaler un problème") && !a.body.contains("{{TOKENS}}"));
    }
}
