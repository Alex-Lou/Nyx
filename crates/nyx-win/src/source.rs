//! « Voir le code source » — instantané du DOM rendu en lecture seule
//! (`nyx://source?tab=<n>`). Pur, testé sur l'hôte.
//!
//! L'instantané (`document.documentElement.outerHTML`) vient de la page :
//! il est traité comme du texte hostile. Un mini-lexeur HTML le découpe en
//! jetons (balises, attributs, chaînes, commentaires) pour la coloration ;
//! TOUT est échappé, rien n'est jamais interprété. La page du visualiseur
//! n'exécute qu'un seul script — le sien, autorisé par son empreinte
//! SHA-256 dans la CSP (bouton « Copier »).

use std::collections::VecDeque;

use nyx_core::theme;
use nyx_core::url::html_escape;
use serde::Deserialize;

use crate::tabs::TabId;

/// Taille max d'un instantané conservé (octets UTF-8).
pub const MAX_SNAPSHOT_BYTES: usize = 2 * 1024 * 1024;
/// Instantanés gardés en mémoire (les plus anciens sont oubliés).
pub const KEPT_SNAPSHOTS: usize = 4;

/// Script injecté dans l'onglet : renvoie le DOM courant, tronqué côté page
/// (en caractères UTF-16, revérifié en octets côté Rust).
pub const SNAPSHOT_JS: &str = "(() => { const h = document.documentElement ? \
    document.documentElement.outerHTML : ''; const max = 2097152; \
    return { html: h.length > max ? h.slice(0, max) : h, truncated: h.length > max }; })()";

/// Script du bouton « Copier » (seul script de la page, cf. [`SOURCE_CSP`]).
pub const COPY_JS: &str = "document.getElementById('copy').addEventListener('click',()=>{\
const t=Array.from(document.querySelectorAll('#src .l'),e=>e.textContent).join('\\n');\
navigator.clipboard.writeText(t).then(()=>{document.getElementById('copy').textContent='Copié';});});";

/// CSP du visualiseur : aucune ressource, styles inline, et le seul script
/// [`COPY_JS`] (empreinte vérifiée par les tests).
pub const SOURCE_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; \
    script-src 'sha256-caATfaoOCBx+aGiGrILjed/vkedLbmQfFfphTVlOpqI='; \
    base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Instantané pris dans un onglet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub tab: TabId,
    /// URL de l'onglet selon WebView2 (jamais déclarée par la page).
    pub url: String,
    /// Heure de capture, déjà formatée (`HH:MM:SS`).
    pub time: String,
    pub html: String,
    pub truncated: bool,
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    html: String,
    #[serde(default)]
    truncated: bool,
}

/// Résultat JSON de [`SNAPSHOT_JS`] → instantané (re-tronqué en octets).
pub fn parse_snapshot(json: &str, tab: TabId, url: &str, time: &str) -> Option<Snapshot> {
    let raw: Raw = serde_json::from_str(json).ok()?;
    let (html, cut) = truncate(raw.html, MAX_SNAPSHOT_BYTES);
    Some(Snapshot { tab, url: url.to_string(), time: time.to_string(), html, truncated: raw.truncated || cut })
}

/// Tronque à `max` octets sur une frontière de caractère.
pub fn truncate(mut s: String, max: usize) -> (String, bool) {
    if s.len() <= max {
        return (s, false);
    }
    let mut cut = max;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    s.truncate(cut);
    (s, true)
}

/// Derniers instantanés, un par onglet source.
#[derive(Debug, Default)]
pub struct Snapshots(VecDeque<Snapshot>);

impl Snapshots {
    pub fn put(&mut self, snap: Snapshot) {
        self.0.retain(|s| s.tab != snap.tab);
        self.0.push_back(snap);
        while self.0.len() > KEPT_SNAPSHOTS {
            self.0.pop_front();
        }
    }

    pub fn get(&self, tab: TabId) -> Option<&Snapshot> {
        self.0.iter().find(|s| s.tab == tab)
    }
}

/// Catégorie d'un jeton (classe CSS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    /// `<div`, `</div`, `>`, `/>`.
    Tag,
    Attr,
    /// Valeur d'attribut (entre guillemets ou nue).
    Str,
    Comment,
    /// `<!doctype …>`, `<?…?>`.
    Doctype,
}

