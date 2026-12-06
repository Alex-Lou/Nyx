//! Page « hors ligne » de Nyx (`nyx://hors-ligne?c=<code>&u=<adresse>`) —
//! pur, testé sur l'hôte.
//!
//! Remplace la page d'erreur réseau d'Edge/WebView2 (« Hmmm… impossible
//! d'accéder à cette page ») quand la navigation PRINCIPALE d'un onglet
//! échoue : délai dépassé, connexion refusée ou réinitialisée, nom
//! introuvable, pas d'internet, réponse illisible. Ni les iframes (leurs
//! échecs ne passent pas par `NavigationCompleted`), ni les annulations
//! (Nyx, NyxGuard, l'utilisateur), ni les téléchargements (WebView2 les
//! termine en « connexion interrompue »), ni les certificats (page d'Edge
//! dédiée, inchangée), ni la tentative `https://` de HTTPS d'abord (page
//! NyxGuard « pas de connexion chiffrée », `TabGuard::https_failed`).
//!
//! Historique : l'échec laisse une entrée (l'adresse visée, page d'Edge),
//! la page Nyx s'ajoute après elle. Pour que « Retour » ne retombe pas sur
//! l'échec (nouvelle attente, puis de nouveau cette page), la navigation
//! « Retour » de cette page vers l'adresse en échec est annulée et remplacée
//! par un saut deux entrées en arrière ([`back_step`]) ; « Réessayer » et
//! « Actualiser » rechargent l'entrée en échec elle-même ([`retry_step`]),
//! sans empiler de nouvelle entrée. Exécution : `webview2` (protocole
//! DevTools `Page.getNavigationHistory` / `Page.navigateToHistoryEntry`,
//! aucune évaluation de script).
//!
//! L'adresse affichée vient du réseau : seul le domaine est montré, échappé
//! (`html_escape`) ; la barre d'adresse montre l'adresse demandée
//! ([`crate::nav::display_url`]).

use nyx_core::theme;
use nyx_core::url::{self, form_decode, form_encode, html_escape};

use crate::guard::NavKind;
use crate::nav;

/// Chemin de la page (protocole `nyx`).
pub const PATH: &str = "hors-ligne";
/// URL moteur de la page.
pub const PAGE: &str = "https://nyx.localhost/hors-ligne";

/// Situation montrée, d'après `COREWEBVIEW2_WEB_ERROR_STATUS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    /// Délai dépassé, serveur injoignable, connexion refusée / réinitialisée.
    Unreachable,
    /// Nom d'hôte introuvable (DNS).
    NotFound,
    /// Pas de connexion internet.
    Offline,
    /// Réponse illisible, redirection en échec, erreur inattendue.
    Broken,
}

/// Page Nyx pour cet échec de navigation principale, `None` : laisser
/// WebView2 faire (certificats, annulation, téléchargement, inconnu,
/// authentification).
pub fn case_of(status: i32) -> Option<Case> {
    match status {
        6 | 7 | 10 | 12 => Some(Case::Unreachable),
        13 => Some(Case::NotFound),
        11 => Some(Case::Offline),
        8 | 15 | 16 => Some(Case::Broken),
        // 0 inconnu (réponses 204…), 1 à 5 certificats, 9 connexion
        // interrompue (navigation devenue téléchargement), 14 annulée,
        // 17-18 identifiants : pas de page Nyx.
        _ => None,
    }
}

/// Nom WebView2 du code (`COREWEBVIEW2_WEB_ERROR_STATUS_…`).
pub fn status_name(status: i32) -> &'static str {
    match status {
        1 => "COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT",
        2 => "COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED",
        3 => "COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS",
        4 => "COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED",
        5 => "COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID",
        6 => "COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE",
        7 => "COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT",
        8 => "COREWEBVIEW2_WEB_ERROR_STATUS_ERROR_HTTP_INVALID_SERVER_RESPONSE",
        9 => "COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED",
        10 => "COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET",
        11 => "COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED",
        12 => "COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT",
        13 => "COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED",
        14 => "COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED",
        15 => "COREWEBVIEW2_WEB_ERROR_STATUS_REDIRECT_FAILED",
        16 => "COREWEBVIEW2_WEB_ERROR_STATUS_UNEXPECTED_ERROR",
        17 => "COREWEBVIEW2_WEB_ERROR_STATUS_VALID_AUTHENTICATION_CREDENTIALS_REQUIRED",
        18 => "COREWEBVIEW2_WEB_ERROR_STATUS_VALID_PROXY_AUTHENTICATION_REQUIRED",
        _ => "COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN",
    }
}

