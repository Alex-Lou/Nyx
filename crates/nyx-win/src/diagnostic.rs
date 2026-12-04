//! « Journal de diagnostic » côté pages — pur, testé sur l'hôte.
//!
//! • `nyx://diagnostic` : 500 dernières lignes, filtres par niveau et par
//!   domaine, recherche (filtrage dans la page, aucun réseau), « Copier »
//!   (lignes affichées), « Exporter… », « Effacer » ;
//! • `nyx://diagnostic/export` : aperçu EXACT du fichier `.txt` (en-tête,
//!   note sur le masquage, lignes), puis « Enregistrer… » (sélecteur natif)
//!   ou « Copier » — ce qui est enregistré est le texte montré, mot pour
//!   mot ([`remember_export`]) ;
//! • section des Paramètres (Normal / Détaillé 24 h, liens, Effacer) ;
//! • actions `nyx://journal/…` ([`JournalOp`]), émetteur interne seulement
//!   (revalidé par `nav::local_decide`).

use std::sync::Mutex;

use nyx_core::journal::{self as policy, area, Level};
use nyx_core::theme;
use nyx_core::url::html_escape;

/// Page du journal (chemin du protocole `nyx`).
pub const VIEW_PATH: &str = "diagnostic";
/// Aperçu de l'export.
pub const EXPORT_PATH: &str = "diagnostic/export";
pub const VIEW_URL: &str = "https://nyx.localhost/diagnostic";
pub const EXPORT_URL: &str = "https://nyx.localhost/diagnostic/export";
/// Préfixe des actions.
pub const PREFIX: &str = "journal/";

/// Action des pages du journal et des Paramètres.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalOp {
    /// Interrupteur « Mode détaillé (24 h) ».
    Detailed(bool),
    /// « Effacer » (mémoire et fichiers).
    Clear,
    /// « Enregistrer… » de l'aperçu (sélecteur natif).
    Save,
}

impl JournalOp {
    /// `path` sans `/` final (`journal/effacer`), `query` sans `?`.
    pub fn parse(path: &str, query: &str) -> Option<Self> {
        match path.strip_prefix(PREFIX)? {
            "detaille" => match crate::nav::query_param(query, "on") {
                Some("1") => Some(Self::Detailed(true)),
                Some("0") => Some(Self::Detailed(false)),
                _ => None,
            },
            "effacer" => Some(Self::Clear),
            "enregistrer" => Some(Self::Save),
            _ => None,
        }
    }
}

/// Page du journal ou aperçu de l'export ?
pub fn is_page(path: &str) -> bool {
    path == VIEW_PATH || path == EXPORT_PATH
}

// ── Textes des événements WebView2 ──────────────────────────────────────

/// `COREWEBVIEW2_PROCESS_FAILED_KIND` lisible.
pub fn process_kind_name(kind: i32) -> &'static str {
    match kind {
        0 => "navigateur",
        1 => "rendu",
        2 => "rendu (ne répond plus)",
        3 => "rendu d'un cadre",
        4 => "utilitaire",
        5 => "bac à sable",
        6 => "GPU",
        7 | 8 => "greffon",
        _ => "inconnu",
    }
}

/// `COREWEBVIEW2_PROCESS_FAILED_REASON` lisible.
pub fn process_reason_name(reason: i32) -> &'static str {
    match reason {
        0 => "inattendue",
        1 => "ne répond plus",
        2 => "arrêté",
        3 => "plantage",
        4 => "échec du lancement",
        5 => "mémoire épuisée",
        6 => "profil supprimé",
        _ => "inconnue",
    }
}

/// Ligne « processus WebView2 disparu » (`ProcessFailed`).
pub fn process_failed_text(tab: u32, kind: i32, reason: Option<i32>, exit: Option<i32>, description: &str) -> String {
    let mut text = format!("Onglet {tab} : processus {} arrêté", process_kind_name(kind));
    if let Some(reason) = reason {
        text.push_str(&format!(", raison : {}", process_reason_name(reason)));
    }
    if let Some(exit) = exit {
        text.push_str(&format!(", code de sortie 0x{:08X}", exit as u32));
    }
    let description = description.trim();
    if !description.is_empty() {
        text.push_str(&format!(" ({})", description.chars().take(80).collect::<String>()));
    }
    text
}