impl Kind {
    fn class(self) -> Option<&'static str> {
        match self {
            Kind::Text => None,
            Kind::Tag => Some("t"),
            Kind::Attr => Some("a"),
            Kind::Str => Some("s"),
            Kind::Comment => Some("c"),
            Kind::Doctype => Some("d"),
        }
    }
}

/// Découpe `src` en jetons contigus (leur concaténation redonne `src`).
/// Tolérant : jamais de panique ni de boucle, quelle que soit l'entrée.
pub fn tokenize(src: &str) -> Vec<(Kind, &str)> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut text_start = 0;
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &src[i..];
        let next = b.get(i + 1).copied().unwrap_or(0);
        let markup = next.is_ascii_alphabetic() || next == b'/' || next == b'!' || next == b'?';
        if !markup {
            i += 1;
            continue;
        }
        if text_start < i {
            out.push((Kind::Text, &src[text_start..i]));
        }
        if let Some(body) = rest.strip_prefix("<!--") {
            let end = body.find("-->").map_or(rest.len(), |p| p + 4 + 3);
            out.push((Kind::Comment, &rest[..end]));
            i += end;
        } else if next == b'!' || next == b'?' {
            let end = rest.find('>').map_or(rest.len(), |p| p + 1);
            out.push((Kind::Doctype, &rest[..end]));
            i += end;
        } else {
            let (end, opened) = tag(src, i, &mut out);
            i = end;
            // Contenu brut : jamais de balise dans <script>, <style>…
            if let Some(name) = opened.filter(|n| RAW_TEXT.iter().any(|r| n.eq_ignore_ascii_case(r))) {
                let close = find_ci(&src[i..], &format!("</{name}")).map_or(src.len(), |p| i + p);
                if close > i {
                    out.push((Kind::Text, &src[i..close]));
                }
                i = close;
            }
        }
        text_start = i;
    }
    if text_start < b.len() {
        out.push((Kind::Text, &src[text_start..]));
    }
    out
}

/// Éléments à contenu brut (aucune balise reconnue dedans).
const RAW_TEXT: [&str; 4] = ["script", "style", "textarea", "title"];

/// Lit une balise à partir de `start` (`<` + nom), pousse ses jetons et
/// renvoie l'indice après `>` et, pour une ouverture fermée par `>`, son nom.
fn tag<'a>(src: &'a str, start: usize, out: &mut Vec<(Kind, &'a str)>) -> (usize, Option<&'a str>) {
    let b = src.as_bytes();
    let mut i = start + 1;
    let closing = b.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let name_start = i;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
        i += 1;
    }
    let name = (!closing).then(|| &src[name_start..i]);
    out.push((Kind::Tag, &src[start..i]));
    loop {
        let ws = i;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if ws < i {
            out.push((Kind::Text, &src[ws..i]));
        }
        if i >= b.len() {
            return (i, None);
        }
        if b[i] == b'>' {
            out.push((Kind::Tag, &src[i..=i]));
            return (i + 1, name);
        }
        if b[i] == b'/' && b.get(i + 1) == Some(&b'>') {
            out.push((Kind::Tag, &src[i..i + 2]));
            return (i + 2, None);
        }
        // Nom d'attribut.
        let name = i;
        while i < b.len()
            && !b[i].is_ascii_whitespace()
            && !matches!(b[i], b'=' | b'>')
            && !(b[i] == b'/' && b.get(i + 1) == Some(&b'>'))
        {
            i += 1;
        }
        if name < i {
            out.push((Kind::Attr, &src[name..i]));
        }
        if b.get(i) == Some(&b'=') {
            out.push((Kind::Text, &src[i..=i]));
            i += 1;
            let value = i;
            match b.get(i) {
                Some(&q @ (b'"' | b'\'')) => {
                    i = src[i + 1..].find(q as char).map_or(b.len(), |p| i + 1 + p + 1);
                }
                _ => {
                    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                        i += 1;
                    }
                }
            }
            if value < i {
                out.push((Kind::Str, &src[value..i]));
            }
        } else if name == i {
            // Octet inattendu (`/` isolé…) : consommé comme texte.
            let next = src[i..].chars().next().map_or(1, char::len_utf8);
            out.push((Kind::Text, &src[i..i + next]));
            i += next;
        }
    }
}

fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    (0..h.len().saturating_sub(n.len()) + 1).find(|&p| h.len() >= p + n.len() && h[p..p + n.len()].eq_ignore_ascii_case(n))
}

