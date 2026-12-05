//! NyxGuard dans l'interface Windows — pur, testé sur l'hôte. Même section
//! que les Réglages Android (`GuardSettings.kt`) :
//!
//! • préférences locales (`nyxguard-prefs.txt`, jamais synchronisées) :
//!   niveau Standard / Strict, économie de données, compteur total ;
//! • section « NyxGuard » des Paramètres : niveau, date des listes et
//!   « Mettre à jour les listes », compteurs, sites autorisés (retrait un
//!   par un, « Tout réactiver »), lien « Pays bloqués », protections
//!   toujours actives (HTTPS d'abord et ses exceptions de la session,
//!   alertes de téléchargement, anti-empreinte), économie de données ;
//! • actions `nyx://bouclier/…` (émetteur interne revalidé par `nav`) ;
//! • bouclier de la barre d'adresse : compteur, bulle (« Autoriser ce
//!   site », « Signaler un problème »), géométrie partagée avec
//!   `chrome/bouclier.css` ;
//! • note « Signaler un problème » : page locale préremplie, rien n'est
//!   envoyé.

use nyx_core::filter_lists::Level;
use nyx_core::url::{form_decode, form_encode, html_escape};
use serde::Serialize;

/// Préfixe des actions `nyx://bouclier/…`.
pub const PREFIX: &str = "bouclier/";
/// Note « Signaler un problème » (page interne statique, paramètres lus
/// par la page elle-même, insérés en texte seulement).
pub const REPORT_PATH: &str = "nyxguard/report";
/// Gabarit de la note.
pub const REPORT_HTML: &str = include_str!("pages/bouclier_report.html");
/// Ancre de la section dans les Paramètres.
pub const SETTINGS_ANCHOR: &str = "https://nyx.localhost/settings#nyxguard";
/// Compteur total : écrit au plus toutes les N unités (et à la sortie).
pub const TOTAL_SAVE_STEP: u64 = 25;
/// Sites autorisés affichés au plus dans les Paramètres.
const MAX_SHOWN_SITES: usize = 200;

// ── Préférences locales ──────────────────────────────────────────────────

/// `nyxguard-prefs.txt` : `clé=valeur` par ligne ; inconnu ignoré.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Prefs {
    pub level: Level,
    /// Économie de données — images chargées au clic.
    pub datasaver: bool,
    /// Éléments bloqués depuis l'installation.
    pub total: u64,
}

impl Prefs {
    pub fn parse(text: &str) -> Self {
        let mut p = Self::default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            match k.trim() {
                "level" => p.level = Level::parse(v).unwrap_or_default(),
                "datasaver" => p.datasaver = v.trim() == "1",
                "total" => p.total = v.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
        p
    }

    pub fn to_text(self) -> String {
        format!("level={}\ndatasaver={}\ntotal={}\n", self.level.as_str(), u8::from(self.datasaver), self.total)
    }
}

// ── Actions des Paramètres ───────────────────────────────────────────────

/// Action demandée par la section NyxGuard des Paramètres.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BouclierOp {
    /// Niveau Standard / Strict (`bouclier/niveau?v=strict`).
    Level(Level),
    /// « Mettre à jour les listes » (`bouclier/listes`).
    UpdateLists,
    /// Retirer un site autorisé (`bouclier/site?h=exemple.fr`).
    AllowRemove(String),
    /// « Tout réactiver » (`bouclier/sites/tout`).
    AllowClear,
    /// HTTPS d'abord de nouveau pour un hôte (`bouclier/http?h=…`, vide : tous).
    HttpsForget(String),
    /// Économie de données (`bouclier/economie?on=0|1`).
    DataSaver(bool),
}