/// `COREWEBVIEW2_WEB_ERROR_STATUS` lisible ; `true` = certificat refusé.
pub fn web_error_name(status: i32) -> (&'static str, bool) {
    match status {
        1 => ("nom du certificat incorrect", true),
        2 => ("certificat expiré", true),
        3 => ("certificat client en erreur", true),
        4 => ("certificat révoqué", true),
        5 => ("certificat invalide", true),
        6 => ("serveur injoignable", false),
        7 => ("délai dépassé", false),
        8 => ("réponse HTTP invalide", false),
        9 => ("connexion interrompue", false),
        10 => ("connexion réinitialisée", false),
        11 => ("hors ligne", false),
        12 => ("connexion impossible", false),
        13 => ("nom d'hôte introuvable", false),
        14 => ("annulée", false),
        15 => ("redirection en échec", false),
        16 => ("erreur inattendue", false),
        17 => ("identifiants requis", false),
        18 => ("authentification du proxy requise", false),
        _ => ("erreur inconnue", false),
    }
}

/// Ligne d'une navigation en échec (`None` : annulation, rien à dire —
/// NyxGuard et l'utilisateur annulent souvent). Hôte seul, masqué en privé.
pub fn navigation_failed_text(tab: u32, status: i32, url: &str, private: bool) -> Option<(Level, String)> {
    let (name, certificate) = web_error_name(status);
    if status == 14 {
        return None;
    }
    let host = policy::host_only(url, private);
    Some(if certificate {
        (Level::Avertissement, format!("Onglet {tab} : certificat refusé ({name}) pour {host}"))
    } else {
        (Level::Info, format!("Onglet {tab} : échec de navigation ({name}) vers {host}"))
    })
}

// ── Synchronisation ─────────────────────────────────────────────────────

/// Identifiant court d'un appareil (8 premiers caractères) : jamais son
/// nom (choisi par l'utilisateur) ni son identifiant complet.
pub fn short_id(id: &str) -> String {
    id.chars().filter(char::is_ascii_alphanumeric).take(8).collect()
}

/// Ligne d'une session de synchronisation réussie (comptes seulement).
pub fn sync_report_text(r: &nyx_sync::SyncReport, incoming: bool) -> String {
    format!(
        "Session {} avec l'appareil {} : {} envoyés, {} appliqués, {} déjà connus, {} refusés, onglets {} envoyés / {} reçus",
        if incoming { "entrante" } else { "sortante" },
        short_id(&r.peer.device_id),
        r.sent,
        r.received.applied,
        r.received.skipped,
        r.received.rejected,
        r.tabs_sent,
        r.tabs_received
    )
}

/// Événements du service « Appareils liés » utiles au journal (écoute,
/// panne, appairage — jamais le nom d'un appareil).
pub fn sync_event_line(event: &crate::sync_service::Event) -> Option<(Level, String)> {
    use crate::sync_service::Event;
    match event {
        Event::Listening { port: Some(port), .. } => Some((Level::Info, format!("Service à l'écoute (port {port})"))),
        Event::Listening { port: None, error } => {
            Some((Level::Avertissement, format!("Service sans écoute : {}", error.as_deref().unwrap_or("raison inconnue"))))
        }
        Event::Failed(message) => Some((Level::Erreur, message.clone())),
        Event::PairDone(Ok(_)) => Some((Level::Info, "Appairage réussi".to_owned())),
        Event::PairDone(Err(e)) => Some((Level::Avertissement, format!("Appairage en échec : {e}"))),
        _ => None,
    }
}

/// Journal d'une synchronisation sortante : sessions, échecs (raison
/// seulement, sans le nom de l'appareil).
pub fn log_sync_summary(s: &nyx_sync::SyncSummary) {
    use crate::journal::{avert, info};
    info(area::SYNCHRO, format!("Synchronisation : {} appareil(s) lié(s), {} trouvé(s)", s.known, s.found));
    for r in &s.reports {
        info(area::SYNCHRO, sync_report_text(r, false));
    }
    for (_, reason) in &s.failures {
        avert(area::SYNCHRO, format!("Session en échec : {reason}"));
    }
}