/// Jetons → lignes HTML échappées (`<span class="l">…</span>` par ligne,
/// numérotées en CSS). Un jeton multi-ligne est coupé à chaque saut.
pub fn highlight(src: &str) -> String {
    let mut html = String::with_capacity(src.len() * 2);
    html.push_str("<span class=\"l\">");
    for (kind, text) in tokenize(src) {
        let mut first = true;
        for part in text.split('\n') {
            if !first {
                html.push_str("</span>\n<span class=\"l\">");
            }
            first = false;
            let part = part.strip_suffix('\r').unwrap_or(part);
            if part.is_empty() {
                continue;
            }
            match kind.class() {
                Some(class) => {
                    html.push_str("<span class=\"");
                    html.push_str(class);
                    html.push_str("\">");
                    html.push_str(&html_escape(part));
                    html.push_str("</span>");
                }
                None => html.push_str(&html_escape(part)),
            }
        }
    }
    html.push_str("</span>");
    html
}

/// Page du visualiseur. `snap = None` : instantané indisponible.
pub fn page_html(snap: Option<&Snapshot>) -> String {
    let (header, body) = match snap {
        Some(s) => {
            let note = if s.truncated { " — tronqué à 2 Mo" } else { "" };
            (
                format!("Instantané du DOM — {} — {}{note}", html_escape(&s.url), html_escape(&s.time)),
                format!("<pre id=\"src\">{}</pre>", highlight(&s.html)),
            )
        }
        None => (
            "Instantané du DOM".to_string(),
            "<p class=\"none\">Instantané indisponible (onglet fermé ou trop ancien). \
             Rouvre « Voir le code source » depuis le menu ⋮.</p>"
                .to_string(),
        ),
    };
    format!(
        "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\"><title>Code source</title>{tokens}\
<style>{css}</style></head><body><header><h1>{header}</h1>\
<button id=\"copy\" type=\"button\">Copier</button></header>{body}<script>{COPY_JS}</script></body></html>",
        tokens = theme::ROOT,
        css = VIEWER_CSS,
    )
}