impl BouclierOp {
    /// `path` sans `/` final (`bouclier/niveau`), `query` sans `?`.
    pub fn parse(path: &str, query: &str) -> Option<Self> {
        let param = |k: &str| crate::nav::query_param(query, k);
        let host = |k: &str| {
            let h = form_decode(param(k).unwrap_or("")).trim().to_ascii_lowercase();
            let ok = h.len() <= 253 && h.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b));
            ok.then_some(h)
        };
        match path.strip_prefix(PREFIX)? {
            "niveau" => param("v").and_then(Level::parse).map(Self::Level),
            "listes" => Some(Self::UpdateLists),
            "site" => host("h").filter(|h| !h.is_empty()).map(Self::AllowRemove),
            "sites/tout" => Some(Self::AllowClear),
            "http" => host("h").map(Self::HttpsForget),
            "economie" => match param("on") {
                Some("1") => Some(Self::DataSaver(true)),
                Some("0") => Some(Self::DataSaver(false)),
                _ => None,
            },
            _ => None,
        }
    }
}

/// Liste « Autoriser ce site » sans `host` (ligne exacte).
pub fn remove_site(text: &str, host: &str) -> String {
    let mut out: String = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case(host))
        .collect::<Vec<_>>()
        .join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Sites autorisés (un hôte par ligne), sans doublon, triés.
pub fn sites(text: &str) -> Vec<String> {
    let mut v: Vec<String> = text.lines().map(|l| l.trim().to_ascii_lowercase()).filter(|l| !l.is_empty()).collect();
    v.sort();
    v.dedup();
    v
}

// ── État des listes ──────────────────────────────────────────────────────

/// État des listes tel qu'affiché (fil `nyx-adfilter` → Paramètres).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ListsStatus {
    /// Téléchargement ou reconstruction en cours.
    pub updating: bool,
    /// Dernière mise à jour réussie des listes publicitaires (secondes Unix, 0 : jamais).
    pub updated_at: u64,
    /// Listes en échec à la dernière passe (identifiants).
    pub failed: Vec<String>,
}

const MONTHS: [&str; 12] =
    ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

/// « 4 décembre 2026 » (heure locale de la machine).
pub fn date_fr(at: u64) -> String {
    use chrono::{Datelike, TimeZone};
    let Some(t) = i64::try_from(at).ok().and_then(|s| chrono::Local.timestamp_opt(s, 0).single()) else {
        return String::new();
    };
    let month = MONTHS.get(t.month0() as usize).copied().unwrap_or("");
    format!("{} {month} {}", t.day(), t.year())
}

/// Ligne d'état des listes (comme Android).
pub fn status_text(s: &ListsStatus) -> String {
    if s.updating {
        "Mise à jour des listes…".to_owned()
    } else if s.updated_at == 0 {
        "Listes intégrées seulement (jamais mises à jour)".to_owned()
    } else {
        format!("Listes à jour le {}", date_fr(s.updated_at))
    }
}

/// Ligne d'erreur de la dernière passe (vide : aucune).
pub fn error_text(s: &ListsStatus) -> String {
    if s.updating || s.failed.is_empty() {
        String::new()
    } else {
        format!("Dernière mise à jour impossible : {}", s.failed.join(", "))
    }
}

/// Script poussé aux Paramètres ouverts quand l'état des listes change
/// (aucun rechargement de la page).
pub fn status_script(s: &ListsStatus) -> String {
    let v = serde_json::json!({"text": status_text(s), "error": error_text(s), "updating": s.updating});
    format!("window.nyxGuardStatus&&window.nyxGuardStatus({})", crate::ipc::js_literal(&v))
}

// ── Section des Paramètres ───────────────────────────────────────────────

/// Données de la section NyxGuard.
#[derive(Debug, Clone, Copy)]
pub struct Section<'a> {
    pub prefs: Prefs,
    pub status: &'a ListsStatus,
    /// Éléments bloqués sur la page de l'onglet (avant les Paramètres).
    pub page_blocked: u32,
    /// Sites autorisés (texte du fichier, un hôte par ligne).
    pub allow: &'a str,
    /// « Continuer en HTTP » de la session.
    pub https: &'a [String],
}

