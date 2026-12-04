//! Liste déroulante des suggestions sous la barre d'adresse — modèle pur,
//! testé sur l'hôte (même comportement que `Suggestions.kt`).
//!
//! • Locales : favoris et historique du coffre, classés par
//!   `nyx_core::suggest::rank` (filtre : pages web, jamais internes).
//! • Distantes (DuckDuckGo) : facultatives, coupées par défaut, jamais en
//!   onglet privé, jamais pour une adresse ou un mot de passe probable
//!   (`nyx_core::suggest::remote_allowed`). La requête part de Rust (fil
//!   dédié), jamais de la page ni du chrome.
//!
//! Au plus [`MAX_ROWS`] lignes. Chaque requête porte le numéro `seq` donné
//! par le chrome : une réponse (locale ou distante) d'une autre requête est
//! jetée. La géométrie ([`ROW_HEIGHT`], [`PADDING`]) est partagée avec
//! `onglets.css` : la WebView du chrome est découpée à la barre + à la liste.

use nyx_core::suggest::{self as shared, Candidate, Kind, Suggestion};
use serde::Serialize;

use crate::nav;

/// Lignes affichées au plus.
pub const MAX_ROWS: usize = 6;
/// Lignes locales au plus quand des recherches distantes suivent.
pub const LOCAL_WITH_REMOTE: usize = 4;
/// Hauteur d'une ligne (`.sg-row` dans onglets.css).
pub const ROW_HEIGHT: f64 = 36.0;
/// Marge intérieure verticale totale de la liste (`#suggest` : 4px + 4px).
pub const PADDING: f64 = 8.0;
/// Largeur minimale de la liste (px CSS).
pub const MIN_WIDTH: f64 = 240.0;

/// Nature d'une ligne (icône côté chrome).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RowKind {
    Bookmark,
    History,
    Search,
}

/// Ligne affichée : `value` est ce que la barre d'adresse reçoit si on la
/// choisit (URL ou texte de recherche).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub kind: RowKind,
    pub title: String,
    pub url: String,
    pub value: String,
}

/// Contenu envoyé au chrome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    pub seq: u32,
    pub rows: Vec<Row>,
}

/// URL proposable : page web, jamais une page interne de Nyx.
pub fn keep(url: &str) -> bool {
    crate::history::recordable(url)
}

/// Classement des candidats du coffre → lignes locales.
pub fn local_rows(text: &str, candidates: &[Candidate], limit: usize) -> Vec<Row> {
    shared::rank(text, candidates, limit, keep).into_iter().map(row_of).collect()
}

fn row_of(s: Suggestion) -> Row {
    let kind = match s.kind {
        Kind::Bookmark => RowKind::Bookmark,
        Kind::History => RowKind::History,
    };
    let shown = nav::display_url(&s.url);
    let title = if s.title.is_empty() { shown.clone() } else { s.title };
    Row { kind, title, url: shown, value: s.url }
}

fn search_row(phrase: String) -> Row {
    Row { kind: RowKind::Search, title: phrase.clone(), url: String::new(), value: phrase }
}

/// Requête acceptée, à exécuter par l'app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub seq: u32,
    pub text: String,
    /// Lignes locales à demander.
    pub local_limit: usize,
    /// Texte à envoyer à DuckDuckGo (`None` : pas de requête distante).
    pub remote: Option<String>,
}

/// État de la liste déroulante.
#[derive(Debug, Clone, Default)]
pub struct Dropdown {
    seq: u32,
    open: bool,
    left: f64,
    width: f64,
    local: Vec<Row>,
    remote: Vec<Row>,
}

impl Dropdown {
    /// Nouveau texte tapé. `remote_ok` : réglage activé ET onglet non privé.
    /// `None` (et liste fermée) si rien à chercher.
    pub fn query(&mut self, seq: u32, text: &str, left: u32, width: u32, remote_ok: bool) -> Option<Query> {
        self.seq = seq;
        self.local.clear();
        self.remote.clear();
        let text = text.trim();
        if text.is_empty() || text.chars().count() > shared::MAX_QUERY_CHARS {
            self.open = false;
            return None;
        }
        self.open = true;
        self.left = f64::from(left);
        self.width = f64::from(width).max(MIN_WIDTH);
        let remote = remote_ok && shared::remote_allowed(text);
        Some(Query {
            seq,
            text: text.to_string(),
            local_limit: if remote { LOCAL_WITH_REMOTE } else { MAX_ROWS },
            remote: remote.then(|| text.to_string()),
        })
    }

    /// Lignes locales de la requête `seq` ; `false` si périmées.
    pub fn set_local(&mut self, seq: u32, rows: Vec<Row>) -> bool {
        if !self.open || seq != self.seq {
            return false;
        }
        self.local = rows;
        self.local.truncate(MAX_ROWS);
        true
    }

    /// Recherches proposées pour la requête `seq` ; `false` si périmées.
    pub fn set_remote(&mut self, seq: u32, phrases: Vec<String>) -> bool {
        if !self.open || seq != self.seq {
            return false;
        }
        self.remote = phrases.into_iter().map(search_row).collect();
        true
    }

