//! Suggestions locales de la barre d'adresse Android : favoris et
//! historique du coffre qui contiennent le texte tapé, classés puis bornés.
//!
//! Tout est local (aucun réseau ici). La recherche SQL est bornée
//! ([`CANDIDATES`] lignes par source), le classement est une fonction pure
//! ([`rank`]) testée sans coffre.

use serde::Serialize;

use super::{recordable, Session};

/// Lignes lues au plus par source (favoris, historique groupé par URL).
pub const CANDIDATES: usize = 60;

/// Suggestions renvoyées au plus, quelle que soit la demande.
pub const MAX_SUGGESTIONS: usize = 10;

/// Texte tapé pris en compte au plus (caractères) : au-delà, rien à suggérer.
pub const MAX_QUERY_CHARS: usize = 200;

/// Titre renvoyé au plus (caractères) : la liste reste légère.
const MAX_TITLE_CHARS: usize = 160;

/// Bonus d'une URL présente à la fois dans les favoris et l'historique.
const BOTH_BONUS: i64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Bookmark,
    History,
}

/// Une page candidate (favori ou URL de l'historique).
#[derive(Debug, Clone)]
pub struct Candidate<'a> {
    pub url: &'a str,
    pub title: &'a str,
    pub kind: Kind,
    /// Visites de l'URL (0 pour un favori).
    pub visits: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub url: String,
    pub title: String,
    pub kind: Kind,
}

/// URL sans schéma ni `www.`, en minuscules : ce que l'on tape en général.
fn bare(url: &str) -> String {
    let lower = url.to_lowercase();
    let rest = lower.split_once("://").map_or(lower.as_str(), |(_, r)| r);
    rest.strip_prefix("www.").unwrap_or(rest).to_string()
}

/// Pertinence d'un candidat pour `q` (déjà en minuscules, non vide) ;
/// 0 = écarté.
fn score(q: &str, c: &Candidate) -> i64 {
    let url = bare(c.url);
    let host = url.split(['/', '?', '#']).next().unwrap_or("");
    let title = c.title.to_lowercase();
    let base = if url.starts_with(q) {
        100
    } else if host.split('.').any(|label| label.starts_with(q)) {
        70
    } else if title.starts_with(q) || title.split_whitespace().any(|w| w.starts_with(q)) {
        60
    } else if url.contains(q) {
        40
    } else if title.contains(q) {
        30
    } else {
        return 0;
    };
    let bonus = match c.kind {
        Kind::Bookmark => 15,
        Kind::History => 2 * c.visits.clamp(0, 10),
    };
    base + bonus
}

fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// Classe les candidats pour `query` : pertinence, puis URL la plus
/// courte (la racine d'un site avant ses pages), puis ordre alphabétique.
/// Une URL n'apparaît qu'une fois (favori prioritaire, visites cumulées) ;
/// pages internes et schémas non web écartés ; au plus `limit` (borné à
/// [`MAX_SUGGESTIONS`]).
pub fn rank(query: &str, candidates: &[Candidate], limit: usize) -> Vec<Suggestion> {
    let q = query.trim().to_lowercase();
    let limit = limit.clamp(1, MAX_SUGGESTIONS);
    if q.is_empty() || q.chars().count() > MAX_QUERY_CHARS {
        return Vec::new();
    }
    // (score, longueur de l'URL nue, suggestion), dédoublonné par URL.
    let mut best: Vec<(i64, usize, Suggestion)> = Vec::new();
    for c in candidates {
        if !recordable(c.url) {
            continue;
        }
        let s = score(&q, c);
        if s == 0 {
            continue;
        }
        let title = c.title.trim();
        match best.iter_mut().find(|(_, _, sug)| sug.url == c.url) {
            Some(entry) => {
                // Favori ET visité : meilleure note, plus un petit bonus.
                entry.0 = entry.0.max(s) + BOTH_BONUS;
                if c.kind == Kind::Bookmark {
                    entry.2.kind = Kind::Bookmark;
                }
                if entry.2.title.is_empty() && !title.is_empty() {
                    entry.2.title = clip(title, MAX_TITLE_CHARS);
                }
            }
            None => best.push((
                s,
                bare(c.url).len(),
                Suggestion { url: c.url.to_string(), title: clip(title, MAX_TITLE_CHARS), kind: c.kind },
            )),
        }
    }
    best.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then_with(|| a.2.url.cmp(&b.2.url)));
    best.into_iter().take(limit).map(|(_, _, s)| s).collect()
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

    fn b<'a>(url: &'a str, title: &'a str) -> Candidate<'a> {
        Candidate { url, title, kind: Kind::Bookmark, visits: 0 }
    }

    fn urls(v: &[Suggestion]) -> Vec<&str> {
        v.iter().map(|s| s.url.as_str()).collect()
    }

    #[test]
    fn prefix_beats_substring_and_root_first() {
        let c = [
            h("https://example.org/wiki/Rust", "Rust (langage)", 1),
            h("https://www.rust-lang.org/learn", "Learn Rust", 1),
            h("https://www.rust-lang.org/", "Rust", 1),
        ];
        let r = rank("rust", &c, 6);
        assert_eq!(urls(&r), ["https://www.rust-lang.org/", "https://www.rust-lang.org/learn", "https://example.org/wiki/Rust"]);
    }

    #[test]
    fn host_label_and_title_words_match() {
        let c = [h("https://docs.rs/serde", "Serde docs", 0), h("https://news.example.com/", "Les nouvelles du jour", 0)];
        assert_eq!(urls(&rank("example", &c, 6)), ["https://news.example.com/"]);
        assert_eq!(urls(&rank("nouv", &c, 6)), ["https://news.example.com/"]);
        assert_eq!(urls(&rank("SERDE", &c, 6)), ["https://docs.rs/serde"], "insensible à la casse");
        assert!(rank("zzz", &c, 6).is_empty());
    }

    #[test]
    fn bookmarks_and_visits_weigh_in() {
        let c = [h("https://a.org/x", "A", 0), h("https://b.org/x", "B", 5), b("https://c.org/x", "C")];
        assert_eq!(urls(&rank("/x", &c, 6)), ["https://c.org/x", "https://b.org/x", "https://a.org/x"]);
    }

    #[test]
    fn deduplicates_by_url_bookmark_wins() {
        let c = [h("https://a.org/", "", 3), b("https://a.org/", "Site A")];
        let r = rank("a.org", &c, 6);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].kind, Kind::Bookmark);
        assert_eq!(r[0].title, "Site A");
    }

    #[test]
    fn bounded_and_filtered() {
        let owned: Vec<String> = (0..30).map(|i| format!("https://s{i}.org/")).collect();
        let c: Vec<Candidate> = owned.iter().map(|u| h(u, "", 0)).collect();
        assert_eq!(rank("s", &c, 6).len(), 6);
        assert_eq!(rank("s", &c, 0).len(), 1, "au moins une");
        assert_eq!(rank("s", &c, 500).len(), MAX_SUGGESTIONS);
        assert!(rank("   ", &c, 6).is_empty());
        assert!(rank(&"s".repeat(MAX_QUERY_CHARS + 1), &c, 6).is_empty());
        let internal = [h("https://appassets.androidplatform.net/newtab.html", "Nouvel onglet", 9), h("javascript:alert(1)", "x", 1)];
        assert!(rank("n", &internal, 6).is_empty(), "pages internes et schémas non web écartés");
    }

    #[test]
    fn long_titles_are_clipped() {
        let long = "é".repeat(400);
        let c = [h("https://a.org/", &long, 0)];
        let r = rank("a.org", &c, 6);
        assert_eq!(r[0].title.chars().count(), MAX_TITLE_CHARS + 1);
        assert!(r[0].title.ends_with('…'));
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
