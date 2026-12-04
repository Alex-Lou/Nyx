//! Mode lecture (menu ⋮ « Mode lecture », F9) — modèle pur, testé sur l'hôte.
//!
//!  1. Extraction DANS la page : Readability.js + `extract.js` (mêmes
//!     fichiers qu'Android, `assets/reader/`), enveloppés dans une fonction
//!     anonyme ([`SCRIPT`]) et exécutés par `ExecuteScript` (wry
//!     `evaluate_script_with_callback`). Aucune globale ajoutée à la page,
//!     rien de téléchargé.
//!  2. Nettoyage en Rust (`nyx_core::reader_prepare`, liste blanche stricte
//!     de `nyx_core::reader`), sur un fil de travail.
//!  3. Affichage : page interne `https://nyx.localhost/lecture?a=<jeton>`,
//!     chargée dans l'onglet (Précédent revient à la page). Jeton aléatoire
//!     de 128 bits : une page web ne peut pas deviner l'adresse d'un
//!     article lu dans un autre onglet. CSP [`READER_CSP`] : AUCUN script ;
//!     A− / A+ et police avec / sans empattements en CSS pur (boutons radio
//!     cachés), donc non retenus d'une lecture à l'autre.
//!
//! Le contenu affiché vient d'un site : la page de lecture n'est jamais
//! une page interne « de confiance » (`nav::is_trusted`) — un lien de
//! l'article vers `https://nyx.localhost/history/clear` ne déclenche rien.

use std::collections::VecDeque;
use std::sync::LazyLock;

use nyx_core::reader_prepare::Prepared;
use nyx_core::theme;

use crate::nav;

const READABILITY: &str = include_str!("../../../assets/reader/Readability.js");
const EXTRACT: &str = include_str!("../../../assets/reader/extract.js");

/// Script d'extraction : sa valeur (objet ou `null`) est le résultat
/// d'`ExecuteScript`, en JSON. `module` vaut `undefined` : Readability ne
/// s'exporte nulle part.
pub static SCRIPT: LazyLock<String> = LazyLock::new(|| {
    format!("(function (module) {{\n{READABILITY}\n;\n{EXTRACT}\nreturn nyxReaderExtract();\n}})(undefined);")
});

/// Chemin de la page de lecture (`https://nyx.localhost/lecture?a=…`).
pub const READER_PATH: &str = "lecture";

/// CSP de la page de lecture : ni script, ni cadre, ni formulaire ; images
/// https / `data:` (passent encore par le bloqueur NyxGuard de l'onglet).
pub const READER_CSP: &str = "default-src 'none'; img-src https: data:; style-src 'unsafe-inline'; \
                              base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Articles gardés en mémoire (les plus anciens oubliés d'abord).
const KEEP: usize = 8;

/// Tailles de texte proposées (px) ; [`DEFAULT_SIZE`] = 19 px comme Android.
const SIZES: [u16; 7] = [15, 17, 19, 21, 24, 27, 30];
const DEFAULT_SIZE: usize = 2;

const SERIF: &str = "'Noto Serif', 'Source Serif Pro', Cambria, Georgia, serif";
const SANS: &str = "'Segoe UI Variable Text', 'Segoe UI', system-ui, sans-serif";

/// Page lisible ? http(s) hors pages internes, comme les outils du menu.
pub fn can_read(url: &str) -> bool {
    crate::menu::can_inspect(url)
}

/// Adresse de la page de lecture d'un article.
pub fn url(token: &str) -> String {
    format!("{}{READER_PATH}?a={token}", nav::INTERNAL_ORIGIN)
}

