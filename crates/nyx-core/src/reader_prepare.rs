//! Mode lecture : de la sortie de l'extracteur à l'article prêt à afficher,
//! **partagé** par les coquilles (Android via `nyx-ffi/reader_api.rs`,
//! Windows via `nyx-win/reader.rs`). Pur, testé sur l'hôte.
//!
//! Entrée : l'objet JSON renvoyé par l'extracteur (Readability.js exécuté
//! dans la page — donc contenu fourni par le site, jamais fiable) et
//! l'adresse de la page. Sortie : article dont le HTML est nettoyé par
//! [`crate::reader`], titre / auteur / site déjà échappés, langue et sens
//! validés, temps de lecture.

use serde_json::{json, Value};

use crate::reader;

/// En deçà, ce n'est pas un article (menu, page d'accueil, formulaire…).
const MIN_WORDS: usize = 60;
const MIN_CJK: usize = 150;

/// Longueur maximale gardée du titre, de l'auteur, du nom du site.
pub const MAX_TITLE: usize = 300;
const MAX_META: usize = 160;

/// Article prêt à insérer dans la page de lecture : `title`, `site`,
/// `byline` et `html` sont du HTML sûr ; `lang` / `dir` validés ou vides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    pub title: String,
    pub site: String,
    pub byline: String,
    pub lang: String,
    pub dir: String,
    pub html: String,
    pub minutes: usize,
    pub words: usize,
}

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Texte d'une ligne : espaces normalisés, borné en caractères.
fn one_line(s: &str, max: usize) -> String {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = joined.chars().take(max).collect();
    if joined.chars().count() > max {
        out.push('…');
    }
    out
}

/// Hôte de la page sans `www.` (nom de site de repli).
fn host_of(page_url: &str) -> String {
    ::url::Url::parse(page_url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()))
        .unwrap_or_default()
}

/// Article nettoyé, ou `None` si rien de lisible (JSON invalide, texte trop court).
pub fn prepare_article(extracted: &str, page_url: &str) -> Option<Prepared> {
    let v = serde_json::from_str::<Value>(extracted).ok().filter(Value::is_object)?;
    let article = reader::sanitize(field(&v, "content"), page_url);
    if article.words < MIN_WORDS && article.cjk_chars < MIN_CJK {
        return None;
    }
    let host = host_of(page_url);
    let title = one_line(field(&v, "title"), MAX_TITLE);
    let site = one_line(field(&v, "siteName"), MAX_META);
    let byline = one_line(field(&v, "byline"), MAX_META);
    let dir = match field(&v, "dir").trim().to_ascii_lowercase().as_str() {
        d @ ("ltr" | "rtl") => d.to_string(),
        _ => String::new(),
    };
    Some(Prepared {
        title: reader::escape_html_text(if title.is_empty() { &host } else { &title }),
        site: reader::escape_html_text(if site.is_empty() { &host } else { &site }),
        // Auteur identique au site (fréquent) : affiché une seule fois.
        byline: if byline == site { String::new() } else { reader::escape_html_text(&byline) },
        lang: reader::clean_lang(field(&v, "lang")).unwrap_or_default(),
        dir,
        minutes: article.reading_minutes(),
        words: article.words,
        html: article.html,
    })
}

/// `{"found":false}` si rien de lisible ; sinon
/// `{"found":true,"title","byline","site","lang","dir","html","minutes","words"}`
/// (format du pont Android `NyxReader.prepare`).
pub fn prepare(extracted: &str, page_url: &str) -> String {
    match prepare_article(extracted, page_url) {
        None => json!({ "found": false }).to_string(),
        Some(p) => json!({
            "found": true,
            "title": p.title,
            "site": p.site,
            "byline": p.byline,
            "lang": p.lang,
            "dir": p.dir,
            "html": p.html,
            "minutes": p.minutes,
            "words": p.words,
        })
        .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(n: usize) -> String {
        "mot ".repeat(n)
    }

    #[test]
    fn rejects_garbage_and_short_pages() {
        for input in ["", "null", "[]", "\"x\"", "{", "{\"content\":\"<p>court</p>\"}"] {
            let out: Value = serde_json::from_str(&prepare(input, "https://a.fr/")).unwrap();
            assert_eq!(out["found"], false, "{input}");
            assert!(prepare_article(input, "https://a.fr/").is_none());
        }
    }

    #[test]
    fn prepares_article() {
        let input = json!({
            "title": "  Un <titre>\n piégé ",
            "byline": "Jeanne",
            "siteName": "",
            "lang": "fr\" onload=x",
            "dir": "RTL",
            "content": format!("<p onclick=x>{}</p><script>alert(1)</script>", words(500)),
        })
        .to_string();
        let out: Value = serde_json::from_str(&prepare(&input, "https://www.journal.fr/a")).unwrap();
        assert_eq!(out["found"], true);
        assert_eq!(out["title"], "Un &lt;titre&gt; piégé");
        assert_eq!(out["site"], "journal.fr");
        assert_eq!(out["byline"], "Jeanne");
        assert_eq!(out["lang"], "");
        assert_eq!(out["dir"], "rtl");
        assert_eq!(out["minutes"], 3);
        let html = out["html"].as_str().unwrap();
        assert!(html.starts_with("<p>mot "));
        assert!(!html.contains("script") && !html.contains("onclick"));
    }

    #[test]
    fn title_falls_back_to_host_and_byline_dedup() {
        let input = json!({ "title": "", "byline": "Le Site", "siteName": "Le Site", "content": words(100) }).to_string();
        let p = prepare_article(&input, "https://le-site.org/x").unwrap();
        assert_eq!(p.title, "le-site.org");
        assert_eq!(p.site, "Le Site");
        assert_eq!(p.byline, "");
    }

    #[test]
    fn long_title_is_bounded() {
        let input = json!({ "title": "t".repeat(1000), "content": words(100) }).to_string();
        let p = prepare_article(&input, "https://a.fr/").unwrap();
        assert_eq!(p.title.chars().count(), MAX_TITLE + 1);
    }
}