/// Adresse web (http/https, hors pages internes) ?
fn web(target: &str) -> bool {
    matches!(url::scheme_of(target).as_deref(), Some("http" | "https")) && !nav::is_internal(target)
}

/// Page Nyx à charger après l'échec de la navigation principale vers
/// `target` (`status` : `COREWEBVIEW2_WEB_ERROR_STATUS`), ou `None`.
pub fn page_url(status: i32, target: &str) -> Option<String> {
    case_of(status)?;
    web(target).then(|| format!("{PAGE}?c={status}&u={}", form_encode(target)))
}

/// Cette page (avec ou sans paramètres) ?
pub fn is_page(u: &str) -> bool {
    u.get(..PAGE.len()).is_some_and(|p| p.eq_ignore_ascii_case(PAGE))
        && matches!(u.as_bytes().get(PAGE.len()), None | Some(b'?' | b'#'))
}

/// `(code, adresse)` d'une query de la page ; adresse vide si elle n'est
/// pas une adresse web.
fn params(query: &str) -> (i32, String) {
    let status = nav::query_param(query, "c").and_then(|c| c.parse().ok()).unwrap_or(0);
    let target = form_decode(nav::query_param(query, "u").unwrap_or(""));
    (status, if web(&target) { target } else { String::new() })
}

/// Adresse en échec portée par la page `page` (URL moteur), si c'est elle.
pub fn target_of(page: &str) -> Option<String> {
    if !is_page(page) {
        return None;
    }
    let query = page.split_once('?').map_or("", |(_, q)| q).split('#').next().unwrap_or("");
    Some(params(query).1).filter(|t| !t.is_empty())
}

// ── Textes ──────────────────────────────────────────────────────────────

/// Phrase « fournisseur internet » (délai, refus, introuvable).
pub const ISP: &str = "Souvent, c'est ton fournisseur internet qui bloque ce site (c'est courant pour le streaming). \
Nyx ne peut pas passer outre une connexion coupée par ton fournisseur.";
/// Pistes concrètes (texte brut, échappé au rendu).
pub const TIP_DNS: &str = "Active le DNS chiffré de Windows : Paramètres › Réseau et Internet › Propriétés › \
Attribution du serveur DNS › Chiffré uniquement, avec 1.1.1.1.";
pub const TIP_VPN: &str = "Une application VPN gratuite comme Cloudflare WARP (1.1.1.1) contourne aussi ce blocage.";

/// Textes d'une situation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Texts {
    pub title: &'static str,
    /// Première phrase ; `{host}` est remplacé par le domaine (échappé).
    pub lead: &'static str,
    /// Phrase « fournisseur » et pistes DNS / VPN.
    pub isp: bool,
}

/// Textes selon le code et l'hôte (réseau local : jamais de piste
/// « fournisseur »).
pub fn texts(status: i32, host: &str) -> Texts {
    let local = !host.is_empty() && url::is_local_host(host);
    match case_of(status).unwrap_or(Case::Broken) {
        Case::Unreachable => Texts {
            title: "Ce site ne répond pas depuis ta connexion",
            lead: if local {
                "{host} ne répond pas. Vérifie que l'appareil est allumé et sur le même réseau."
            } else {
                "{host} n'a pas répondu."
            },
            isp: !local,
        },
        Case::NotFound => Texts {
            title: "Ce site est introuvable",
            lead: "Aucun site ne répond au nom {host}. Vérifie l'adresse : une lettre de travers suffit.",
            isp: !local,
        },
        Case::Offline => Texts {
            title: "Pas de connexion internet",
            lead: "Nyx n'arrive à joindre aucun site. Vérifie le Wi-Fi ou le câble réseau, puis réessaie.",
            isp: false,
        },
        Case::Broken => Texts {
            title: "Ce site n'a pas pu s'afficher",
            lead: "{host} a renvoyé une réponse que Nyx ne peut pas lire. Le souci vient sans doute du site : réessaie dans un moment.",
            isp: false,
        },
    }
}

