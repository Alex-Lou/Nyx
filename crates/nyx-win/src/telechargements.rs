//! Téléchargements de Nyx (`nyx://telechargements`) — pur, testé sur
//! l'hôte.
//!
//! Ni la petite fenêtre de téléchargement d'Edge, ni son panneau : chaque
//! téléchargement est marqué « traité » dans `DownloadStarting`
//! (`webview2`), suivi (`StateChanged`, `BytesReceivedChanged`) et montré
//! ici ; le bouton ⤓ de la barre, Ctrl+J et Paramètres › Téléchargements
//! ouvrent cette page. SmartScreen et la marque « fichier venu
//! d'internet » (Mark-of-the-Web) restent appliqués par le moteur : un
//! fichier jugé dangereux par Windows finit « bloqué » ([`state_of`]).
//!
//! Actions de la page (liens internes, émetteur interne seulement,
//! `nav`) : afficher le fichier dans son dossier, ouvrir le dossier
//! Téléchargements, annuler un téléchargement en cours. Jamais
//! « ouvrir le fichier » depuis Nyx (un programme téléchargé ne se lance
//! pas d'un clic dans le navigateur).

use std::collections::VecDeque;

use nyx_core::theme;
use nyx_core::url::html_escape;

use crate::nav;

/// Chemin de la page (protocole `nyx`).
pub const PATH: &str = "telechargements";
/// URL moteur de la page.
pub const PAGE: &str = "https://nyx.localhost/telechargements";
/// « Afficher dans le dossier » (`?id=n`, `n = 0` : dossier Téléchargements).
pub const SHOW_PATH: &str = "telechargements/dossier";
/// « Annuler » (`?id=n`).
pub const CANCEL_PATH: &str = "telechargements/annuler";
/// Téléchargements gardés dans la liste (les plus anciens partent).
pub const MAX_ENTRIES: usize = 200;

/// Action demandée par la page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// Afficher le fichier `id` dans l'Explorateur (`0` : le dossier
    /// Téléchargements).
    Show(u32),
    /// Annuler le téléchargement `id`.
    Cancel(u32),
}

impl Op {
    /// `path` sans `/` initial ni final, `query` sans `?`.
    pub fn parse(path: &str, query: &str) -> Option<Self> {
        let id = nav::query_param(query, "id").and_then(|v| v.parse::<u32>().ok())?;
        match path {
            SHOW_PATH => Some(Self::Show(id)),
            CANCEL_PATH if id != 0 => Some(Self::Cancel(id)),
            _ => None,
        }
    }
}

/// État d'un téléchargement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// En cours : octets reçus, total (`None` : inconnu).
    Running { received: u64, total: Option<u64> },
    Done,
    /// Annulé (par la personne, ou Nyx fermé).
    Cancelled,
    /// Bloqué par Windows (SmartScreen, antivirus, stratégie) ; code
    /// `COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON`.
    Blocked(i32),
    /// Bloqué par Nyx (nom déguisé, origine dangereuse, pays bloqué).
    BlockedByNyx,
    /// Interrompu (réseau, disque…) ; code WebView2.
    Failed(i32),
}

impl State {
    pub fn running(self) -> bool {
        matches!(self, Self::Running { .. })
    }
}

/// État d'après WebView2 : `state` (`COREWEBVIEW2_DOWNLOAD_STATE` : 0 en
/// cours, 1 interrompu, 2 terminé), `reason`
/// (`COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON`), octets reçus / attendus
/// (total négatif ou nul : inconnu).
pub fn state_of(state: i32, reason: i32, received: i64, total: i64) -> State {
    match state {
        2 => State::Done,
        1 => match reason {
            // Fichier malveillant, contrôle de sécurité, stratégie,
            // empreinte fausse : Windows / SmartScreen.
            6 | 8 | 9 | 11 => State::Blocked(reason),
            // Annulé par la personne ; Nyx fermé.
            26 | 27 => State::Cancelled,
            _ => State::Failed(reason),
        },
        _ => State::Running {
            received: u64::try_from(received).unwrap_or(0),
            total: u64::try_from(total).ok().filter(|t| *t > 0),
        },
    }
}