/// Nombre à la française (espace fine insécable entre les milliers).
pub fn number_fr(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{202f}');
        }
        out.push(c);
    }
    out
}

fn site_rows(hosts: &[String], action: &str, button: &str) -> String {
    hosts
        .iter()
        .take(MAX_SHOWN_SITES)
        .map(|h| {
            let url = format!("nyx://bouclier/{action}?h={}", form_encode(h));
            format!(
                "<div class=\"row ng-site\"><div class=\"row-text\"><div class=\"row-label\">{}</div></div>\
                 <button type=\"button\" class=\"preset\" data-action=\"{}\">{button}</button></div>",
                html_escape(h),
                html_escape(&url)
            )
        })
        .collect()
}

/// « Économie de données » (Paramètres › Navigation ; action
/// `nyx://bouclier/economie?on=`, préférence NyxGuard).
pub fn datasaver_row(on: bool) -> String {
    format!(
        "<div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">Économie de données — images chargées au clic</div>\
         <div class=\"row-desc\">Les images ne sont plus chargées d'office : un cadre les remplace, cliquez dessus pour charger l'image. \
         Les vidéos ne démarrent plus seules. Vaut à partir du prochain chargement de chaque page.</div></div>\
         <label class=\"toggle\"><input type=\"checkbox\" data-toggle=\"nyx://bouclier/economie?on=\"{}><span class=\"slider\"></span></label></div>",
        if on { " checked" } else { "" }
    )
}

/// Section « NyxGuard » (hors formulaire ; actions `nyx://bouclier/…`,
/// branchées par le script des Paramètres : `[data-action]`, `[data-toggle]`).
pub fn section_html(d: &Section<'_>) -> String {
    let level = |l: Level, label: &str, desc: &str| {
        let checked = if d.prefs.level == l { " checked" } else { "" };
        format!(
            "<label class=\"ng-level\"><input type=\"radio\" name=\"nglevel\" data-action=\"nyx://bouclier/niveau?v={}\"{checked}>\
             <span class=\"chip\">{label}</span><span class=\"row-desc\">{desc}</span></label>",
            l.as_str()
        )
    };
    let allowed = sites(d.allow);
    let allowed_html = if allowed.is_empty() {
        "<div class=\"row-desc\">Aucun : NyxGuard protège tous les sites. Menu ⋮ ou bouclier de la barre d'adresse › « Autoriser ce site ».</div>".to_owned()
    } else {
        format!(
            "{}<div class=\"row\"><div class=\"row-text\"></div>\
             <button type=\"button\" class=\"preset\" data-action=\"nyx://bouclier/sites/tout\">Tout réactiver</button></div>",
            site_rows(&allowed, "site", "Réactiver")
        )
    };
    let https_html = if d.https.is_empty() {
        String::new()
    } else {
        format!(
            "<div class=\"row-desc\">« Continuer en HTTP » choisi pendant cette session :</div>{}",
            site_rows(d.https, "http", "HTTPS d'abord")
        )
    };
    let error = error_text(d.status);
    format!(
        "<section class=\"section\" id=\"nyxguard\">\
         <div class=\"section-head\">NyxGuard — protection contre les pubs</div><div class=\"divider\"></div>\
         <div class=\"stack\"><div class=\"row-text\"><div class=\"row-label\">Niveau</div></div>\
         <div class=\"ng-levels\">{std}{strict}</div></div>\
         <div class=\"row\"><div class=\"row-text\"><div class=\"row-label\" id=\"ng-status\">{status}</div>\
         <div class=\"row-desc warn\" id=\"ng-error\"{error_hidden}>{error}</div>\
         <div class=\"row-desc\">EasyList et EasyPrivacy intégrées, plus les listes téléchargées (les mêmes que sur le téléphone) : \
         uBlock Origin, AdGuard, Peter Lowe, URLhaus, hameçonnage ; désagréments en Strict. Vérifiées au démarrage, \
         puis chaque jour (sécurité) et chaque semaine (pubs).</div></div>\
         <button type=\"button\" class=\"preset\" id=\"ng-update\" data-action=\"nyx://bouclier/listes\"{disabled}>Mettre à jour les listes</button></div>\
         <div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">Pubs bloquées sur cette page : {page}</div>\
         <div class=\"row-desc\">Au total : {total}</div></div></div>\
         <div class=\"stack\"><div class=\"row-text\"><div class=\"row-label\">Sites autorisés : {n_allowed}</div></div>{allowed_html}</div>\
         <div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">Pays bloqués</div>\
         <div class=\"row-desc\">Domaines nationaux (.ru, .рф…) bloqués partout, sans exception.</div></div>\
         <a class=\"preset\" href=\"#pays\">Choisir…</a></div>\
         <div class=\"stack\"><div class=\"row-text\"><div class=\"row-label\">Toujours actifs</div>\
         <div class=\"row-desc\">HTTPS d'abord (repli « Continuer en HTTP » proposé, pour la session), alertes avant un programme \
         téléchargé, anti-empreinte (coupé avec « Autoriser ce site »), sites dangereux, sosies et IP brutes signalés.</div></div>{https_html}</div>\
         <script>window.nyxGuardStatus=function(s){{var t=document.getElementById('ng-status'),e=document.getElementById('ng-error'),\
         b=document.getElementById('ng-update');if(!s||!t)return;t.textContent=String(s.text||'');e.textContent=String(s.error||'');\
         e.hidden=!s.error;b.disabled=!!s.updating;}};</script>\
         </section>",
        std = level(Level::Standard, "Standard", "Pubs, traqueurs, popups, redirections et sites malveillants"),
        strict = level(Level::Strict, "Strict", "Standard + désagréments : bandeaux de cookies, fenêtres d'inscription, widgets sociaux"),
        status = html_escape(&status_text(d.status)),
        error_hidden = if error.is_empty() { " hidden" } else { "" },
        error = html_escape(&error),
        disabled = if d.status.updating { " disabled" } else { "" },
        page = d.page_blocked,
        total = number_fr(d.prefs.total),
        n_allowed = allowed.len(),
    )
}