// ── Aperçu de l'export ──────────────────────────────────────────────────

/// Dernier aperçu montré : « Enregistrer… » écrit exactement ce texte.
static LAST_EXPORT: Mutex<Option<String>> = Mutex::new(None);

/// Garde le texte montré par l'aperçu.
pub fn remember_export(text: &str) {
    if let Ok(mut last) = LAST_EXPORT.lock() {
        *last = Some(text.to_owned());
    }
}

/// Texte du dernier aperçu (`None` : aucun aperçu montré).
pub fn last_export() -> Option<String> {
    LAST_EXPORT.lock().ok().and_then(|l| l.clone())
}

/// Version affichée (celle des mises à jour, `v0.15.0`).
pub fn version() -> String {
    nyx_update::build_version().map(|v| v.tag()).unwrap_or_else(|| "(version inconnue)".to_owned())
}

/// Rend la page `path` ([`VIEW_PATH`] ou [`EXPORT_PATH`]) depuis le
/// journal du processus (vide avant `journal::init`, et en test).
pub fn render(path: &str) -> String {
    let lines = crate::journal::get().map(|j| j.lines()).unwrap_or_default();
    if path == EXPORT_PATH {
        let when = chrono::Local::now().format("%d/%m/%Y à %H:%M").to_string();
        let text = export_text(&version(), &when, &lines);
        remember_export(&text);
        export_html(&text)
    } else {
        view_html(&lines, crate::journal::is_detailed())
    }
}

/// Texte du fichier exporté (cf. `nyx_core::journal::export_text`).
pub fn export_text(version: &str, when: &str, lines: &[String]) -> String {
    policy::export_text("Windows", version, when, lines.iter().map(String::as_str))
}

// ── Pages ───────────────────────────────────────────────────────────────

const PAGE_CSS: &str = "body{margin:0;background:var(--nyx-deep);color:var(--nyx-text);\
font:13px 'Segoe UI',system-ui,sans-serif}\
header{position:sticky;top:0;display:flex;flex-wrap:wrap;gap:8px;align-items:center;padding:10px 16px;\
background:var(--nyx-surface);border-bottom:1px solid var(--nyx-border);z-index:1}\
h1{flex:1 1 220px;margin:0;font-size:13px;font-weight:600}\
button,select,input,.f{background:var(--nyx-raised);color:var(--nyx-text);border:1px solid var(--nyx-border);\
border-radius:6px;padding:4px 10px;font:inherit;text-decoration:none;cursor:pointer}\
input{cursor:text;min-width:160px}.note{margin:0;padding:8px 16px;color:var(--nyx-dim);font-size:12px;\
border-bottom:1px solid var(--nyx-border)}#count{color:var(--nyx-dim);font-size:12px}\
ul{list-style:none;margin:0;padding:0;font:12px/1.5 Consolas,'Cascadia Mono',monospace}\
li{padding:3px 16px;border-bottom:1px solid var(--nyx-border);border-left:3px solid transparent;\
white-space:pre-wrap;word-break:break-word}\
li.erreur{border-left-color:#ff6b6b;background:rgba(255,107,107,.08);color:#ff8f8f}\
li.avert{border-left-color:#e6c07b;background:rgba(230,192,123,.07);color:#e6c07b}\
li.info{border-left-color:var(--nyx-aurora)}li.detail{color:var(--nyx-dim)}\
li[hidden]{display:none}.none{padding:24px 16px;color:var(--nyx-dim)}\
pre{margin:0;padding:12px 16px;font:12px/1.5 Consolas,'Cascadia Mono',monospace;white-space:pre-wrap;word-break:break-word}";