/// Jeton d'une adresse de lecture (`a=` : 32 chiffres hexadécimaux), sinon vide.
pub fn token_param(query: &str) -> String {
    nav::query_param(query, "a")
        .filter(|t| t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

/// Article prêt à afficher et page d'où il vient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub token: String,
    pub page_url: String,
    pub article: Prepared,
}

/// Derniers articles ouverts (mémoire seulement, jamais écrits).
#[derive(Debug, Default)]
pub struct Store {
    entries: VecDeque<Entry>,
}

impl Store {
    /// Garde l'article sous un jeton neuf (`random` : 16 octets aléatoires).
    pub fn put(&mut self, article: Prepared, page_url: &str, random: [u8; 16]) -> String {
        let token: String = random.iter().map(|b| format!("{b:02x}")).collect();
        if self.entries.len() >= KEEP {
            self.entries.pop_front();
        }
        self.entries.push_back(Entry { token: token.clone(), page_url: page_url.to_owned(), article });
        token
    }

    pub fn get(&self, token: &str) -> Option<&Entry> {
        if token.is_empty() {
            return None;
        }
        self.entries.iter().find(|e| e.token == token)
    }
}

/// Document HTML de la page de lecture (`None` : article oublié).
pub fn page_html(entry: Option<&Entry>) -> String {
    let Some(entry) = entry else {
        return frame(
            "",
            "",
            "Mode lecture",
            "<main class=\"gone\"><p>Cet article n'est plus en mémoire.</p>\
             <p>Revenez à la page (Précédent) et relancez le mode lecture (F9).</p></main>",
        );
    };
    let a = &entry.article;
    let minutes = format!("{} min de lecture", a.minutes);
    let meta = [a.site.as_str(), a.byline.as_str(), minutes.as_str()]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("<span class=\"dot\">·</span>");
    let mut body = String::with_capacity(a.html.len() + 4096);
    // Commandes en CSS pur : une case radio par taille, une case pour la police.
    for (i, _) in SIZES.iter().enumerate() {
        let checked = if i == DEFAULT_SIZE { " checked" } else { "" };
        body.push_str(&format!("<input type=\"radio\" name=\"sz\" id=\"s{i}\" class=\"ctl\"{checked}>"));
    }
    body.push_str("<input type=\"checkbox\" id=\"sans\" class=\"ctl\">");
    body.push_str("<div class=\"page\"><nav class=\"bar\" aria-label=\"Affichage\"><span class=\"tag\">Mode lecture</span><span class=\"tools\">");
    // A− : une étiquette par taille cible, visible seulement depuis la taille voisine.
    body.push_str("<span class=\"btn off dec-off\" aria-hidden=\"true\">A−</span>");
    for i in 0..SIZES.len() - 1 {
        body.push_str(&format!("<label for=\"s{i}\" class=\"btn dec dec{i}\" title=\"Réduire le texte\">A−</label>"));
    }
    body.push_str("<span class=\"btn off inc-off\" aria-hidden=\"true\">A+</span>");
    for i in 1..SIZES.len() {
        body.push_str(&format!("<label for=\"s{i}\" class=\"btn inc inc{i}\" title=\"Agrandir le texte\">A+</label>"));
    }
    body.push_str(
        "<label for=\"sans\" class=\"btn font\" title=\"Police avec ou sans empattements\">\
         <span class=\"to-sans\">Sans</span><span class=\"to-serif\">Serif</span></label>",
    );
    body.push_str("</span></nav><main><header><p class=\"meta\">");
    body.push_str(&meta);
    body.push_str("</p><h1 class=\"title\">");
    body.push_str(&a.title);
    body.push_str("</h1></header><article>");
    body.push_str(&a.html);
    body.push_str("</article></main></div>");
    frame(&a.lang, &a.dir, &a.title, &body)
}

/// Enveloppe commune : langue / sens déjà validés par Rust, titre échappé.
fn frame(lang: &str, dir: &str, title: &str, body: &str) -> String {
    let lang = if lang.is_empty() { " lang=\"fr\"".to_owned() } else { format!(" lang=\"{lang}\"") };
    let dir = if dir.is_empty() { String::new() } else { format!(" dir=\"{dir}\"") };
    format!(
        "<!doctype html><html{lang}{dir}><head><meta charset=\"utf-8\">\
         <meta name=\"referrer\" content=\"no-referrer\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{title}</title>{tokens}<style>{css}</style></head><body>{body}</body></html>",
        tokens = theme::ROOT,
        css = css(),
    )
}

fn css() -> String {
    let mut css = String::from(
        ":root{color-scheme:dark}\
         *,*::before,*::after{box-sizing:border-box}\
         html{-webkit-text-size-adjust:100%}\
         body{margin:0;background:var(--nyx-deep);color:var(--nyx-text);line-height:1.7;overflow-wrap:break-word}\
         .ctl{position:absolute;opacity:0;width:0;height:0;pointer-events:none}\
         .page{font-size:19px}\
         .bar{position:sticky;top:0;z-index:2;display:flex;align-items:center;justify-content:space-between;gap:12px;\
         padding:10px max(22px,calc((100% - 722px) / 2));font:13px/1.3 SANSFONT;\
         background:color-mix(in srgb,var(--nyx-deep) 86%,transparent);backdrop-filter:blur(14px);\
         border-bottom:1px solid color-mix(in srgb,var(--nyx-border) 70%,transparent)}\
         .tag{letter-spacing:.14em;text-transform:uppercase;font-size:11px;color:var(--nyx-dim)}\
         .tools{display:flex;gap:6px}\
         .btn{display:none;min-width:38px;padding:6px 10px;border-radius:9px;text-align:center;cursor:pointer;user-select:none;\
         background:var(--nyx-raised);border:1px solid var(--nyx-border);color:var(--nyx-text)}\
         .btn:hover{border-color:color-mix(in srgb,var(--nyx-aurora) 45%,transparent);color:var(--nyx-aurora)}\
         .btn.off{cursor:default;opacity:.35}.btn.off:hover{border-color:var(--nyx-border);color:var(--nyx-text)}\
         .font{display:inline-block}.to-serif{display:none}\
         #sans:checked~.page .to-sans{display:none}#sans:checked~.page .to-serif{display:inline}\
         .ctl:focus-visible~.page .tools{outline:2px solid var(--nyx-aurora);outline-offset:4px;border-radius:10px}\
         main{max-width:38em;margin:0 auto;padding:22px 22px 96px;font-family:SERIFFONT}\
         #sans:checked~.page main{font-family:SANSFONT}\
         header{margin-bottom:1.4em;padding-bottom:1em;border-bottom:1px solid var(--nyx-border)}\
         .meta{margin:0 0 .6em;font-family:SANSFONT;font-size:.72em;line-height:1.5;letter-spacing:.02em;color:var(--nyx-dim)}\
         .dot{margin:0 .5em}\
         .title{margin:0;font-size:1.65em;line-height:1.22;font-weight:700;color:var(--nyx-text)}\
         h1,h2,h3,h4,h5,h6{line-height:1.3;margin:1.6em 0 .5em;color:var(--nyx-text)}\
         article h1{font-size:1.45em}h2{font-size:1.3em}h3{font-size:1.15em}h4,h5,h6{font-size:1em}\
         p,ul,ol,dl,blockquote,pre,figure,table{margin:0 0 1.1em}\
         ul,ol{padding-left:1.4em}li{margin:.25em 0}\
         a{color:var(--nyx-aurora);text-decoration:underline;text-decoration-thickness:1px;text-underline-offset:2px}\
         img{display:block;max-width:100%;height:auto;margin:1.2em auto;border-radius:8px;background:var(--nyx-surface)}\
         figure{margin-left:0;margin-right:0}\
         figcaption{margin-top:-.6em;font-family:SANSFONT;font-size:.75em;line-height:1.45;color:var(--nyx-dim);text-align:center}\
         blockquote{margin-left:0;padding:.1em 0 .1em 1em;border-left:3px solid var(--nyx-aurora);color:var(--nyx-star)}\
         hr{border:0;border-top:1px solid var(--nyx-border);margin:2em 0}\
         code,kbd,samp{font-family:'Cascadia Mono',Consolas,monospace;font-size:.86em;background:var(--nyx-surface);border-radius:4px;padding:.1em .3em}\
         pre{background:var(--nyx-surface);border:1px solid var(--nyx-border);border-radius:8px;padding:12px 14px;overflow-x:auto;line-height:1.45}\
         pre code{background:none;padding:0;font-size:.82em}\
         table{display:block;max-width:100%;overflow-x:auto;border-collapse:collapse;font-size:.88em}\
         th,td{border:1px solid var(--nyx-border);padding:6px 9px;text-align:left;vertical-align:top}\
         th{background:var(--nyx-surface)}\
         mark{background:var(--nyx-aurora);color:var(--nyx-deep)}\
         small,sub,sup{font-size:.75em}\
         .gone{font-family:SANSFONT;color:var(--nyx-dim);padding-top:18vh;text-align:center}",
    )
    .replace("SERIFFONT", SERIF)
    .replace("SANSFONT", SANS);
    let last = SIZES.len() - 1;
    for (i, px) in SIZES.iter().enumerate() {
        css.push_str(&format!("#s{i}:checked~.page{{font-size:{px}px}}"));
        if i > 0 {
            css.push_str(&format!("#s{i}:checked~.page .dec{}{{display:inline-block}}", i - 1));
        }
        if i < last {
            css.push_str(&format!("#s{i}:checked~.page .inc{}{{display:inline-block}}", i + 1));
        }
    }
    css.push_str(&format!(
        "#s0:checked~.page .dec-off{{display:inline-block}}#s{last}:checked~.page .inc-off{{display:inline-block}}"
    ));
    // La barre garde sa taille quelle que soit celle du texte.
    css.push_str(".bar{font-size:13px}");
    css
}

#[cfg(test)]
mod tests {
    use super::*;

    fn article(html: &str) -> Prepared {
        Prepared {
            title: "Un &lt;titre&gt;".into(),
            site: "journal.fr".into(),
            byline: String::new(),
            lang: "fr".into(),
            dir: String::new(),
            html: html.into(),
            minutes: 4,
            words: 900,
        }
    }

    #[test]
    fn script_wraps_extractor() {
        assert!(SCRIPT.starts_with("(function (module) {"));
        assert!(SCRIPT.contains("function Readability(") && SCRIPT.contains("function nyxReaderExtract()"));
        assert!(SCRIPT.trim_end().ends_with("return nyxReaderExtract();\n})(undefined);"));
    }

    #[test]
    fn store_keeps_recent_articles_under_random_tokens() {
        let mut store = Store::default();
        let t = store.put(article("<p>a</p>"), "https://a.fr/x", [0xab; 16]);
        assert_eq!(t, "ab".repeat(16));
        assert_eq!(store.get(&t).map(|e| e.page_url.as_str()), Some("https://a.fr/x"));
        assert!(store.get("").is_none() && store.get("00").is_none());
        for i in 0..KEEP as u8 {
            store.put(article("<p>b</p>"), "https://b.fr/", [i; 16]);
        }
        assert!(store.get(&t).is_none(), "le plus ancien est oublié");
        assert_eq!(store.entries.len(), KEEP);
    }

    #[test]
    fn token_and_url() {
        let token = "0123456789abcdef0123456789ABCDEF";
        assert_eq!(token_param(&format!("a={token}")), token.to_ascii_lowercase());
        for bad in ["", "a=", "a=123", "a=zz23456789abcdef0123456789abcdef", "b=0123456789abcdef0123456789abcdef"] {
            assert_eq!(token_param(bad), "", "{bad}");
        }
        assert_eq!(url("ab"), "https://nyx.localhost/lecture?a=ab");
        assert!(can_read("https://exemple.fr/article") && can_read("http://lan.local/"));
        for no in ["", nav::NEWTAB_URL, "https://nyx.localhost/lecture?a=1", "about:blank", "file:///C:/a.html", "data:text/html,x"] {
            assert!(!can_read(no), "{no}");
        }
    }

    #[test]
    fn page_has_no_script_and_keeps_sanitized_article() {
        let mut store = Store::default();
        let t = store.put(article("<p>Bonjour <a href=\"https://x.fr/\">lien</a></p>"), "https://a.fr/", [1; 16]);
        let html = page_html(store.get(&t));
        assert!(!html.to_ascii_lowercase().contains("<script"));
        assert!(html.contains("<title>Un &lt;titre&gt;</title>"));
        assert!(html.contains("<p>Bonjour <a href=\"https://x.fr/\">lien</a></p>"));
        assert!(html.contains("journal.fr<span class=\"dot\">·</span>4 min de lecture"));
        assert!(html.contains("<html lang=\"fr\">") && html.contains("--nyx-aurora"));
        // Commandes : sept tailles, 19 px cochée par défaut, police.
        assert_eq!(html.matches("name=\"sz\"").count(), SIZES.len());
        assert!(html.contains("id=\"s2\" class=\"ctl\" checked"));
        assert!(html.contains("#s2:checked~.page{font-size:19px}"));
        assert!(html.contains("for=\"sans\""));
        let gone = page_html(None);
        assert!(gone.contains("plus en mémoire") && !gone.contains("<script"));
        assert!(READER_CSP.contains("default-src 'none'") && !READER_CSP.contains("script-src"));
    }
}