// ── Bouclier de la barre d'adresse ───────────────────────────────────────

/// Largeur logique de la bulle (`#shield-pop` dans bouclier.css).
pub const POP_WIDTH: f64 = 272.0;
/// Hauteur logique de la bulle.
pub const POP_HEIGHT: f64 = 156.0;

/// Bouclier de l'onglet actif tel qu'envoyé au chrome (`None` : page
/// interne ou sans onglet, bouclier masqué).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShieldView {
    /// Éléments bloqués sur la page.
    pub blocked: u32,
    /// Site autorisé (NyxGuard coupé ici).
    pub allowed: bool,
    /// Site affiché dans la bulle.
    pub host: String,
    /// Bulle ouverte.
    pub open: bool,
}

/// Commande de la bulle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShieldCmd {
    /// « Autoriser ce site » / « Réactiver NyxGuard ».
    AllowSite,
    /// « Signaler un problème » : note locale préremplie.
    Report,
    /// « Réglages NyxGuard ».
    Settings,
}

/// Rectangle logique `(x, y, w, h)` de la bulle sous la barre (`top`),
/// alignée sur le bouclier (`left`, px CSS), dans la fenêtre.
pub fn pop_rect(left: f64, window_width: f64, top: f64) -> (f64, f64, f64, f64) {
    let w = POP_WIDTH.min(window_width);
    let x = left.clamp(0.0, (window_width - w).max(0.0));
    (x, top, w, POP_HEIGHT)
}

// ── « Signaler un problème » ─────────────────────────────────────────────

