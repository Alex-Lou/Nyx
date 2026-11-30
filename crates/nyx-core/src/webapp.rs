//! Applis web installables (PWA) : lecture du manifeste, portée, icône,
//! identifiant stable. Pure — les coquilles (Windows, Android) récupèrent le
//! manifeste et créent le raccourci / la fenêtre d'appli.
//!
//! Réf. : W3C « Web Application Manifest » (start_url, scope, display,
//! icons, theme_color). Tout est résolu en URL absolues ici, une seule fois.

use ::url::Url;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Taille maximale d'un manifeste accepté (au-delà : refus, page piégée).
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    pub src: String,
    /// Plus grand côté annoncé (`sizes="192x192 512x512"` → 512) ; 0 = inconnu,
    /// `any` (SVG) = `u32::MAX`.
    pub size: u32,
    pub mime: String,
    /// `purpose` contient `any` (ou absent). Les icônes `maskable`/`monochrome`
    /// seules sont gardées en secours.
    pub any_purpose: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebApp {
    /// Identifiant stable (dossier, raccourci) dérivé de `start_url`.
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub start_url: String,
    pub scope: String,
    /// `standalone`, `fullscreen`, `minimal-ui` ou `browser` (normalisé).
    pub display: String,
    pub theme_color: Option<String>,
    pub background_color: Option<String>,
    pub icons: Vec<Icon>,
}

/// Une page peut-elle être installée comme appli ? HTTPS, ou HTTP sur la
/// machine locale / le réseau privé (sites perso en LAN : 192.168.x, 10.x…).
pub fn can_install(page_url: &str) -> bool {
    let Ok(u) = Url::parse(page_url) else { return false };
    match u.scheme() {
        "https" => u.host().is_some(),
        "http" => match u.host() {
            Some(::url::Host::Domain(d)) => {
                let d = d.to_ascii_lowercase();
                d == "localhost" || d.ends_with(".localhost") || d.ends_with(".local") || d.ends_with(".lan")
            }
            Some(::url::Host::Ipv4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
            Some(::url::Host::Ipv6(ip)) => {
                ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00 // fc00::/7 (ULA)
            }
            None => false,
        },
        _ => false,
    }
}

/// Construit l'appli à partir du manifeste JSON (`manifest_url` sert de base
/// aux URL relatives) et de la page courante (repli pour start_url / nom).
/// `None` si le JSON est invalide, trop gros, ou si `start_url` sort de
/// l'origine du manifeste (règle W3C : même origine).
pub fn from_manifest(json: &str, manifest_url: &str, page_url: &str, page_title: &str) -> Option<WebApp> {
    if json.len() > MAX_MANIFEST_BYTES {
        return None;
    }
    let base = Url::parse(manifest_url).ok()?;
    let page = Url::parse(page_url).ok()?;
    let v: Value = serde_json::from_str(json).ok()?;
    if !v.is_object() {
        return None;
    }
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty());

    // start_url : relative au manifeste, même origine que la page, sinon la page.
    let start = s("start_url")
        .and_then(|x| base.join(x).ok())
        .filter(|u| u.origin() == page.origin())
        .unwrap_or_else(|| page.clone());
    // scope : relatif au manifeste ; doit contenir start_url, sinon le dossier
    // de start_url (défaut W3C).
    let default_scope = start.join(".").ok()?;
    let scope = s("scope")
        .and_then(|x| base.join(x).ok())
        .filter(|sc| sc.origin() == start.origin() && start.path().starts_with(sc.path()))
        .unwrap_or(default_scope);

    let name = s("name").or(s("short_name")).map(clean_text)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| fallback_name(page_title, &start));
    let short_name = s("short_name").map(clean_text).filter(|n| !n.is_empty()).unwrap_or_else(|| name.clone());
    let display = match s("display") {
        Some(d @ ("fullscreen" | "standalone" | "minimal-ui" | "browser")) => d.to_string(),
        _ => "standalone".to_string(),
    };
    let icons = v.get("icons").and_then(Value::as_array).map(|arr| {
        arr.iter().filter_map(|i| parse_icon(i, &base)).take(32).collect()
    }).unwrap_or_default();

    Some(WebApp {
        id: app_id(start.as_str()),
        name,
        short_name,
        start_url: start.into(),
        scope: scope.into(),
        display,
        theme_color: s("theme_color").and_then(css_color),
        background_color: s("background_color").and_then(css_color),
        icons,
    })
}