/// Filtre + recherche dans la page, « Copier » (lignes affichées).
const VIEW_JS: &str = "(function(){'use strict';\
const rows=[...document.querySelectorAll('#log li')];\
const lv=document.getElementById('lv'),ar=document.getElementById('ar'),q=document.getElementById('q'),\
count=document.getElementById('count');\
function apply(){const l=lv.value,a=ar.value,t=q.value.trim().toLowerCase();let n=0;\
rows.forEach(r=>{const ok=(!l||r.dataset.l===l)&&(!a||r.dataset.a===a)&&(!t||r.textContent.toLowerCase().includes(t));\
r.hidden=!ok;if(ok)n++;});count.textContent=n+' / '+rows.length+' lignes';}\
[lv,ar].forEach(e=>e.addEventListener('change',apply));q.addEventListener('input',apply);\
document.getElementById('copy').addEventListener('click',()=>{\
const t=rows.filter(r=>!r.hidden).map(r=>r.textContent).join('\\n');\
navigator.clipboard.writeText(t).then(()=>{document.getElementById('copy').textContent='Copié';});});\
apply();const last=rows[rows.length-1];if(last)last.scrollIntoView({block:'end'});})();";

/// « Copier » de l'aperçu (texte exact du fichier).
const EXPORT_JS: &str = "(function(){'use strict';const b=document.getElementById('copy');\
b.addEventListener('click',()=>{navigator.clipboard.writeText(document.getElementById('text').textContent)\
.then(()=>{b.textContent='Copié';});});})();";

fn head(title: &str) -> String {
    format!(
        "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\"><title>{title}</title>{}<style>{PAGE_CSS}</style></head>",
        theme::ROOT
    )
}

/// Page du journal : `lines` (plus ancienne d'abord), `detailed` : mode
/// détaillé en vigueur.
pub fn view_html(lines: &[String], detailed: bool) -> String {
    let mut areas: Vec<&str> = area::ALL.to_vec();
    let rows: String = lines
        .iter()
        .map(|line| {
            let (level, area) = match policy::parse_line(line) {
                Some(p) => (p.level.id(), p.area),
                None => ("", ""),
            };
            if !area.is_empty() && !areas.contains(&area) {
                areas.push(area);
            }
            format!("<li class=\"{level}\" data-l=\"{level}\" data-a=\"{}\">{}</li>", html_escape(area), html_escape(line))
        })
        .collect();
    let levels: String =
        Level::ALL.iter().map(|l| format!("<option value=\"{}\">{}</option>", l.id(), l.label())).collect();
    let area_opts: String = areas.iter().map(|a| format!("<option>{}</option>", html_escape(a))).collect();
    let body = if rows.is_empty() {
        "<p class=\"none\">Le journal est vide.</p>".to_owned()
    } else {
        format!("<ul id=\"log\">{rows}</ul>")
    };
    let mode = if detailed { "mode détaillé (24 h)" } else { "mode normal" };
    format!(
        "{head}<body><header><h1>Journal de diagnostic — {mode}</h1>\
<select id=\"lv\" aria-label=\"Niveau\"><option value=\"\">Tous les niveaux</option>{levels}</select>\
<select id=\"ar\" aria-label=\"Domaine\"><option value=\"\">Tous les domaines</option>{area_opts}</select>\
<input id=\"q\" type=\"search\" placeholder=\"Rechercher\" aria-label=\"Rechercher\"><span id=\"count\"></span>\
<button id=\"copy\" type=\"button\">Copier</button><a class=\"f\" href=\"{EXPORT_URL}\">Exporter…</a>\
<a class=\"f\" href=\"https://nyx.localhost/journal/effacer\">Effacer</a></header>\
<p class=\"note\">{note} Rien ne quitte cet ordinateur sans votre geste.</p>{body}\
<script>{js}</script></body></html>",
        head = head("Journal de diagnostic"),
        note = html_escape(policy::EXPORT_NOTE),
        js = if lines.is_empty() { "" } else { VIEW_JS },
    )
}