/// Nom WebView2 d'un code d'interruption (détails pour les techs).
pub fn reason_name(reason: i32) -> &'static str {
    match reason {
        1 => "FILE_FAILED",
        2 => "FILE_ACCESS_DENIED",
        3 => "FILE_NO_SPACE",
        4 => "FILE_NAME_TOO_LONG",
        5 => "FILE_TOO_LARGE",
        6 => "FILE_MALICIOUS",
        7 => "FILE_TRANSIENT_ERROR",
        8 => "FILE_BLOCKED_BY_POLICY",
        9 => "FILE_SECURITY_CHECK_FAILED",
        10 => "FILE_TOO_SHORT",
        11 => "FILE_HASH_MISMATCH",
        12 => "NETWORK_FAILED",
        13 => "NETWORK_TIMEOUT",
        14 => "NETWORK_DISCONNECTED",
        15 => "NETWORK_SERVER_DOWN",
        16 => "NETWORK_INVALID_REQUEST",
        17 => "SERVER_FAILED",
        18 => "SERVER_NO_RANGE",
        19 => "SERVER_BAD_CONTENT",
        20 => "SERVER_UNAUTHORIZED",
        21 => "SERVER_CERTIFICATE_PROBLEM",
        22 => "SERVER_FORBIDDEN",
        23 => "SERVER_UNEXPECTED_RESPONSE",
        24 => "SERVER_CONTENT_LENGTH_MISMATCH",
        25 => "SERVER_CROSS_ORIGIN_REDIRECT",
        26 => "USER_CANCELED",
        27 => "USER_SHUTDOWN",
        28 => "USER_PAUSED",
        29 => "DOWNLOAD_PROCESS_CRASHED",
        _ => "NONE",
    }
}

/// Téléchargement de la liste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// `0` : bloqué par Nyx avant de commencer (aucune action).
    pub id: u32,
    pub name: String,
    /// Chemin du fichier (vide si bloqué par Nyx).
    pub path: String,
    pub state: State,
}

/// Téléchargements de la session (le plus récent d'abord).
#[derive(Debug, Default)]
pub struct List {
    entries: VecDeque<Entry>,
}

impl List {
    /// Nouveau téléchargement en cours.
    pub fn start(&mut self, id: u32, name: String, path: String) {
        self.push(Entry { id, name, path, state: State::Running { received: 0, total: None } });
    }

    /// Téléchargement refusé par Nyx avant de commencer.
    pub fn blocked(&mut self, name: String) {
        self.push(Entry { id: 0, name, path: String::new(), state: State::BlockedByNyx });
    }

    fn push(&mut self, entry: Entry) {
        self.entries.push_front(entry);
        self.entries.truncate(MAX_ENTRIES);
    }

    /// Nouvel état ; rend l'entrée si l'état a changé de nature (fini,
    /// bloqué…), pour une petite info.
    pub fn update(&mut self, id: u32, state: State) -> Option<&Entry> {
        let entry = self.entries.iter_mut().find(|e| e.id == id && id != 0)?;
        // Un état final ne revient jamais « en cours ».
        if !entry.state.running() {
            return None;
        }
        let changed = !state.running();
        entry.state = state;
        changed.then_some(&*entry)
    }

    pub fn get(&self, id: u32) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id && id != 0)
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }

    pub fn any_running(&self) -> bool {
        self.entries.iter().any(|e| e.state.running())
    }
}

/// Petite info à la fin d'un téléchargement (`None` : rien à dire).
pub fn notice(entry: &Entry) -> Option<String> {
    Some(match entry.state {
        State::Done => format!("Téléchargé : {}", entry.name),
        State::Blocked(_) => format!("Windows a bloqué {} : fichier jugé dangereux", entry.name),
        State::Failed(_) => format!("Téléchargement interrompu : {}", entry.name),
        State::Running { .. } | State::Cancelled | State::BlockedByNyx => return None,
    })
}

/// « 12,4 Mo », « 830 Ko », « 512 octets ».
pub fn size(bytes: u64) -> String {
    const KO: f64 = 1024.0;
    let b = bytes as f64;
    if b >= KO * KO * KO {
        format!("{:.1} Go", b / (KO * KO * KO)).replace('.', ",")
    } else if b >= KO * KO {
        format!("{:.1} Mo", b / (KO * KO)).replace('.', ",")
    } else if b >= KO {
        format!("{} Ko", (b / KO).round())
    } else {
        format!("{bytes} octets")
    }
}

/// Texte d'état d'une ligne.
pub fn status(state: State) -> String {
    match state {
        State::Running { received, total: Some(total) } => {
            let pct = (received.saturating_mul(100) / total.max(1)).min(100);
            format!("En cours · {pct} % · {} sur {}", size(received), size(total))
        }
        State::Running { received, total: None } => format!("En cours · {}", size(received)),
        State::Done => "Terminé".into(),
        State::Cancelled => "Annulé".into(),
        State::Blocked(_) => "Bloqué par Windows : fichier jugé dangereux".into(),
        State::BlockedByNyx => "Bloqué par Nyx : fichier déguisé ou site dangereux".into(),
        State::Failed(_) => "Interrompu".into(),
    }
}