/// Appli sans manifeste (site perso simple) : la page elle-même, son titre,
/// son favicon éventuel.
pub fn from_page(page_url: &str, page_title: &str, favicon_url: Option<&str>) -> Option<WebApp> {
    let start = Url::parse(page_url).ok()?;
    let scope = start.join("/").ok()?;
    let name = fallback_name(page_title, &start);
    let icons = favicon_url
        .and_then(|f| start.join(f).ok())
        .filter(|u| matches!(u.scheme(), "https" | "http"))
        .map(|u| vec![Icon { src: u.into(), size: 0, mime: String::new(), any_purpose: true }])
        .unwrap_or_default();
    Some(WebApp {
        id: app_id(start.as_str()),
        short_name: name.clone(),
        name,
        start_url: start.into(),
        scope: scope.into(),
        display: "standalone".into(),
        theme_color: None,
        background_color: None,
        icons,
    })
}

impl WebApp {
    /// L'URL reste-t-elle dans l'appli (même origine, sous la portée) ? Sinon
    /// la coquille l'ouvre dans le navigateur Nyx.
    pub fn in_scope(&self, url: &str) -> bool {
        let (Ok(u), Ok(sc)) = (Url::parse(url), Url::parse(&self.scope)) else { return false };
        u.origin() == sc.origin() && u.path().starts_with(sc.path())
    }

    /// Meilleure icône pour une cible en pixels : `purpose any` d'abord, PNG
    /// d'abord, la plus petite ≥ cible, sinon la plus grande.
    pub fn best_icon(&self, target: u32) -> Option<&Icon> {
        let rank = |i: &Icon| {
            let fits = i.size >= target && i.size != u32::MAX;
            (
                !i.any_purpose,                            // any d'abord
                !(i.mime.is_empty() || i.mime == "image/png"), // PNG / inconnu d'abord
                !fits,                                     // assez grande d'abord
                if fits { i.size } else { u32::MAX - i.size.min(u32::MAX - 1) },
            )
        };
        self.icons.iter().min_by_key(|i| rank(i))
    }
}

/// Identifiant court et stable : 16 hex de SHA-256(start_url).
pub fn app_id(start_url: &str) -> String {
    let h = Sha256::digest(start_url.as_bytes());
    h.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn parse_icon(v: &Value, base: &Url) -> Option<Icon> {
    let src = base.join(v.get("src")?.as_str()?.trim()).ok()?;
    if !matches!(src.scheme(), "https" | "http") {
        return None; // pas de data:/blob:/javascript: comme source d'icône
    }
    let sizes = v.get("sizes").and_then(Value::as_str).unwrap_or("");
    let size = sizes.split_whitespace().map(|s| {
        if s.eq_ignore_ascii_case("any") { return u32::MAX; }
        s.split(['x', 'X']).next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0)
    }).max().unwrap_or(0);
    let purpose = v.get("purpose").and_then(Value::as_str).unwrap_or("any");
    Some(Icon {
        src: src.into(),
        size,
        mime: v.get("type").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase(),
        any_purpose: purpose.split_whitespace().any(|p| p.eq_ignore_ascii_case("any")),
    })
}

/// Nom affiché : sans caractères de contrôle ni bidi, ≤ 60 caractères.
fn clean_text(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}'))
        .take(60)
        .collect::<String>()
        .trim()
        .to_string()
}

fn fallback_name(title: &str, url: &Url) -> String {
    let t = clean_text(title);
    if !t.is_empty() { t } else { url.host_str().unwrap_or("Appli web").to_string() }
}