/// Aperçu du fichier exporté : exactement `text`.
pub fn export_html(text: &str) -> String {
    format!(
        "{head}<body><header><h1>Exporter le journal — aperçu exact du fichier</h1>\
<button id=\"copy\" type=\"button\">Copier</button>\
<a class=\"f\" href=\"https://nyx.localhost/journal/enregistrer\">Enregistrer…</a>\
<a class=\"f\" href=\"{VIEW_URL}\">Retour au journal</a></header>\
<p class=\"note\">Voici tout ce que contiendra le fichier .txt, rien de plus. Les adresses et les secrets sont masqués.</p>\
<pre id=\"text\">{}</pre><script>{EXPORT_JS}</script></body></html>",
        html_escape(text),
        head = head("Exporter le journal"),
    )
}

/// Section « Journal de diagnostic » des Paramètres. `until` : fin du
/// mode détaillé, déjà lisible (`None` = mode normal).
pub fn settings_section(until: Option<&str>) -> String {
    let (checked, state) = match until {
        Some(when) => (" checked", format!(" Actif jusqu'au {}.", html_escape(when))),
        None => ("", String::new()),
    };
    format!(
        r#"<section class="section" id="diagnostic">
        <div class="section-head">Journal de diagnostic</div>
        <div class="divider"></div>
        <div class="row">
            <div class="row-text"><div class="row-label">Mode détaillé</div>
                <div class="row-desc">Normal : erreurs, avertissements et événements importants. Détaillé : ajoute le détail de chaque étape, puis revient tout seul au mode normal après 24 h.{state}</div></div>
            <label class="toggle"><input type="checkbox" data-toggle="nyx://journal/detaille?on="{checked}><span class="slider"></span></label>
        </div>
        <div class="row">
            <div class="row-text"><div class="row-label">Consulter, copier ou exporter</div>
                <div class="row-desc">Reste sur cet ordinateur (3 Mo au plus). Adresses réduites au nom du site ; mots de passe, jetons et cookies jamais écrits.</div></div>
            <div class="profiles"><a class="preset" style="text-decoration:none" href="{VIEW_URL}">Afficher le journal</a><a class="preset" style="text-decoration:none" href="{EXPORT_URL}">Copier / Exporter…</a><button type="button" class="preset" data-action="nyx://journal/effacer">Effacer</button></div>
        </div>
    </section>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_core::journal::Record;

    #[test]
    fn parses_known_actions_only() {
        assert_eq!(JournalOp::parse("journal/detaille", "on=1"), Some(JournalOp::Detailed(true)));
        assert_eq!(JournalOp::parse("journal/detaille", "on=0"), Some(JournalOp::Detailed(false)));
        assert_eq!(JournalOp::parse("journal/effacer", ""), Some(JournalOp::Clear));
        assert_eq!(JournalOp::parse("journal/enregistrer", ""), Some(JournalOp::Save));
        for (p, q) in [("journal/detaille", ""), ("journal/autre", ""), ("effacer", "")] {
            assert_eq!(JournalOp::parse(p, q), None, "{p}?{q}");
        }
        assert!(is_page("diagnostic") && is_page("diagnostic/export") && !is_page("journal/effacer"));
    }

    #[test]
    fn webview_events_are_readable_and_masked() {
        let t = process_failed_text(3, 1, Some(3), Some(-1_073_741_819), "renderer");
        assert_eq!(t, "Onglet 3 : processus rendu arrêté, raison : plantage, code de sortie 0xC0000005 (renderer)");
        assert_eq!(process_failed_text(1, 42, None, None, " "), "Onglet 1 : processus inconnu arrêté");
        let (level, text) = navigation_failed_text(2, 2, "https://bank.test/compte?id=7", false).unwrap();
        assert_eq!((level, text.as_str()), (Level::Avertissement, "Onglet 2 : certificat refusé (certificat expiré) pour bank.test"));
        let (_, private) = navigation_failed_text(2, 13, "https://secret.test/", true).unwrap();
        assert!(private.ends_with(policy::MASKED_URL) && !private.contains("secret"));
        assert!(navigation_failed_text(2, 14, "https://a.test/", false).is_none(), "annulation");
        assert_eq!(web_error_name(99), ("erreur inconnue", false));
    }

    #[test]
    fn view_escapes_and_tags_lines() {
        let lines = vec![
            Record::new(0, 0, Level::Erreur, area::RESEAU, "<script>alert(1)</script>", None).line(),
            Record::new(0, 0, Level::Info, "autre domaine", "ok", None).line(),
            "ligne libre".to_owned(),
        ];
        let html = view_html(&lines, false);
        assert!(html.contains("data-l=\"erreur\" data-a=\"réseau\""));
        assert!(!html.contains("<script>alert") && html.contains("&lt;script&gt;"));
        assert!(html.contains("<option>autre domaine</option>"), "domaine inconnu proposé");
        assert!(html.contains("mode normal") && html.contains(EXPORT_URL));
        assert!(html.contains("href=\"https://nyx.localhost/journal/effacer\""));
        assert!(view_html(&[], true).contains("Le journal est vide") && view_html(&[], true).contains("détaillé"));
    }

    #[test]
    fn export_preview_is_exact_text() {
        let lines = vec!["2026-12-04 14:03:22.123 +01:00 INFO   [x] <b> https://a.test/p?token=1".to_owned()];
        let text = export_text("0.15.0", "04/12/2026 14:05", &lines);
        assert!(text.contains("Windows 0.15.0") && !text.contains("token=1"));
        let html = export_html(&text);
        assert!(html.contains(&html_escape(&text)));
        assert!(html.contains("journal/enregistrer") && html.contains("masqués"));
        remember_export(&text);
        assert_eq!(last_export().as_deref(), Some(text.as_str()));
    }

    /// Banc Playwright (`tests/chrome/journal.mjs`) : pages écrites dans
    /// `$NYX_JOURNAL_PAGES` si la variable est posée (sinon rien).
    #[test]
    fn dump_pages_for_playwright() {
        let Some(dir) = std::env::var_os("NYX_JOURNAL_PAGES").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let rec = |ms: i64, level, area: &str, msg: &str| Record::new(ms, 60, level, area, msg, None).line();
        let lines = vec![
            rec(1_796_389_402_123, Level::Info, area::DEMARRAGE, "Démarrage de Nyx v0.15.0 (Windows, x86_64)"),
            rec(1_796_389_402_500, Level::Info, area::WEBVIEW, "Environnement WebView2 prêt, runtime 131.0.2903.70"),
            rec(1_796_389_403_000, Level::Info, area::COFFRE, "Coffre ouvert avec la clé d'appareil en 84 ms"),
            rec(1_796_389_404_000, Level::Info, area::ONGLETS, "Onglet 1 ouvert"),
            rec(1_796_389_405_000, Level::Avertissement, area::RESEAU, "Onglet 1 : certificat refusé (certificat expiré) pour expired.badssl.com"),
            rec(1_796_389_406_000, Level::Erreur, area::WEBVIEW, "Onglet 1 : processus rendu arrêté, raison : plantage, code de sortie 0xC0000005"),
            rec(1_796_389_407_000, Level::Detail, area::SESSION, "Session enregistrée (812 octets chiffrés)"),
            rec(1_796_389_408_000, Level::Info, area::NYXGUARD, "Moteur reconstruit : 5 listes, 2841230 octets, 912 ms"),
        ];
        std::fs::write(dir.join("diagnostic.html"), view_html(&lines, true)).unwrap();
        let text = export_text("v0.15.0", "04/12/2026 à 14:05", &lines);
        std::fs::write(dir.join("export.txt"), &text).unwrap();
        std::fs::write(dir.join("export.html"), export_html(&text)).unwrap();
        let s = nyx_core::state::settings::AppSettings::default();
        let section = settings_section(Some("05/12 à 14:03"));
        let html = crate::pages::settings_html(&s, &[], false, &crate::devices::DevicesUi::default(), "", "", &section);
        std::fs::write(dir.join("settings.html"), html).unwrap();
    }

    #[test]
    fn settings_section_reflects_mode() {
        let off = settings_section(None);
        assert!(off.contains(r#"data-toggle="nyx://journal/detaille?on=">"#));
        assert!(off.contains(VIEW_URL) && off.contains(r#"data-action="nyx://journal/effacer""#));
        let on = settings_section(Some("05/12 à 14:00"));
        assert!(on.contains("?on=\" checked>") && on.contains("Actif jusqu'au 05/12 à 14:00."));
    }
}