/// Feuille de style propre à la page (après celle des pages d'échec).
const CSS: &str = r#"
body{place-items:start center;padding-top:6vh}
main{width:min(640px,100%)}
.top{display:flex;align-items:center;gap:12px}
.top h1{flex:1;margin:0}
ol{list-style:none;margin:14px 0 0;padding:0}
li.dl{padding:12px 0;border-top:1px solid var(--nyx-border)}
.name{color:var(--nyx-text);font-weight:400;overflow-wrap:anywhere}
.st{font-size:14px;color:var(--nyx-dim)}
.st.bad{color:var(--nyx-text)}
.bar{height:4px;margin:6px 0 2px;border-radius:2px;background:var(--nyx-border);overflow:hidden}
.bar>i{display:block;height:100%;background:linear-gradient(90deg,var(--nyx-star),var(--nyx-aurora))}
.row{display:flex;flex-wrap:wrap;gap:8px;margin-top:6px}
a.pill{display:inline-flex;align-items:center;min-height:32px;padding:4px 14px;border-radius:99px;text-decoration:none;font-size:14px;
color:var(--nyx-text);box-shadow:inset 0 0 0 1px color-mix(in srgb,var(--nyx-moon) 35%,transparent)}
a.pill.main{background:linear-gradient(90deg,var(--nyx-star),var(--nyx-aurora));color:var(--nyx-void);box-shadow:none;font-weight:500;min-height:40px;padding:8px 18px;font-size:15px}
a.pill:hover{filter:brightness(1.08)}
.empty{margin-top:14px}
li details{margin-top:6px;padding-top:4px;border-top:0}
"#;