/// Couleur CSS sûre à recopier telle quelle (hex, rgb()/hsl() simples, nom).
fn css_color(s: &str) -> Option<String> {
    let ok = s.len() <= 40
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '#' | '(' | ')' | ',' | '.' | '%' | ' '));
    ok.then(|| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://app.example.com/todo/index.html";
    const MAN: &str = "https://app.example.com/todo/manifest.json";

    #[test]
    fn install_allowed_on_https_and_private_lan_only() {
        assert!(can_install("https://perso.fr/app"));
        assert!(can_install("http://192.168.1.20:8080/"));
        assert!(can_install("http://10.0.0.5/"));
        assert!(can_install("http://localhost:3000"));
        assert!(can_install("http://nas.local/"));
        assert!(!can_install("http://example.com/"));
        assert!(!can_install("http://8.8.8.8/"));
        assert!(!can_install("file:///C:/x.html"));
        assert!(!can_install("nyx://newtab"));
        assert!(!can_install("javascript:alert(1)"));
    }

    #[test]
    fn manifest_resolves_relative_urls_and_scope() {
        let json = r##"{"name":"Mes tâches","short_name":"Tâches","start_url":"./?src=pwa",
            "scope":"./","display":"standalone","theme_color":"#0b0e18",
            "icons":[{"src":"icons/192.png","sizes":"192x192","type":"image/png"},
                     {"src":"icons/512.png","sizes":"512x512","type":"image/png"}]}"##;
        let app = from_manifest(json, MAN, PAGE, "Titre").unwrap();
        assert_eq!(app.name, "Mes tâches");
        assert_eq!(app.short_name, "Tâches");
        assert_eq!(app.start_url, "https://app.example.com/todo/?src=pwa");
        assert_eq!(app.scope, "https://app.example.com/todo/");
        assert_eq!(app.theme_color.as_deref(), Some("#0b0e18"));
        assert_eq!(app.icons[1].src, "https://app.example.com/todo/icons/512.png");
        assert!(app.in_scope("https://app.example.com/todo/list/3"));
        assert!(!app.in_scope("https://app.example.com/other"));
        assert!(!app.in_scope("https://evil.example.net/todo/"));
    }

    #[test]
    fn cross_origin_start_url_and_bad_scope_fall_back() {
        let json = r##"{"start_url":"https://evil.net/","scope":"/elsewhere/"}"##;
        let app = from_manifest(json, MAN, PAGE, "Ma page").unwrap();
        assert_eq!(app.start_url, PAGE);
        assert_eq!(app.scope, "https://app.example.com/todo/");
        assert_eq!(app.name, "Ma page");
        assert_eq!(app.display, "standalone");
    }

    #[test]
    fn rejects_garbage_and_oversized_manifests() {
        assert!(from_manifest("not json", MAN, PAGE, "").is_none());
        assert!(from_manifest("[1,2]", MAN, PAGE, "").is_none());
        let big = format!(r#"{{"name":"{}"}}"#, "a".repeat(MAX_MANIFEST_BYTES));
        assert!(from_manifest(&big, MAN, PAGE, "").is_none());
    }

    #[test]
    fn icons_filtered_and_best_picked() {
        let json = r##"{"icons":[
            {"src":"data:image/png;base64,AAAA","sizes":"512x512"},
            {"src":"m.png","sizes":"512x512","purpose":"maskable"},
            {"src":"a64.png","sizes":"64x64","type":"image/png"},
            {"src":"a256.png","sizes":"256x256","type":"image/png"},
            {"src":"a1024.webp","sizes":"1024x1024","type":"image/webp"}]}"##;
        let app = from_manifest(json, MAN, PAGE, "").unwrap();
        assert_eq!(app.icons.len(), 4, "data: refusé");
        assert!(app.best_icon(192).unwrap().src.ends_with("a256.png"));
        assert!(app.best_icon(512).unwrap().src.ends_with("a256.png"), "PNG any > webp plus grand");
        assert!(app.best_icon(32).unwrap().src.ends_with("a64.png"));
    }

    #[test]
    fn names_are_sanitized() {
        let json = "{\"name\":\"Ban\u{202E}que\\u0007\"}";
        let app = from_manifest(json, MAN, PAGE, "").unwrap();
        assert_eq!(app.name, "Banque");
        assert_eq!(from_page("https://perso.fr/x", "  ", None).unwrap().name, "perso.fr");
    }

    #[test]
    fn page_fallback_and_stable_id() {
        let a = from_page("http://192.168.1.2:8080/dash", "Dashboard", Some("/favicon.png")).unwrap();
        assert_eq!(a.scope, "http://192.168.1.2:8080/");
        assert_eq!(a.icons[0].src, "http://192.168.1.2:8080/favicon.png");
        assert_eq!(a.id, app_id("http://192.168.1.2:8080/dash"));
        assert_eq!(a.id.len(), 16);
        assert_ne!(app_id("https://a/"), app_id("https://b/"));
    }

    #[test]
    fn unsafe_colors_dropped() {
        let json = r##"{"theme_color":"red;background:url(x)","background_color":"rgb(1, 2, 3)"}"##;
        let app = from_manifest(json, MAN, PAGE, "").unwrap();
        assert_eq!(app.theme_color, None);
        assert_eq!(app.background_color.as_deref(), Some("rgb(1, 2, 3)"));
    }
}