/// Adresse de la note préremplie (paramètres lus par la page, en texte).
pub fn report_url(page: &str, blocked: u32, level: Level, allowed: bool, lists: &str) -> String {
    let page: String = page.chars().take(2000).collect();
    format!(
        "https://nyx.localhost/{REPORT_PATH}?u={}&n={blocked}&l={}&a={}&d={}&v={}",
        form_encode(&page),
        level.as_str(),
        u8::from(allowed),
        form_encode(lists),
        form_encode(env!("CARGO_PKG_VERSION")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_round_trip() {
        assert_eq!(Prefs::parse(""), Prefs::default());
        let p = Prefs { level: Level::Strict, datasaver: true, total: 1234 };
        assert_eq!(Prefs::parse(&p.to_text()), p);
        let odd = Prefs::parse("level=max\ndatasaver=oui\ntotal=-3\nautre=1\nsans égal\n");
        assert_eq!(odd, Prefs::default());
    }

    #[test]
    fn parses_known_actions_only() {
        assert_eq!(BouclierOp::parse("bouclier/niveau", "v=strict"), Some(BouclierOp::Level(Level::Strict)));
        assert_eq!(BouclierOp::parse("bouclier/niveau", "v=standard"), Some(BouclierOp::Level(Level::Standard)));
        assert_eq!(BouclierOp::parse("bouclier/listes", ""), Some(BouclierOp::UpdateLists));
        assert_eq!(BouclierOp::parse("bouclier/site", "h=Exemple.FR"), Some(BouclierOp::AllowRemove("exemple.fr".into())));
        assert_eq!(BouclierOp::parse("bouclier/sites/tout", ""), Some(BouclierOp::AllowClear));
        assert_eq!(BouclierOp::parse("bouclier/http", "h=plain.example"), Some(BouclierOp::HttpsForget("plain.example".into())));
        assert_eq!(BouclierOp::parse("bouclier/http", ""), Some(BouclierOp::HttpsForget(String::new())));
        assert_eq!(BouclierOp::parse("bouclier/economie", "on=1"), Some(BouclierOp::DataSaver(true)));
        assert_eq!(BouclierOp::parse("bouclier/economie", "on=0"), Some(BouclierOp::DataSaver(false)));
        for (p, q) in [
            ("bouclier/niveau", "v=max"),
            ("bouclier/site", ""),
            ("bouclier/site", "h=%3Cscript%3E"),
            ("bouclier/economie", "on=2"),
            ("bouclier/autre", ""),
            ("niveau", "v=strict"),
        ] {
            assert_eq!(BouclierOp::parse(p, q), None, "{p}?{q}");
        }
    }

    #[test]
    fn allowlist_editing() {
        let text = "b.example\na.example\n\nb.example\n";
        assert_eq!(sites(text), ["a.example", "b.example"]);
        assert_eq!(remove_site(text, "b.example"), "a.example\n");
        assert_eq!(remove_site("a.example\n", "a.example"), "");
        assert_eq!(remove_site("a.example\n", "sub.a.example"), "a.example\n", "ligne exacte seulement");
    }

    #[test]
    fn status_lines() {
        let mut s = ListsStatus::default();
        assert_eq!(status_text(&s), "Listes intégrées seulement (jamais mises à jour)");
        s.updated_at = 1_780_000_000;
        assert!(status_text(&s).starts_with("Listes à jour le ") && status_text(&s).ends_with(" 2026"), "{}", status_text(&s));
        s.failed = vec!["urlhaus".into(), "peter-lowe".into()];
        assert_eq!(error_text(&s), "Dernière mise à jour impossible : urlhaus, peter-lowe");
        s.updating = true;
        assert_eq!((status_text(&s).as_str(), error_text(&s).as_str()), ("Mise à jour des listes…", ""));
        let js = status_script(&s);
        assert!(js.starts_with("window.nyxGuardStatus&&window.nyxGuardStatus({") && js.contains("\"updating\":true"), "{js}");
        assert_eq!(number_fr(1234567), "1\u{202f}234\u{202f}567");
        assert_eq!(number_fr(12), "12");
        assert_eq!(date_fr(u64::MAX), "");
    }

    #[test]
    fn section_reflects_state() {
        let status = ListsStatus { updating: false, updated_at: 0, failed: vec!["urlhaus".into()] };
        let https = vec!["plain.example".to_owned()];
        let d = Section {
            prefs: Prefs { level: Level::Strict, datasaver: true, total: 4321 },
            status: &status,
            page_blocked: 17,
            allow: "video.example\n<b>x</b>\n",
            https: &https,
        };
        let html = section_html(&d);
        assert!(html.contains("id=\"nyxguard\""));
        assert!(html.contains("data-action=\"nyx://bouclier/niveau?v=strict\" checked>"));
        assert!(!html.contains("data-action=\"nyx://bouclier/niveau?v=standard\" checked>"));
        assert!(html.contains("Pubs bloquées sur cette page : 17") && html.contains("Au total : 4\u{202f}321"));
        assert!(html.contains("Sites autorisés : 2") && html.contains("data-action=\"nyx://bouclier/site?h=video.example\""));
        assert!(html.contains("&lt;b&gt;x&lt;/b&gt;") && !html.contains("<b>x</b>"), "hôtes échappés");
        assert!(html.contains("data-action=\"nyx://bouclier/sites/tout\">Tout réactiver"));
        assert!(html.contains("data-action=\"nyx://bouclier/http?h=plain.example\""));
        assert!(!html.contains("economie"), "économie de données : Paramètres › Navigation");
        assert!(datasaver_row(true).contains("data-toggle=\"nyx://bouclier/economie?on=\" checked>"));
        assert!(html.contains("Dernière mise à jour impossible : urlhaus") && !html.contains("id=\"ng-error\" hidden"));
        assert!(html.contains("href=\"#pays\""));
        assert!(html.contains("Mettre à jour les listes"));
        let empty = section_html(&Section { allow: "", https: &[], prefs: Prefs::default(), ..d });
        assert!(empty.contains("Sites autorisés : 0") && !empty.contains("Tout réactiver"));
        assert!(empty.contains("data-action=\"nyx://bouclier/niveau?v=standard\" checked>"));
        assert!(datasaver_row(false).contains("data-toggle=\"nyx://bouclier/economie?on=\"><span"));
    }

    #[test]
    fn shield_geometry_and_report() {
        assert_eq!(pop_rect(120.0, 1280.0, 80.0), (120.0, 80.0, POP_WIDTH, POP_HEIGHT));
        assert_eq!(pop_rect(1200.0, 1280.0, 80.0).0, 1280.0 - POP_WIDTH);
        assert_eq!(pop_rect(-5.0, 200.0, 80.0), (0.0, 80.0, 200.0, POP_HEIGHT));
        let css = crate::chrome::BOUCLIER_CSS;
        for rule in ["width: 272px", "height: 156px"] {
            assert!(css.contains(rule), "bouclier.css doit contenir « {rule} »");
        }
        let u = report_url("https://www.exemple.fr/a?b=1&c=<x>", 12, Level::Strict, true, "4 décembre 2026");
        assert!(u.starts_with("https://nyx.localhost/nyxguard/report?u=https%3A%2F%2Fwww.exemple.fr%2Fa%3Fb%3D1%26c%3D%3Cx%3E&n=12&l=strict&a=1&d=4+d"), "{u}");
        assert!(report_url(&"x".repeat(5000), 0, Level::Standard, false, "").len() < 2200);
        assert!(REPORT_HTML.contains("textContent") && !REPORT_HTML.contains("innerHTML"));
        assert_eq!(serde_json::from_str::<ShieldCmd>(r#""report""#).ok(), Some(ShieldCmd::Report));
        assert!(serde_json::from_str::<ShieldCmd>(r#""eval""#).is_err());
    }
}