/// Page complète.
pub fn render(list: &List) -> String {
    let mut rows = String::new();
    for e in list.entries() {
        let bad = matches!(e.state, State::Blocked(_) | State::BlockedByNyx | State::Failed(_));
        let bar = match e.state {
            State::Running { received, total: Some(total) } => {
                let pct = (received.saturating_mul(100) / total.max(1)).min(100);
                format!("<div class=\"bar\" role=\"progressbar\" aria-valuemin=\"0\" aria-valuemax=\"100\" aria-valuenow=\"{pct}\"><i style=\"width:{pct}%\"></i></div>")
            }
            _ => String::new(),
        };
        let mut acts = String::new();
        if e.id != 0 && e.state == State::Done {
            acts.push_str(&format!("<a class=\"pill\" href=\"{PAGE}/dossier?id={}\">Afficher dans le dossier</a>", e.id));
        }
        if e.id != 0 && e.state.running() {
            acts.push_str(&format!("<a class=\"pill\" href=\"{PAGE}/annuler?id={}\">Annuler</a>", e.id));
        }
        let acts = if acts.is_empty() { acts } else { format!("<div class=\"row\">{acts}</div>") };
        let tech = match e.state {
            State::Blocked(r) | State::Failed(r) => format!(
                "<details><summary>Détails pour les techs</summary><pre>raison : COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_{} ({r})\nfichier : {}</pre></details>",
                reason_name(r),
                html_escape(&e.path)
            ),
            _ => String::new(),
        };
        rows.push_str(&format!(
            "<li class=\"dl\"><div class=\"name\">{}</div>{bar}<div class=\"st{}\">{}</div>{acts}{tech}</li>",
            html_escape(&e.name),
            if bad { " bad" } else { "" },
            html_escape(&status(e.state)),
        ));
    }
    let body = if rows.is_empty() {
        "<p class=\"empty\">Aucun téléchargement depuis l'ouverture de Nyx.</p>".to_owned()
    } else {
        format!("<ol>{rows}</ol>")
    };
    // Rafraîchie chaque seconde tant qu'un téléchargement avance.
    let refresh = if list.any_running() { "<meta http-equiv=\"refresh\" content=\"1\">" } else { "" };
    format!(
        "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\">{refresh}\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Téléchargements</title>{tokens}\
<style>{base}{CSS}</style></head><body><main aria-labelledby=\"title\"><div class=\"top\">{logo}<h1 id=\"title\">Téléchargements</h1></div>\
<div class=\"row\"><a class=\"pill main\" href=\"{PAGE}/dossier?id=0\">Ouvrir le dossier Téléchargements</a></div>{body}</main></body></html>",
        tokens = theme::ROOT,
        base = crate::hors_ligne::CSS,
        logo = crate::hors_ligne::LOGO,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_follow_webview2() {
        assert_eq!(state_of(0, 0, 50, 200), State::Running { received: 50, total: Some(200) });
        assert_eq!(state_of(0, 0, 50, -1), State::Running { received: 50, total: None });
        assert_eq!(state_of(2, 0, 200, 200), State::Done);
        for r in [6, 8, 9, 11] {
            assert_eq!(state_of(1, r, 0, 0), State::Blocked(r), "{r}");
        }
        assert_eq!(state_of(1, 26, 0, 0), State::Cancelled);
        assert_eq!(state_of(1, 27, 0, 0), State::Cancelled);
        assert_eq!(state_of(1, 14, 0, 0), State::Failed(14));
        assert_eq!(reason_name(9), "FILE_SECURITY_CHECK_FAILED");
    }

    #[test]
    fn list_keeps_final_states() {
        let mut l = List::default();
        l.start(1, "a.zip".into(), "C:\\Users\\x\\Downloads\\a.zip".into());
        l.blocked("facture.pdf.exe".into());
        assert!(l.any_running());
        assert!(l.update(1, State::Running { received: 5, total: Some(10) }).is_none());
        let done = l.update(1, State::Done).cloned().unwrap();
        assert_eq!(notice(&done).as_deref(), Some("Téléchargé : a.zip"));
        // Un état final ne revient pas « en cours ».
        assert!(l.update(1, State::Running { received: 0, total: None }).is_none());
        assert_eq!(l.get(1).unwrap().state, State::Done);
        assert!(!l.any_running());
        // L'entrée bloquée par Nyx (id 0) n'est jamais mise à jour.
        assert!(l.update(0, State::Done).is_none() && l.get(0).is_none());
        assert_eq!(l.entries().next().unwrap().name, "facture.pdf.exe");
        for i in 0..(MAX_ENTRIES as u32 + 10) {
            l.start(100 + i, "x".into(), String::new());
        }
        assert_eq!(l.entries().count(), MAX_ENTRIES);
    }

    #[test]
    fn ops_parse_only_known_paths() {
        assert_eq!(Op::parse(SHOW_PATH, "id=3"), Some(Op::Show(3)));
        assert_eq!(Op::parse(SHOW_PATH, "id=0"), Some(Op::Show(0)));
        assert_eq!(Op::parse(CANCEL_PATH, "id=3"), Some(Op::Cancel(3)));
        assert_eq!(Op::parse(CANCEL_PATH, "id=0"), None);
        assert_eq!(Op::parse(SHOW_PATH, "id=x"), None);
        assert_eq!(Op::parse("telechargements/ouvrir", "id=3"), None);
    }

    #[test]
    fn sizes_and_status_read_well() {
        assert_eq!(size(512), "512 octets");
        assert_eq!(size(2048), "2 Ko");
        assert_eq!(size(13 * 1024 * 1024 + 400 * 1024), "13,4 Mo");
        assert_eq!(status(State::Running { received: 512, total: Some(1024) }), "En cours · 50 % · 512 octets sur 1 Ko");
        assert_eq!(status(State::Blocked(9)), "Bloqué par Windows : fichier jugé dangereux");
    }

    /// Page rendue pour le banc Playwright `tests/chrome/telechargements.mjs`
    /// (dossier `NYX_TELECHARGEMENTS_OUT` : `liste.html`, `vide.html`).
    #[test]
    fn page_renders_and_escapes() {
        let mut l = List::default();
        l.start(1, "film<img src=x onerror=alert(1)>.mp4".into(), "C:\\D\\film.mp4".into());
        l.update(1, State::Done);
        l.start(2, "gros.iso".into(), "C:\\D\\gros.iso".into());
        l.update(2, State::Running { received: 3 * 1024 * 1024, total: Some(12 * 1024 * 1024) });
        l.start(3, "outil.exe".into(), "C:\\D\\outil.exe".into());
        l.update(3, State::Blocked(9));
        l.blocked("facture.pdf.exe".into());
        let html = render(&l);
        assert!(!html.contains("<img") && html.contains("film&lt;img"));
        assert!(html.contains("http-equiv=\"refresh\""), "rafraîchie tant qu'un téléchargement avance");
        assert!(html.contains("href=\"https://nyx.localhost/telechargements/dossier?id=1\">Afficher dans le dossier"));
        assert!(html.contains("href=\"https://nyx.localhost/telechargements/annuler?id=2\">Annuler"));
        assert!(!html.contains("dossier?id=3") && !html.contains("annuler?id=3"), "fichier bloqué : aucune action");
        assert!(html.contains("FILE_SECURITY_CHECK_FAILED (9)") && html.contains("<details><summary>Détails pour les techs"));
        assert!(html.contains("Bloqué par Nyx"));
        assert!(!html.contains("ouvrir?") && !html.contains("<script"), "jamais « ouvrir le fichier », aucun script");
        let empty = render(&List::default());
        assert!(empty.contains("Aucun téléchargement") && !empty.contains("refresh"));
        if let Some(dir) = std::env::var_os("NYX_TELECHARGEMENTS_OUT") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(dir.join("liste.html"), html).expect("page écrite");
            std::fs::write(dir.join("vide.html"), empty).expect("page écrite");
        }
    }
}