/// Styles communs du visualiseur de source et de la console.
pub const VIEWER_CSS: &str = "body{margin:0;background:var(--nyx-deep);color:var(--nyx-text);\
font:13px 'Segoe UI',system-ui,sans-serif}\
header{position:sticky;top:0;display:flex;gap:12px;align-items:center;padding:10px 16px;\
background:var(--nyx-surface);border-bottom:1px solid var(--nyx-border)}\
h1{flex:1;margin:0;font-size:13px;font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}\
button,.f{background:var(--nyx-raised);color:var(--nyx-text);border:1px solid var(--nyx-border);\
border-radius:6px;padding:4px 12px;font:inherit;text-decoration:none;cursor:pointer}\
.f.on{border-color:var(--nyx-aurora);color:var(--nyx-aurora)}\
pre{margin:0;padding:8px 0;font:12px/1.5 Consolas,'Cascadia Mono',monospace;counter-reset:n;white-space:pre-wrap;word-break:break-all}\
.l{display:block;padding-left:64px;position:relative;min-height:1.5em}\
.l::before{counter-increment:n;content:counter(n);position:absolute;left:0;width:52px;text-align:right;\
color:var(--nyx-ghost);user-select:none}\
.t{color:var(--nyx-aurora)}.a{color:var(--nyx-star)}.s{color:#e6c07b}.c{color:var(--nyx-ghost);font-style:italic}\
.d{color:var(--nyx-dim)}.none{padding:24px 16px;color:var(--nyx-dim)}";

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<(Kind, &str)> {
        let t = tokenize(src);
        assert_eq!(t.iter().map(|(_, s)| *s).collect::<String>(), src, "concaténation = source");
        t
    }

    #[test]
    fn tokenizes_tags_attributes_strings() {
        let t = kinds(r#"<a href="x.html" class='b' hidden data-n=3>lien</a>"#);
        assert_eq!(
            t,
            vec![
                (Kind::Tag, "<a"),
                (Kind::Text, " "),
                (Kind::Attr, "href"),
                (Kind::Text, "="),
                (Kind::Str, "\"x.html\""),
                (Kind::Text, " "),
                (Kind::Attr, "class"),
                (Kind::Text, "="),
                (Kind::Str, "'b'"),
                (Kind::Text, " "),
                (Kind::Attr, "hidden"),
                (Kind::Text, " "),
                (Kind::Attr, "data-n"),
                (Kind::Text, "="),
                (Kind::Str, "3"),
                (Kind::Tag, ">"),
                (Kind::Text, "lien"),
                (Kind::Tag, "</a"),
                (Kind::Tag, ">"),
            ]
        );
    }

    #[test]
    fn comments_doctype_selfclosing() {
        let t = kinds("<!DOCTYPE html><!-- a > b --><br/>x < y");
        assert_eq!(t[0], (Kind::Doctype, "<!DOCTYPE html>"));
        assert_eq!(t[1], (Kind::Comment, "<!-- a > b -->"));
        assert_eq!(t[2], (Kind::Tag, "<br"));
        assert_eq!(t[3], (Kind::Tag, "/>"));
        assert_eq!(t[4], (Kind::Text, "x < y"));
    }

    #[test]
    fn hostile_input_never_panics() {
        for src in [
            "<", "<a", "<a href=\"", "<!--", "<!", "<a b='é", "<é>", "<a/b>", "<a =x>", "</", "<a\n\n>",
            "<script>if(a<b){}</script>", "\u{0}<\u{0}>", "<a href=x/>", "<<<<>>>", "<a \"q\">",
        ] {
            kinds(src);
            let html = highlight(src);
            assert!(!html.contains("<a") && !html.contains("<script") && !html.contains("<é"), "{src} → {html}");
        }
    }

    #[test]
    fn script_content_is_text() {
        let t = kinds("<script>if (a<b && c>d) {}</script><p>");
        assert!(t.contains(&(Kind::Tag, "<script")) && t.contains(&(Kind::Tag, "</script")));
        assert!(!t.contains(&(Kind::Tag, "<b")), "{t:?}");
    }

    #[test]
    fn highlight_escapes_and_numbers_lines() {
        let html = highlight("<p title=\"<x>\">a&b\r\n</p>");
        assert_eq!(html.matches("<span class=\"l\">").count(), 2);
        assert!(html.contains("&lt;p") && html.contains("&quot;&lt;x&gt;&quot;") && html.contains("a&amp;b"));
        assert!(!html.contains('\r'));
        assert!(html.contains("<span class=\"t\">&lt;/p</span>"));
    }

    #[test]
    fn page_is_inert() {
        let snap = Snapshot {
            tab: 1,
            url: "https://e.com/?q=<script>".into(),
            time: "12:00:00".into(),
            html: "<script>alert(1)</script>".into(),
            truncated: true,
        };
        let page = page_html(Some(&snap));
        assert!(page.contains("Instantané du DOM — https://e.com/?q=&lt;script&gt; — 12:00:00 — tronqué"));
        assert_eq!(page.matches("<script>").count(), 1, "seul le script Copier");
        assert!(page.contains(&format!("<script>{COPY_JS}</script>")));
        assert!(page_html(None).contains("indisponible"));
    }

    #[test]
    fn csp_hash_matches_copy_script() {
        use base64::Engine;
        use sha2::{Digest, Sha256};
        let hash = base64::engine::general_purpose::STANDARD.encode(Sha256::digest(COPY_JS.as_bytes()));
        assert!(SOURCE_CSP.contains(&format!("'sha256-{hash}'")), "empreinte attendue : {hash}");
        assert!(SOURCE_CSP.starts_with("default-src 'none'") && !SOURCE_CSP.contains("unsafe-eval"));
        assert!(!SOURCE_CSP.contains("script-src 'unsafe-inline'"));
    }

    #[test]
    fn snapshot_parsing_and_store() {
        let s = parse_snapshot(r#"{"html":"<p>é</p>","truncated":false}"#, 3, "https://a/", "t").expect("snap");
        assert_eq!((s.tab, s.html.as_str(), s.truncated), (3, "<p>é</p>", false));
        assert!(parse_snapshot("null", 1, "", "").is_none());
        assert_eq!(truncate("aé".into(), 2), ("a".to_string(), true));
        let mut store = Snapshots::default();
        for tab in 1..=6 {
            store.put(Snapshot { tab, ..s.clone() });
        }
        assert!(store.get(1).is_none() && store.get(2).is_none() && store.get(6).is_some());
        store.put(Snapshot { tab: 6, html: "x".into(), ..s.clone() });
        assert_eq!(store.get(6).map(|s| s.html.as_str()), Some("x"));
    }
}
