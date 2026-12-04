//! Suggestions locales de la barre d'adresse Android : favoris et
//! historique du coffre qui contiennent le texte tapé, classés puis bornés.
//!
//! Tout est local (aucun réseau ici). La recherche SQL est bornée
//! ([`CANDIDATES`] lignes par source) ; le classement, pur, vit dans
//! `nyx_core::suggest` (partagé avec Windows) et y est testé sans coffre.

use nyx_core::suggest as shared;

pub use shared::{Candidate, Kind, Suggestion, CANDIDATES, MAX_QUERY_CHARS, MAX_SUGGESTIONS};

use super::{recordable, Session};

/// Classement partagé (`nyx_core::suggest::rank`) avec le filtre Android :
/// pages internes (`appassets…`) et schémas non web écartés.
pub fn rank(query: &str, candidates: &[Candidate], limit: usize) -> Vec<Suggestion> {
    shared::rank(query, candidates, limit, recordable)
}

impl Session {
    /// Suggestions locales pour `query`, en JSON `[{url, title, kind}]`
    /// (`kind` : `bookmark` ou `history`). `[]` si rien ou coffre fermé.
    pub fn suggest_json(&self, query: &str, limit: usize) -> Result<String, String> {
        let q = query.trim();
        if q.is_empty() || q.chars().count() > MAX_QUERY_CHARS {
            return Ok("[]".into());
        }
        let vault = self.vault()?;
        let err = |e: anyhow::Error| format!("{e:#}");
        let bookmarks = vault.search_bookmarks_limited(q, CANDIDATES).map_err(err)?;
        let visited = vault.search_history_grouped(q, CANDIDATES).map_err(err)?;
        let mut candidates: Vec<Candidate> = Vec::with_capacity(bookmarks.len() + visited.len());
        candidates.extend(bookmarks.iter().map(|b| Candidate { url: &b.url, title: &b.title, kind: Kind::Bookmark, visits: 0 }));
        candidates.extend(visited.iter().map(|h| Candidate { url: &h.url, title: &h.title, kind: Kind::History, visits: h.visits }));
        Ok(serde_json::to_string(&rank(q, &candidates, limit)).unwrap_or_else(|_| "[]".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{open_session, TempDir};
    use super::*;

    fn h<'a>(url: &'a str, title: &'a str, visits: i64) -> Candidate<'a> {
        Candidate { url, title, kind: Kind::History, visits }
    }

    #[test]
    fn android_filter_applies() {
        let internal = [h("https://appassets.androidplatform.net/newtab.html", "Nouvel onglet", 9), h("javascript:alert(1)", "x", 1)];
        assert!(rank("n", &internal, 6).is_empty(), "pages internes et schémas non web écartés");
        assert_eq!(rank("a.org", &[h("https://a.org/", "A", 0)], 6).len(), 1);
    }

    #[test]
    fn suggest_json_reads_the_vault() {
        let tmp = TempDir::new("suggest");
        let s = open_session(&tmp);
        assert_eq!(s.suggest_json("rust", 6).expect("vide"), "[]");
        s.bookmark_add("https://www.rust-lang.org/", "Rust").expect("bookmark");
        s.history_push("https://www.rust-lang.org/", "Rust").expect("push");
        s.history_push("https://doc.rust-lang.org/book/", "The Book").expect("push");
        s.history_push("https://other.org/", "Autre").expect("push");
        let json = s.suggest_json(" rust ", 6).expect("json");
        let rows: Vec<serde_json::Value> = serde_json::from_str(&json).expect("parse");
        assert_eq!(rows.len(), 2, "{json}");
        assert_eq!(rows[0]["url"], "https://www.rust-lang.org/");
        assert_eq!(rows[0]["kind"], "bookmark");
        assert_eq!(rows[1]["kind"], "history");
        assert_eq!(s.suggest_json("", 6).expect("vide"), "[]");
        assert!(Session::new().suggest_json("rust", 6).is_err(), "verrouillé");
    }
}
