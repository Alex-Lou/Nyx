//! Suggestions de la barre d'adresse — logique pure partagée par les
//! coquilles (Android via `nyx-ffi`, Windows via `nyx-win`).
//!
//! • Locales : favoris et historique du coffre qui contiennent le texte
//!   tapé, classés par [`rank`] (aucun réseau). Chaque coquille fournit son
//!   filtre de pages enregistrables (`keep`) : ses pages internes n'ont pas
//!   la même origine.
//! • Distantes, facultatives : recherches proposées par DuckDuckGo. Seul
//!   [`remote_allowed`] décide si un texte peut partir ; [`remote_url`]
//!   construit la requête, [`parse_remote`] lit la réponse bornée. Jamais
//!   en navigation privée (décidé par l'appelant), jamais de cookie.

use serde::Serialize;

use crate::url::form_encode;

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

/// Point d'accès des suggestions DuckDuckGo (`type=list` :
/// `["texte", ["suggestion", …]]`).
pub const REMOTE_ENDPOINT: &str = "https://duckduckgo.com/ac/";

/// Réponse distante lue au plus (octets).
pub const MAX_REMOTE_BYTES: usize = 32 * 1024;

/// Texte envoyé à DuckDuckGo au plus (caractères).
const MAX_REMOTE_CHARS: usize = 80;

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
/// seules les URL acceptées par `keep` restent (pages internes et schémas
/// non web écartés par l'appelant) ; au plus `limit` (borné à
/// [`MAX_SUGGESTIONS`]).
pub fn rank(query: &str, candidates: &[Candidate], limit: usize, keep: impl Fn(&str) -> bool) -> Vec<Suggestion> {
    let q = query.trim().to_lowercase();
    let limit = limit.clamp(1, MAX_SUGGESTIONS);
    if q.is_empty() || q.chars().count() > MAX_QUERY_CHARS {
        return Vec::new();
    }
    // (score, longueur de l'URL nue, suggestion), dédoublonné par URL.
    let mut best: Vec<(i64, usize, Suggestion)> = Vec::new();
    for c in candidates {
        if !keep(c.url) {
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

// ── Suggestions distantes (DuckDuckGo) ──────────────────────────────────

/// `host[:port][?…|#…]` ressemble-t-il à un nom de domaine (au moins deux
/// étiquettes, la dernière faite de 2 lettres ou plus) ?
fn looks_like_domain(t: &str) -> bool {
    let host = t.split(['?', '#']).next().unwrap_or("");
    let host = match host.rsplit_once(':') {
        Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => h,
        Some(_) => return false,
        None => host,
    };
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let label_ok = |l: &&str| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-');
    let tld = labels[labels.len() - 1];
    labels.iter().all(label_ok) && tld.chars().count() >= 2 && tld.chars().all(char::is_alphabetic)
}

/// Commence par une adresse IPv4 (`d.d.d.d`, 1 à 3 chiffres par groupe) ?
fn starts_with_ipv4(t: &str) -> bool {
    let mut rest = t;
    for i in 0..4 {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=3).contains(&digits) {
            return false;
        }
        rest = &rest[digits..];
        if i < 3 {
            match rest.strip_prefix('.') {
                Some(r) => rest = r,
                None => return false,
            }
        }
    }
    true
}

/// `scheme:` en tête (lettre puis lettres, chiffres, `+`, `.`, `-`) ?
fn starts_with_scheme(t: &str) -> bool {
    let Some((scheme, _)) = t.split_once(':') else { return false };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

/// Mot de passe probable : un seul mot d'au moins 8 caractères mêlant au
/// moins trois familles (minuscules, majuscules, chiffres, symboles).
fn looks_like_password(t: &str) -> bool {
    if t.chars().count() < 8 || t.contains(char::is_whitespace) {
        return false;
    }
    let families = [
        t.chars().any(char::is_lowercase),
        t.chars().any(char::is_uppercase),
        t.chars().any(|c| c.is_ascii_digit()),
        t.chars().any(|c| !c.is_alphanumeric()),
    ];
    families.iter().filter(|f| **f).count() >= 3
}

/// Texte qui peut partir chez DuckDuckGo : ni adresse (schéma, domaine,
/// IP, `localhost`, e-mail, chemin), ni mot de passe probable, ni trop
/// court (moins de 2 caractères) ou trop long (plus de 80). Mêmes règles
/// que la coquille Android (`Suggestions.remoteAllowed`).
pub fn remote_allowed(text: &str) -> bool {
    let t = text.trim();
    let len = t.chars().count();
    if !(2..=MAX_REMOTE_CHARS).contains(&len) {
        return false;
    }
    if t.contains("://") || (starts_with_scheme(t) && !t.contains(' ')) {
        return false;
    }
    if t.contains(' ') {
        return true;
    }
    let lower = t.to_lowercase();
    if lower.starts_with("www.") || lower.starts_with("localhost") || t.contains('@') || t.contains('/') {
        return false;
    }
    if looks_like_domain(t) || starts_with_ipv4(t) {
        return false;
    }
    !looks_like_password(t)
}

/// URL de la requête distante (`None` si le texte ne doit pas partir).
pub fn remote_url(text: &str) -> Option<String> {
    remote_allowed(text).then(|| format!("{REMOTE_ENDPOINT}?q={}&type=list", form_encode(text.trim())))
}

/// Recherches proposées lues dans la réponse `["texte", ["…", …]]` : non
/// vides, pas plus longues que [`MAX_QUERY_CHARS`], différentes du texte
/// tapé (casse ignorée), dédoublonnées, au plus `max`. Réponse illisible
/// ou trop grande : aucune.
pub fn parse_remote(body: &str, text: &str, max: usize) -> Vec<String> {
    if body.len() > MAX_REMOTE_BYTES {
        return Vec::new();
    }
    let Ok(serde_json::Value::Array(top)) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(serde_json::Value::Array(phrases)) = top.get(1) else { return Vec::new() };
    let typed = text.trim().to_lowercase();
    let mut out: Vec<String> = Vec::new();
    for p in phrases {
        if out.len() >= max {
            break;
        }
        let Some(p) = p.as_str().map(str::trim) else { continue };
        let lower = p.to_lowercase();
        if p.is_empty()
            || p.chars().count() > MAX_QUERY_CHARS
            || p.chars().any(char::is_control)
            || lower == typed
            || out.iter().any(|o| o.to_lowercase() == lower)
        {
            continue;
        }
        out.push(p.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn web(url: &str) -> bool {
        url.starts_with("https://") || url.starts_with("http://")
    }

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
        let r = rank("rust", &c, 6, web);
        assert_eq!(urls(&r), ["https://www.rust-lang.org/", "https://www.rust-lang.org/learn", "https://example.org/wiki/Rust"]);
    }

    #[test]
    fn host_label_and_title_words_match() {
        let c = [h("https://docs.rs/serde", "Serde docs", 0), h("https://news.example.com/", "Les nouvelles du jour", 0)];
        assert_eq!(urls(&rank("example", &c, 6, web)), ["https://news.example.com/"]);
        assert_eq!(urls(&rank("nouv", &c, 6, web)), ["https://news.example.com/"]);
        assert_eq!(urls(&rank("SERDE", &c, 6, web)), ["https://docs.rs/serde"], "insensible à la casse");
        assert!(rank("zzz", &c, 6, web).is_empty());
    }

    #[test]
    fn bookmarks_and_visits_weigh_in() {
        let c = [h("https://a.org/x", "A", 0), h("https://b.org/x", "B", 5), b("https://c.org/x", "C")];
        assert_eq!(urls(&rank("/x", &c, 6, web)), ["https://c.org/x", "https://b.org/x", "https://a.org/x"]);
    }

    #[test]
    fn deduplicates_by_url_bookmark_wins() {
        let c = [h("https://a.org/", "", 3), b("https://a.org/", "Site A")];
        let r = rank("a.org", &c, 6, web);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].kind, Kind::Bookmark);
        assert_eq!(r[0].title, "Site A");
    }

    #[test]
    fn bounded_and_filtered() {
        let owned: Vec<String> = (0..30).map(|i| format!("https://s{i}.org/")).collect();
        let c: Vec<Candidate> = owned.iter().map(|u| h(u, "", 0)).collect();
        assert_eq!(rank("s", &c, 6, web).len(), 6);
        assert_eq!(rank("s", &c, 0, web).len(), 1, "au moins une");
        assert_eq!(rank("s", &c, 500, web).len(), MAX_SUGGESTIONS);
        assert!(rank("   ", &c, 6, web).is_empty());
        assert!(rank(&"s".repeat(MAX_QUERY_CHARS + 1), &c, 6, web).is_empty());
        let odd = [h("javascript:alert(1)", "s", 1), h("https://nyx.localhost/settings", "s", 1)];
        assert!(rank("s", &odd, 6, |u| web(u) && !u.contains("nyx.localhost")).is_empty(), "filtre de l'appelant");
    }

    #[test]
    fn long_titles_are_clipped() {
        let long = "é".repeat(400);
        let c = [h("https://a.org/", &long, 0)];
        let r = rank("a.org", &c, 6, web);
        assert_eq!(r[0].title.chars().count(), MAX_TITLE_CHARS + 1);
        assert!(r[0].title.ends_with('…'));
    }

    #[test]
    fn remote_refuses_addresses() {
        for t in [
            "https://exemple.fr",
            "exemple.fr",
            "exemple.fr/page",
            "Sous.Domaine.Exemple.com:8080",
            "exemple.fr?q=1",
            "www.exemple",
            "localhost:3000",
            "192.168.1.1",
            "10.0.0.1:80",
            "moi@exemple.fr",
            "mailto:moi",
            "javascript:alert(1)",
            "data:text/html,x",
            "a/b",
        ] {
            assert!(!remote_allowed(t), "{t}");
            assert_eq!(remote_url(t), None, "{t}");
        }
    }

    #[test]
    fn remote_refuses_passwords_and_bad_lengths() {
        for t in ["Hunter2!", "s3cretPASS", "P@ssw0rd", "x", " ", "", &"a".repeat(81)] {
            assert!(!remote_allowed(t), "{t:?}");
        }
        // Mot long d'une ou deux familles : une recherche ordinaire.
        for t in ["anticonstitutionnellement", "rust", "météo", "RER", "iphone15", "covid19"] {
            assert!(remote_allowed(t), "{t}");
        }
    }

    #[test]
    fn remote_accepts_phrases() {
        for t in ["météo paris", "comment faire des crêpes", "rust: ownership", "c++ tutorial", "Hunter2! recette"] {
            assert!(remote_allowed(t), "{t}");
        }
        assert_eq!(remote_url(" météo paris ").as_deref(), Some("https://duckduckgo.com/ac/?q=m%C3%A9t%C3%A9o+paris&type=list"));
        assert!(remote_url("a&b=c d").is_some_and(|u| u.contains("q=a%26b%3Dc+d&type=list")), "requête encodée");
    }

    #[test]
    fn parses_ddg_list_response() {
        let body = r#"["rust",["rust","Rust lang","rust lang","rust book","","   ","x\u0007y"]]"#;
        assert_eq!(parse_remote(body, "Rust", 6), ["Rust lang", "rust book"]);
        assert_eq!(parse_remote(body, "rust", 1), ["Rust lang"]);
        for bad in ["", "null", "{}", r#"["rust"]"#, r#"["rust","x"]"#, r#"["rust",[1,2]]"#, "[[", ] {
            assert!(parse_remote(bad, "rust", 6).is_empty(), "{bad}");
        }
        let long = format!(r#"["r",["{}"]]"#, "a".repeat(MAX_QUERY_CHARS + 1));
        assert!(parse_remote(&long, "r", 6).is_empty());
        let huge = format!(r#"["r",["{}"]]"#, "a".repeat(MAX_REMOTE_BYTES));
        assert!(parse_remote(&huge, "r", 6).is_empty());
    }
}