/// Logo lune + vague : chemins exacts de l'icône de Nyx (comme le chrome).
const LOGO: &str = r#"<svg class="logo" viewBox="20 20 70 70" aria-hidden="true"><path class="m" d="M52.62,26.04 A24,24 0 1,0 75.12,61.4 A21,21 0 0,1 52.62,26.04 Z"/><path class="w" d="M34,80 Q39,75 44,80 T54,80 T64,80 T74,80"/></svg>"#;

const CSS: &str = r#"
:root{color-scheme:dark}
*{box-sizing:border-box}
html,body{margin:0;min-height:100%}
body{min-height:100vh;display:grid;place-items:center;padding:16px;
background:radial-gradient(ellipse 70% 60% at 50% 30%,color-mix(in srgb,var(--nyx-nebula) 9%,transparent),transparent 70%),var(--nyx-void);
color:var(--nyx-text);font:300 15px/1.6 "Segoe UI Variable Text","Segoe UI",system-ui,sans-serif}
main{width:min(480px,100%);padding:24px 24px 18px;border:1px solid color-mix(in srgb,var(--nyx-moon) 22%,transparent);border-radius:20px;
background:color-mix(in srgb,var(--nyx-surface) 92%,transparent);
box-shadow:0 20px 60px -20px rgba(0,0,0,.7),0 0 40px color-mix(in srgb,var(--nyx-nebula) 8%,transparent);
animation:in 260ms cubic-bezier(.2,.8,.2,1) both}
.logo{display:block;width:44px;height:44px}
.logo .m{fill:var(--nyx-star)}
.logo .w{fill:none;stroke:var(--nyx-aurora);stroke-width:4;stroke-linecap:round}
h1{margin:10px 0 6px;font:300 22px/1.25 "Segoe UI Variable Display","Segoe UI",system-ui,sans-serif;letter-spacing:-.01em}
p{margin:0 0 8px;color:var(--nyx-dim)}
.host{color:var(--nyx-aurora);font-weight:400;overflow-wrap:anywhere}
.tips-h{margin:14px 0 4px;color:var(--nyx-text);font-weight:400}
ul{margin:0;padding-left:20px;color:var(--nyx-dim)}
li{margin:4px 0}
li::marker{color:var(--nyx-aurora)}
a{color:var(--nyx-aurora)}
.acts{display:flex;flex-wrap:wrap;gap:10px;margin-top:18px}
button{min-height:44px;padding:10px 20px;border:0;border-radius:99px;cursor:pointer;
background:linear-gradient(90deg,var(--nyx-star),var(--nyx-aurora));color:var(--nyx-void);
font:500 15px "Segoe UI Variable Text","Segoe UI",system-ui,sans-serif}
button:hover{filter:brightness(1.06)}
button:focus-visible,summary:focus-visible,a:focus-visible{outline:2px solid var(--nyx-aurora);outline-offset:2px}
details{margin-top:14px;padding-top:10px;border-top:1px solid var(--nyx-border)}
summary{display:flex;align-items:center;gap:8px;min-height:32px;list-style:none;color:var(--nyx-dim);font-size:14px;cursor:pointer}
summary::-webkit-details-marker{display:none}
summary::before{content:"›";display:inline-block;transition:transform .2s}
details[open] summary::before{transform:rotate(90deg)}
pre{margin:8px 0;padding:10px 12px;overflow:auto;border:1px solid var(--nyx-border);border-radius:10px;
background:color-mix(in srgb,var(--nyx-void) 70%,transparent);color:color-mix(in srgb,var(--nyx-star) 85%,var(--nyx-dim));
font:12.5px/1.5 "JetBrains Mono","Cascadia Mono",Consolas,monospace;white-space:pre-wrap;overflow-wrap:anywhere}
@keyframes in{from{opacity:0;transform:translateY(10px) scale(.98)}}
@media (prefers-reduced-motion:reduce){main{animation:none}summary::before{transition:none}}
"#;

/// « Réessayer » : recharge la page, ce que Nyx traduit en nouvel essai de
/// l'adresse en échec (`webview2`, [`intercept`]).
const JS: &str = "document.getElementById('retry').addEventListener('click',function(){location.reload();});\
document.getElementById('retry').focus();";