    /// Lignes affichées : locales d'abord, puis recherches, au plus
    /// [`MAX_ROWS`] ; une recherche identique à une ligne locale est omise.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = self.local.iter().take(MAX_ROWS).cloned().collect();
        for r in &self.remote {
            if rows.len() >= MAX_ROWS {
                break;
            }
            if !rows.iter().any(|x| x.value.eq_ignore_ascii_case(&r.value)) {
                rows.push(r.clone());
            }
        }
        rows
    }

    pub fn close(&mut self) {
        self.open = false;
        self.local.clear();
        self.remote.clear();
    }

    /// Liste visible (ouverte et non vide).
    pub fn is_open(&self) -> bool {
        self.open && (!self.local.is_empty() || !self.remote.is_empty())
    }

    pub fn seq(&self) -> u32 {
        self.seq
    }

    pub fn view(&self) -> View {
        View { seq: self.seq, rows: if self.open { self.rows() } else { Vec::new() } }
    }

    /// Rectangle logique `(x, y, w, h)` de la liste sous la barre (`top`),
    /// dans une fenêtre de largeur `window_width` ; `None` si fermée.
    pub fn rect(&self, window_width: f64, top: f64) -> Option<(f64, f64, f64, f64)> {
        if !self.is_open() {
            return None;
        }
        let w = self.width.min(window_width).max(0.0);
        let x = self.left.min((window_width - w).max(0.0)).max(0.0);
        Some((x, top, w, height(self.rows().len())))
    }
}

/// Hauteur de la liste pour `rows` lignes.
pub fn height(rows: usize) -> f64 {
    PADDING + rows.min(MAX_ROWS) as f64 * ROW_HEIGHT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c<'a>(url: &'a str, title: &'a str, kind: Kind) -> Candidate<'a> {
        Candidate { url, title, kind, visits: 0 }
    }

    #[test]
    fn local_rows_hide_internal_pages() {
        let cands = [
            c("https://www.rust-lang.org/", "Rust", Kind::Bookmark),
            c("https://nyx.localhost/settings", "Réglages rust", Kind::History),
            c("https://doc.rust-lang.org/book/", "", Kind::History),
        ];
        let rows = local_rows("rust", &cands, MAX_ROWS);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], Row {
            kind: RowKind::Bookmark,
            title: "Rust".into(),
            url: "https://www.rust-lang.org/".into(),
            value: "https://www.rust-lang.org/".into(),
        });
        assert_eq!(rows[1].title, "https://doc.rust-lang.org/book/", "sans titre : l'adresse");
    }

    #[test]
    fn queries_and_stale_answers() {
        let mut d = Dropdown::default();
        assert_eq!(d.query(1, "   ", 100, 500, true), None);
        assert!(!d.is_open());
        let q = d.query(2, " météo paris ", 100, 500, true).expect("requête");
        assert_eq!(q, Query { seq: 2, text: "météo paris".into(), local_limit: LOCAL_WITH_REMOTE, remote: Some("météo paris".into()) });
        let q = d.query(3, "météo paris", 100, 500, false).expect("requête");
        assert_eq!((q.local_limit, q.remote), (MAX_ROWS, None), "réglage coupé ou onglet privé");
        assert_eq!(d.query(4, "exemple.fr", 0, 10, true).and_then(|q| q.remote), None, "adresse : jamais envoyée");
        assert_eq!(d.query(5, "Hunter2!x", 0, 10, true).and_then(|q| q.remote), None, "mot de passe probable");

        let row = |v: &str| Row { kind: RowKind::History, title: v.into(), url: v.into(), value: v.into() };
        assert!(!d.set_local(4, vec![row("https://old.org/")]), "réponse périmée jetée");
        assert!(!d.is_open(), "rien reçu : liste encore invisible");
        assert!(d.set_local(5, vec![row("https://a.org/")]));
        assert!(!d.set_remote(4, vec!["vieux".into()]));
        assert!(d.set_remote(5, vec!["recherche".into(), "HTTPS://A.ORG/".into()]));
        let rows = d.rows();
        assert_eq!(rows.iter().map(|r| r.value.as_str()).collect::<Vec<_>>(), ["https://a.org/", "recherche"]);
        assert_eq!(rows[1].kind, RowKind::Search);
        assert_eq!(d.view().seq, 5);
        d.close();
        assert!(!d.is_open() && d.view().rows.is_empty());
        assert!(!d.set_local(5, vec![row("https://a.org/")]), "fermée : plus rien n'arrive");
    }

    #[test]
    fn at_most_six_rows() {
        let mut d = Dropdown::default();
        d.query(1, "s", 0, 300, true);
        let rows: Vec<Row> = (0..9)
            .map(|i| Row { kind: RowKind::History, title: String::new(), url: String::new(), value: format!("https://s{i}.org/") })
            .collect();
        d.set_local(1, rows);
        d.set_remote(1, vec!["s1".into(), "s2".into()]);
        assert_eq!(d.rows().len(), MAX_ROWS);
        assert!(d.rows().iter().all(|r| r.kind == RowKind::History));
    }

    #[test]
    fn geometry_matches_css() {
        let mut d = Dropdown::default();
        assert_eq!(d.rect(1000.0, 80.0), None);
        d.query(1, "a", 150, 120, false);
        d.set_local(1, vec![Row { kind: RowKind::Search, title: "a".into(), url: String::new(), value: "a".into() }]);
        assert_eq!(d.rect(1000.0, 80.0), Some((150.0, 80.0, MIN_WIDTH, PADDING + ROW_HEIGHT)));
        assert_eq!(d.rect(300.0, 80.0).map(|r| r.0), Some(60.0), "recalée dans la fenêtre");
        assert_eq!(d.rect(100.0, 80.0).map(|r| (r.0, r.2)), Some((0.0, 100.0)), "fenêtre étroite");
        assert_eq!(height(20), PADDING + 6.0 * ROW_HEIGHT);
        let css = crate::chrome::ONGLETS_CSS;
        for rule in ["height: 36px", "padding: 4px 0"] {
            assert!(css.contains(rule), "onglets.css doit contenir « {rule} »");
        }
        let js = crate::ipc::js_literal(&d.view());
        assert!(js.starts_with(r#"{"seq":1,"rows":[{"kind":"search","title":"a""#), "{js}");
    }
}