/// Page complète pour la query `c=<code>&u=<adresse>` (sans le `?`).
pub fn render(query: &str) -> String {
    let (status, target) = params(query);
    let host = url::host_of(&target).map(|h| h.into_owned()).unwrap_or_default();
    let shown = if host.is_empty() { "Ce site".to_owned() } else { host.clone() };
    let c = texts(status, &host);
    let lead = html_escape(c.lead)
        .replace("{host}", &format!("<b class=\"host\">{}</b>", html_escape(&shown)));
    let isp = if c.isp {
        format!(
            "<p>{}</p><p class=\"tips-h\">Ce que tu peux essayer :</p><ul><li>{}</li><li>{} \
<a href=\"https://1.1.1.1/\">Site officiel de 1.1.1.1</a></li></ul>",
            html_escape(ISP),
            html_escape(TIP_DNS),
            html_escape(TIP_VPN),
        )
    } else {
        String::new()
    };
    let domain = if host.is_empty() { "(inconnu)".to_owned() } else { host };
    let tech = format!("code WebView2 : {} ({status})\ndomaine : {}", status_name(status), html_escape(&domain));
    format!(
        "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{title}</title>{tokens}<style>{CSS}</style></head>\
<body><main role=\"alert\" aria-labelledby=\"title\">{LOGO}<h1 id=\"title\">{h1}</h1><p id=\"lead\">{lead}</p>{isp}\
<div class=\"acts\"><button id=\"retry\" type=\"button\">Réessayer</button></div>\
<details id=\"tech\"><summary>Détails pour les techs</summary><pre id=\"report\">{tech}</pre></details>\
</main><script>{JS}</script></body></html>",
        title = html_escape(&shown),
        tokens = theme::ROOT,
        h1 = html_escape(c.title),
    )
}

// ── Historique : Retour / Réessayer ─────────────────────────────────────

/// Navigation de l'onglet à reprendre par Nyx.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intercept {
    /// Recharger cette page = réessayer l'adresse en échec.
    Retry(String),
    /// « Retour » depuis cette page vers l'adresse en échec : sauter
    /// l'entrée en échec.
    Back(String),
}

/// Navigation principale (`NavigationStarting`) vers `uri` depuis la page
/// `from` à reprendre, ou `None` (laisser faire).
pub fn intercept(uri: &str, from: &str, kind: NavKind) -> Option<Intercept> {
    match kind {
        NavKind::Reload => target_of(uri).map(Intercept::Retry),
        NavKind::BackOrForward => target_of(from).filter(|t| same_url(t, uri)).map(Intercept::Back),
        NavKind::NewDocument => None,
    }
}

/// Même adresse (à la barre oblique finale près).
fn same_url(a: &str, b: &str) -> bool {
    a == b || a.trim_end_matches('/') == b.trim_end_matches('/')
}

/// Ce que Nyx fait dans l'historique de l'onglet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Aller à cette entrée (`Page.navigateToHistoryEntry`).
    Entry(i64),
    /// Charger cette adresse (historique inattendu).
    Load(String),
    /// Rester sur place.
    Stay,
}

/// Historique lu (`Page.getNavigationHistory`) : index courant et adresses.
fn history(json: &str) -> Option<(usize, Vec<(i64, String)>)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let current = usize::try_from(v.get("currentIndex")?.as_i64()?).ok()?;
    let entries = v
        .get("entries")?
        .as_array()?
        .iter()
        .map(|e| Some((e.get("id")?.as_i64()?, e.get("url")?.as_str()?.to_owned())))
        .collect::<Option<Vec<_>>>()?;
    (current < entries.len()).then_some((current, entries))
}

/// « Retour » depuis la page : l'entrée d'avant l'échec (s'il y en a une).
pub fn back_step(json: &str, target: &str) -> Step {
    let Some((current, entries)) = history(json) else { return Step::Stay };
    match current.checked_sub(1).map(|i| (i, &entries[i])) {
        Some((i, (_, u))) if same_url(u, target) => {
            i.checked_sub(1).map_or(Step::Stay, |j| Step::Entry(entries[j].0))
        }
        Some((_, (id, _))) => Step::Entry(*id),
        None => Step::Stay,
    }
}

/// « Réessayer » : l'entrée en échec juste avant la page, sinon l'adresse
/// chargée à nouveau.
pub fn retry_step(json: &str, target: &str) -> Step {
    match history(json) {
        Some((current, entries)) if current > 0 && same_url(&entries[current - 1].1, target) => {
            Step::Entry(entries[current - 1].0)
        }
        _ => Step::Load(target.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "https://juststreami.lat/films/42?ref=x";

    #[test]
    fn page_only_for_network_failures_of_web_pages() {
        let p = page_url(7, T).expect("délai dépassé");
        assert!(p.starts_with("https://nyx.localhost/hors-ligne?c=7&u=https%3A%2F%2Fjuststreami.lat"), "{p}");
        assert!(is_page(&p));
        assert_eq!(target_of(&p).as_deref(), Some(T));
        for s in [6, 7, 8, 10, 11, 12, 13, 15, 16] {
            assert!(page_url(s, T).is_some(), "{s}");
        }
        // Certificats, téléchargement, annulation, inconnu, identifiants.
        for s in [0, 1, 2, 3, 4, 5, 9, 14, 17, 18, 99, -1] {
            assert!(page_url(s, T).is_none(), "{s}");
        }
        for t in ["https://nyx.localhost/settings", "file:///C:/x", "data:text/html,x", "", "javascript:alert(1)"] {
            assert!(page_url(7, t).is_none(), "{t}");
        }
        assert!(!is_page("https://nyx.localhost/hors-lignex") && !is_page("https://nyx.localhost/hors-ligne/x"));
        assert!(is_page("https://nyx.localhost/hors-ligne") && is_page("https://nyx.localhost/hors-ligne?c=7"));
        // Adresse non web dans une page forgée : rien à réessayer.
        assert_eq!(target_of("https://nyx.localhost/hors-ligne?c=7&u=javascript%3Aalert(1)"), None);
        assert_eq!(target_of("https://evil.example/hors-ligne?u=https%3A%2F%2Fa.example%2F"), None);
    }

    #[test]
    fn title_follows_the_code() {
        let h = "juststreami.lat";
        for s in [6, 7, 10, 12] {
            let c = texts(s, h);
            assert_eq!(c.title, "Ce site ne répond pas depuis ta connexion", "{s}");
            assert!(c.isp, "{s}");
        }
        let nf = texts(13, h);
        assert_eq!((nf.title, nf.isp), ("Ce site est introuvable", true));
        let off = texts(11, h);
        assert_eq!((off.title, off.isp), ("Pas de connexion internet", false));
        for s in [8, 15, 16, 0, 42] {
            let c = texts(s, h);
            assert_eq!((c.title, c.isp), ("Ce site n'a pas pu s'afficher", false), "{s}");
        }
        // Réseau local : pas de « fournisseur internet ».
        assert!(!texts(7, "nas.local").isp && !texts(13, "192.168.1.20").isp);
        assert_eq!(status_name(7), "COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT");
        assert_eq!(status_name(13), "COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED");
        assert_eq!(status_name(1234), "COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN");
    }

    #[test]
    fn render_shows_domain_only_and_escapes_it() {
        let q = page_url(7, T).unwrap().split_once('?').unwrap().1.to_owned();
        let html = render(&q);
        assert!(html.contains("<h1 id=\"title\">Ce site ne répond pas depuis ta connexion</h1>"));
        assert!(html.contains("<b class=\"host\">juststreami.lat</b>"));
        assert!(html.contains(&html_escape(ISP)) && html.contains("Chiffré uniquement") && html.contains("Cloudflare WARP"));
        assert!(html.contains("COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT (7)\ndomaine : juststreami.lat"));
        assert!(!html.contains("films") && !html.contains("ref=x"), "ni chemin ni requête");
        assert!(html.contains("<details id=\"tech\">") && !html.contains("<details id=\"tech\" open"), "replié");
        assert!(html.contains("M52.62,26.04 A24,24 0 1,0 75.12,61.4 A21,21 0 0,1 52.62,26.04 Z"), "logo exact");
        assert!(html.contains("--nyx-aurora") && !html.contains("{{TOKENS}}"));
        // Seul lien externe : le site officiel de 1.1.1.1.
        assert_eq!(html.matches("href=").count(), 1);
        assert!(html.contains("href=\"https://1.1.1.1/\""));

        // Hôte hostile (déjà normalisé par l'analyseur d'URL, mais échappé
        // quoi qu'il arrive).
        let evil = format!("c=13&u={}", form_encode("https://a<img src=x onerror=alert(1)>.example/\"'"));
        let html = render(&evil);
        assert!(!html.contains("<img") && !html.contains("onerror=alert(1)>"), "{html}");
        assert!(html.contains("Ce site est introuvable"));

        // Pas d'internet : ni phrase « fournisseur » ni pistes.
        let html = render(&format!("c=11&u={}", form_encode(T)));
        assert!(html.contains("Pas de connexion internet") && !html.contains("fournisseur") && !html.contains("1.1.1.1"));
        // Query vide ou forgée : page générique, jamais d'adresse.
        let html = render("c=abc&u=javascript%3Aalert(1)");
        assert!(html.contains("Ce site n&#39;a pas pu s&#39;afficher") && html.contains("(inconnu)") && !html.contains("javascript"));
    }

    /// Pages rendues pour le banc Playwright `tests/chrome/hors-ligne.mjs` :
    /// écrites dans le dossier `NYX_HORS_LIGNE_OUT` si la variable existe
    /// (`<nom>.html` + `<nom>.query`).
    #[test]
    fn pages_for_harness() {
        let cases = [
            ("delai", 7, "https://juststreami.lat/films/42?ref=x"),
            ("introuvable", 13, "https://juststreami.lat/"),
            ("sans-internet", 11, "https://juststreami.lat/"),
            ("illisible", 8, "https://site.example/"),
            ("hostile", 7, "https://a<img src=x onerror=alert(1)>.example/"),
        ];
        for (name, status, target) in cases {
            let query = page_url(status, target).expect("page").split_once('?').unwrap().1.to_owned();
            let html = render(&query);
            assert!(!html.contains("{{"));
            if let Some(dir) = std::env::var_os("NYX_HORS_LIGNE_OUT") {
                let dir = std::path::PathBuf::from(dir);
                std::fs::write(dir.join(format!("{name}.html")), html).expect("page écrite");
                std::fs::write(dir.join(format!("{name}.query")), query).expect("query écrite");
            }
        }
    }

    #[test]
    fn escape_handles_all_specials() {
        let html = render(&format!("c=7&u={}", form_encode("https://xn--caf-dma.example/")));
        assert!(html.contains("xn--caf-dma.example"));
        assert_eq!(html_escape("<a&\"'>"), "&lt;a&amp;&quot;&#39;&gt;");
    }

    #[test]
    fn reload_and_back_are_taken_over() {
        let page = page_url(7, T).unwrap();
        assert_eq!(intercept(&page, &page, NavKind::Reload), Some(Intercept::Retry(T.into())));
        assert_eq!(intercept(T, &page, NavKind::BackOrForward), Some(Intercept::Back(T.into())));
        assert_eq!(intercept("https://autre.example/", &page, NavKind::BackOrForward), None);
        assert_eq!(intercept(T, &page, NavKind::NewDocument), None, "lien « 1.1.1.1 » ou adresse tapée");
        assert_eq!(intercept(T, "https://a.example/", NavKind::BackOrForward), None);
        assert_eq!(intercept("https://a.example/", "https://a.example/", NavKind::Reload), None);
    }

    fn hist(current: usize, urls: &[&str]) -> String {
        let entries: Vec<_> =
            urls.iter().enumerate().map(|(i, u)| serde_json::json!({"id": 10 + i, "url": u, "title": ""})).collect();
        serde_json::json!({"currentIndex": current, "entries": entries}).to_string()
    }

    #[test]
    fn history_steps_skip_the_failed_entry() {
        let page = page_url(7, T).unwrap();
        let p = "https://nyx.localhost/newtab";
        // [Nouvel onglet, échec, page Nyx] : Retour → Nouvel onglet.
        assert_eq!(back_step(&hist(2, &[p, T, &page]), T), Step::Entry(10));
        // Onglet ouvert directement sur l'adresse en échec : rien avant.
        assert_eq!(back_step(&hist(1, &[T, &page]), T), Step::Stay);
        // Historique inattendu : retour ordinaire.
        assert_eq!(back_step(&hist(2, &[p, "https://b.example/", &page]), T), Step::Entry(11));
        assert_eq!(back_step("pas du json", T), Step::Stay);
        assert_eq!(back_step(&hist(0, &[&page]), T), Step::Stay);
        // Réessayer : l'entrée en échec elle-même, sinon nouveau chargement.
        assert_eq!(retry_step(&hist(2, &[p, T, &page]), T), Step::Entry(11));
        assert_eq!(retry_step(&hist(0, &[&page]), T), Step::Load(T.into()));
        assert_eq!(retry_step("{}", T), Step::Load(T.into()));
        assert_eq!(retry_step(&hist(5, &[p]), T), Step::Load(T.into()), "index hors bornes");
    }
}
