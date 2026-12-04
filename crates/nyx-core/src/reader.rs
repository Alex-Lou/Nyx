//! Mode lecture : nettoyage strict du HTML d'un article avant affichage.
//!
//! L'article est extrait DANS la page (Readability.js, côté Android) : son
//! HTML est donc fourni par le site, potentiellement hostile. Ce module le
//! reconstruit entièrement à partir d'une liste blanche — rien de l'entrée
//! n'est recopié tel quel :
//!  - balises : seulement celles de [`kept`] (texte, titres, listes,
//!    citations, code, tableaux, figures, liens, images) ; les conteneurs
//!    inconnus sont « déballés » (balise retirée, contenu gardé) ; scripts,
//!    styles, cadres, formulaires, médias, SVG… disparaissent AVEC leur
//!    contenu ([`dropped`]) ;
//!  - attributs : une poignée par balise (`href`, `src`, `alt`, `title`,
//!    dimensions, `colspan`…), aucun `on*`, `style`, `class`, `id`,
//!    `srcset` ; valeurs toujours ré-échappées et entre guillemets ;
//!  - URL : résolues contre l'adresse de l'article, schémas `http(s)` /
//!    `mailto` pour les liens, `https` ou `data:image/…` (matriciel) pour
//!    les images — `javascript:`, `data:text/html`, `file:`… supprimés ;
//!  - texte : `<` et `>` toujours échappés, `&` gardé seulement devant une
//!    référence de caractère bien formée.
//!
//! Quoi que fasse le découpage sur une entrée tordue, la sortie ne peut
//! contenir que des balises de la liste, écrites par ce module : aucune
//! balise exécutable, aucun gestionnaire d'événement, aucune ré-analyse
//! piégée (pas d'élément « texte brut » dans la liste).
//!
//! Le module compte aussi les mots pour l'estimation du temps de lecture.

use ::url::Url;

/// Entrée plafonnée (octets) : au-delà, l'article est tronqué.
pub const MAX_INPUT: usize = 2 * 1024 * 1024;

/// Profondeur maximale de balises gardées (au-delà : déballées).
const MAX_DEPTH: usize = 48;

/// Vitesse de lecture moyenne, langues à mots séparés par des espaces.
const WORDS_PER_MINUTE: usize = 230;

/// Idéogrammes / kana / hangul lus par minute (pas d'espaces entre mots).
const CJK_PER_MINUTE: usize = 500;

/// Longueur maximale gardée d'un texte d'attribut (`alt`, `title`).
const MAX_ATTR_TEXT: usize = 500;

/// Article nettoyé, prêt à être inséré dans la page de lecture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    /// HTML sûr (liste blanche).
    pub html: String,
    /// Mots (séparés par des espaces) du texte gardé.
    pub words: usize,
    /// Caractères CJK du texte gardé (comptés à part, sans espaces).
    pub cjk_chars: usize,
}

impl Article {
    /// Temps de lecture estimé, en minutes (au moins 1).
    pub fn reading_minutes(&self) -> usize {
        let minutes = self.words.div_ceil(WORDS_PER_MINUTE) + self.cjk_chars.div_ceil(CJK_PER_MINUTE);
        minutes.max(1)
    }
}

/// Sort d'une balise rencontrée dans l'entrée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// Gardée (nom canonique, écrit par nous).
    Keep(&'static str),
    /// Retirée avec tout son contenu.
    Drop,
    /// Retirée, contenu gardé.
    Unwrap,
}

/// Balises gardées. Le nom renvoyé est une constante : la sortie n'écrit
/// jamais un nom de balise venu de l'entrée.
fn kept(name: &str) -> Option<&'static str> {
    const KEPT: &[&str] = &[
        "a", "abbr", "b", "blockquote", "br", "caption", "cite", "code", "dd", "del", "dfn", "div",
        "dl", "dt", "em", "figcaption", "figure", "h1", "h2", "h3", "h4", "h5", "h6", "hr", "i",
        "img", "ins", "kbd", "li", "mark", "ol", "p", "pre", "q", "s", "samp", "small", "strong",
        "sub", "sup", "table", "tbody", "td", "tfoot", "th", "thead", "time", "tr", "u", "ul", "var",
    ];
    KEPT.iter().copied().find(|k| *k == name)
}

/// Balises retirées avec leur contenu (exécutable, interactif, embarqué).
fn dropped(name: &str) -> bool {
    matches!(
        name,
        "script" | "style" | "noscript" | "template" | "iframe" | "frame" | "frameset" | "object"
            | "embed" | "applet" | "param" | "svg" | "math" | "form" | "input" | "button"
            | "select" | "option" | "optgroup" | "datalist" | "textarea" | "output" | "canvas"
            | "audio" | "video" | "source" | "track" | "map" | "area" | "dialog" | "menu"
            | "head" | "title" | "meta" | "link" | "base" | "noembed" | "noframes" | "xmp"
            | "plaintext" | "portal" | "fencedframe" | "slot" | "label" | "fieldset" | "legend"
    )
}

fn rule(name: &str) -> Rule {
    if let Some(k) = kept(name) {
        Rule::Keep(k)
    } else if dropped(name) {
        Rule::Drop
    } else {
        Rule::Unwrap
    }
}

/// Éléments vides du HTML (jamais de balise fermante).
fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area" | "base" | "br" | "col" | "embed" | "hr" | "img" | "input" | "link" | "meta"
            | "param" | "source" | "track" | "wbr"
    )
}

/// Éléments dont le contenu est du texte brut à la sérialisation : on
/// saute jusqu'à leur balise fermante sans découper l'intérieur.
fn is_raw_text(name: &str) -> bool {
    matches!(
        name,
        "script" | "style" | "noscript" | "iframe" | "textarea" | "title" | "xmp" | "noembed" | "noframes"
    )
}

// ── Découpage ────────────────────────────────────────────────────────────

/// Jeton du découpage (les délimiteurs sont ASCII : les tranches restent
/// sur des frontières UTF-8).
#[derive(Debug)]
enum Token<'a> {
    Text(&'a str),
    Start { name: String, attrs: Vec<(String, String)>, self_closing: bool },
    End(String),
    /// Commentaire, doctype, instruction : ignoré.
    Skip,
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    fn bytes(&self) -> &'a [u8] {
        self.src.as_bytes()
    }

    fn peek(&self, offset: usize) -> Option<u8> {
        self.bytes().get(self.pos + offset).copied()
    }

    /// Position de [needle] à partir de [from], ou fin de l'entrée.
    fn find_from(&self, from: usize, needle: &str) -> Option<usize> {
        self.src.get(from..)?.find(needle).map(|i| from + i)
    }

    fn next(&mut self) -> Option<Token<'a>> {
        let b = self.bytes();
        if self.pos >= b.len() {
            return None;
        }
        if b[self.pos] != b'<' {
            let end = self.find_from(self.pos, "<").unwrap_or(b.len());
            let text = &self.src[self.pos..end];
            self.pos = end;
            return Some(Token::Text(text));
        }
        match self.peek(1) {
            Some(b'!') => {
                if self.src[self.pos..].starts_with("<!--") {
                    self.pos = self.find_from(self.pos + 4, "-->").map_or(b.len(), |i| i + 3);
                } else {
                    self.pos = self.find_from(self.pos, ">").map_or(b.len(), |i| i + 1);
                }
                Some(Token::Skip)
            }
            Some(b'?') => {
                self.pos = self.find_from(self.pos, ">").map_or(b.len(), |i| i + 1);
                Some(Token::Skip)
            }
            Some(b'/') if self.peek(2).is_some_and(|c| c.is_ascii_alphabetic()) => {
                self.pos += 2;
                let name = self.read_name();
                self.pos = self.find_from(self.pos, ">").map_or(b.len(), |i| i + 1);
                Some(Token::End(name))
            }
            Some(c) if c.is_ascii_alphabetic() => {
                self.pos += 1;
                Some(self.read_start_tag())
            }
            _ => {
                // « < » isolé : du texte.
                self.pos += 1;
                Some(Token::Text(&self.src[self.pos - 1..self.pos]))
            }
        }
    }

    /// Nom de balise ou d'attribut, en minuscules ASCII.
    fn read_name(&mut self) -> String {
        let b = self.bytes();
        let start = self.pos;
        while self.pos < b.len() && !matches!(b[self.pos], b'\t' | b'\n' | b'\x0c' | b'\r' | b' ' | b'/' | b'>' | b'=') {
            self.pos += 1;
        }
        self.src[start..self.pos].to_ascii_lowercase()
    }

    fn skip_spaces(&mut self) {
        let b = self.bytes();
        while self.pos < b.len() && b[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    /// Balise ouvrante, « < » et première lettre déjà vus (pos sur la lettre).
    fn read_start_tag(&mut self) -> Token<'a> {
        let name = self.read_name();
        let b = self.bytes();
        let mut attrs = Vec::new();
        let mut self_closing = false;
        loop {
            self.skip_spaces();
            let Some(c) = self.peek(0) else { break };
            match c {
                b'>' => {
                    self.pos += 1;
                    break;
                }
                b'/' => {
                    self.pos += 1;
                    self_closing = self.peek(0) == Some(b'>');
                }
                _ => {
                    let start = self.pos;
                    let mut attr = self.read_name();
                    if self.pos == start {
                        // « = » en tête de nom : consommé comme nom.
                        self.pos += 1;
                        attr = self.src[start..self.pos].to_string();
                    }
                    self.skip_spaces();
                    let mut value = String::new();
                    if self.peek(0) == Some(b'=') {
                        self.pos += 1;
                        self.skip_spaces();
                        match self.peek(0) {
                            Some(q @ (b'"' | b'\'')) => {
                                let from = self.pos + 1;
                                let end = self.src.get(from..).and_then(|s| s.find(q as char)).map_or(b.len(), |i| from + i);
                                value = self.src[from.min(end)..end].to_string();
                                self.pos = (end + 1).min(b.len());
                            }
                            _ => {
                                let from = self.pos;
                                while self.pos < b.len() && !b[self.pos].is_ascii_whitespace() && b[self.pos] != b'>' {
                                    self.pos += 1;
                                }
                                value = self.src[from..self.pos].to_string();
                            }
                        }
                    }
                    if attrs.len() < 64 {
                        attrs.push((attr, value));
                    }
                }
            }
        }
        Token::Start { name, attrs, self_closing }
    }

    /// Saute le contenu d'un élément « texte brut » jusqu'à sa fermante.
    fn skip_raw_text(&mut self, name: &str) {
        let b = self.bytes();
        let mut from = self.pos;
        while let Some(i) = self.find_from(from, "</") {
            let after = i + 2;
            let end = after + name.len();
            if end <= b.len()
                && b[after..end].eq_ignore_ascii_case(name.as_bytes())
                && b.get(end).is_none_or(|c| c.is_ascii_whitespace() || *c == b'>' || *c == b'/')
            {
                self.pos = self.find_from(end, ">").map_or(b.len(), |j| j + 1);
                return;
            }
            from = after;
        }
        self.pos = b.len();
    }
}

// ── Valeurs ──────────────────────────────────────────────────────────────

/// Décode les références de caractère d'une valeur d'attribut (numériques
/// et les quelques nommées courantes ; les autres restent littérales, ce
/// qui ne peut que rendre une URL invalide, jamais dangereuse).
fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let semi = rest.find(';').filter(|&j| j <= 34);
        let decoded = semi.and_then(|j| {
            let body = &rest[1..j];
            let ch = if let Some(num) = body.strip_prefix('#') {
                let code = if let Some(hex) = num.strip_prefix(['x', 'X']) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    num.parse::<u32>().ok()
                };
                code.map(|c| char::from_u32(c).filter(|c| *c != '\0').unwrap_or('\u{FFFD}'))
            } else {
                match body {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some('\u{a0}'),
                    _ => None,
                }
            };
            ch.map(|c| (c, j + 1))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Échappe une valeur d'attribut (toujours écrite entre guillemets doubles).
fn escape_attr(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c if c.is_control() && c != '\t' && c != '\n' => {}
            c => out.push(c),
        }
    }
}

/// `&` suivi d'une référence de caractère bien formée (`&amp;`, `&#39;`, `&#x27;`).
fn is_char_ref(s: &str) -> bool {
    let Some(body) = s.strip_prefix('&') else { return false };
    let Some(end) = body.find(';').filter(|&j| (1..=32).contains(&j)) else { return false };
    let body = &body[..end];
    if let Some(num) = body.strip_prefix('#') {
        match num.strip_prefix(['x', 'X']) {
            Some(hex) => !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit()),
            None => !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()),
        }
    } else {
        body.as_bytes()[0].is_ascii_alphabetic() && body.bytes().all(|b| b.is_ascii_alphanumeric())
    }
}

/// Texte d'un nœud : `<` / `>` échappés, `&` seul devient `&amp;`.
fn escape_text(s: &str, out: &mut String) {
    for (i, c) in s.char_indices() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' if !is_char_ref(&s[i..]) => out.push_str("&amp;"),
            '\0' => {}
            c => out.push(c),
        }
    }
}

/// Texte court d'attribut (`alt`, `title`), décodé, borné.
fn short_text(raw: &str) -> String {
    let decoded = decode_entities(raw);
    let mut s: String = decoded.chars().filter(|c| !c.is_control()).take(MAX_ATTR_TEXT).collect();
    s.truncate(s.trim_end().len());
    s
}

/// Nombre entier positif court (`width`, `colspan`…).
fn small_number(raw: &str, max_digits: usize) -> Option<String> {
    let v = raw.trim();
    (!v.is_empty() && v.len() <= max_digits && v.bytes().all(|b| b.is_ascii_digit())).then(|| v.to_string())
}

/// Lien sûr : résolu contre l'article, `http(s)` ou `mailto` seulement.
fn safe_link(raw: &str, base: Option<&Url>) -> Option<String> {
    let value = decode_entities(raw);
    let url = match base {
        Some(b) => b.join(value.trim()).ok()?,
        None => Url::parse(value.trim()).ok()?,
    };
    matches!(url.scheme(), "http" | "https" | "mailto").then(|| url.to_string())
}

/// Image sûre : `https` (la page de lecture interdit le reste par CSP) ou
/// `data:image/…` matriciel en base64 (jamais SVG, qui peut porter du code).
fn safe_image(raw: &str, base: Option<&Url>) -> Option<String> {
    let value = decode_entities(raw);
    let value = value.trim();
    let lower = value.get(..32).unwrap_or(value).to_ascii_lowercase();
    if lower.starts_with("data:") {
        let ok = ["data:image/png;base64,", "data:image/jpeg;base64,", "data:image/gif;base64,", "data:image/webp;base64,"]
            .iter()
            .any(|p| lower.starts_with(p));
        let payload_ok = value.find(',').is_some_and(|i| {
            value[i + 1..].bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        });
        return (ok && payload_ok).then(|| value.to_string());
    }
    let url = match base {
        Some(b) => b.join(value).ok()?,
        None => Url::parse(value).ok()?,
    };
    (url.scheme() == "https").then(|| url.to_string())
}

/// Code de langue BCP 47 plausible (`fr`, `en-GB`, `zh-Hant-TW`).
pub fn clean_lang(raw: &str) -> Option<String> {
    let v = raw.trim();
    let ok = !v.is_empty()
        && v.len() <= 35
        && v.split('-').enumerate().all(|(i, part)| {
            !part.is_empty()
                && part.len() <= 8
                && if i == 0 { part.bytes().all(|b| b.is_ascii_alphabetic()) } else { part.bytes().all(|b| b.is_ascii_alphanumeric()) }
        });
    ok.then(|| v.to_string())
}

/// Attributs gardés de [tag], valeurs nettoyées, dans un ordre stable.
fn clean_attrs(tag: &str, attrs: &[(String, String)], base: Option<&Url>) -> Option<Vec<(&'static str, String)>> {
    let get = |name: &str| attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
    let mut out: Vec<(&'static str, String)> = Vec::new();
    match tag {
        "a" => {
            if let Some(href) = get("href").and_then(|v| safe_link(v, base)) {
                out.push(("href", href));
            }
            if let Some(t) = get("title").map(short_text).filter(|t| !t.is_empty()) {
                out.push(("title", t));
            }
        }
        "img" => {
            // Sans source sûre, l'image n'est pas gardée du tout.
            let src = get("src").and_then(|v| safe_image(v, base))?;
            out.push(("src", src));
            out.push(("alt", get("alt").map(short_text).unwrap_or_default()));
            if let Some(t) = get("title").map(short_text).filter(|t| !t.is_empty()) {
                out.push(("title", t));
            }
            if let Some(w) = get("width").and_then(|v| small_number(v, 4)) {
                out.push(("width", w));
            }
            if let Some(h) = get("height").and_then(|v| small_number(v, 4)) {
                out.push(("height", h));
            }
            // Chargement différé : seules les images proches de l'écran partent.
            out.push(("loading", "lazy".to_string()));
            out.push(("decoding", "async".to_string()));
        }
        "td" | "th" => {
            for name in ["colspan", "rowspan"] {
                if let Some(n) = get(name).and_then(|v| small_number(v, 3)) {
                    out.push((if name == "colspan" { "colspan" } else { "rowspan" }, n));
                }
            }
        }
        "ol" => {
            if let Some(n) = get("start").and_then(|v| small_number(v, 6)) {
                out.push(("start", n));
            }
        }
        "time" => {
            if let Some(t) = get("datetime").map(short_text).filter(|t| !t.is_empty()) {
                out.push(("datetime", t));
            }
        }
        "abbr" | "dfn" => {
            if let Some(t) = get("title").map(short_text).filter(|t| !t.is_empty()) {
                out.push(("title", t));
            }
        }
        _ => {}
    }
    // Langue et sens d'écriture : utiles aux citations en langue étrangère.
    if let Some(l) = get("lang").and_then(clean_lang) {
        out.push(("lang", l));
    }
    if let Some(d) = get("dir").map(|v| v.trim().to_ascii_lowercase()).filter(|d| matches!(d.as_str(), "ltr" | "rtl" | "auto")) {
        out.push(("dir", d));
    }
    Some(out)
}

// ── Nettoyage ────────────────────────────────────────────────────────────

/// Compteur de mots / caractères CJK du texte gardé.
#[derive(Default)]
struct Counter {
    words: usize,
    cjk: usize,
    in_word: bool,
}

impl Counter {
    fn text(&mut self, s: &str) {
        for c in s.chars() {
            if is_cjk(c) {
                self.cjk += 1;
                self.in_word = false;
            } else if c.is_whitespace() {
                self.in_word = false;
            } else if !self.in_word {
                self.words += 1;
                self.in_word = true;
            }
        }
    }

    fn boundary(&mut self) {
        self.in_word = false;
    }
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF   // hiragana, katakana
        | 0x3400..=0x4DBF // CJK ext. A
        | 0x4E00..=0x9FFF // CJK unifiés
        | 0xAC00..=0xD7AF // hangul
        | 0xF900..=0xFAFF // compatibilité
    )
}

/// Nettoie le HTML d'un article ([base] : adresse de la page, pour
/// résoudre les liens et images relatifs ; invalide → seules les URL
/// absolues sont gardées).
pub fn sanitize(html: &str, base: &str) -> Article {
    let mut cut = html.len().min(MAX_INPUT);
    while !html.is_char_boundary(cut) {
        cut -= 1;
    }
    let html = &html[..cut];
    let base = Url::parse(base).ok().filter(|u| matches!(u.scheme(), "http" | "https"));
    let base = base.as_ref();

    let mut out = String::with_capacity(html.len() / 2);
    let mut open: Vec<&'static str> = Vec::new();
    let mut count = Counter::default();
    let mut lexer = Lexer::new(html);

    while let Some(token) = lexer.next() {
        match token {
            Token::Text(t) => {
                escape_text(t, &mut out);
                count.text(t);
            }
            Token::Skip => {}
            Token::Start { name, attrs, self_closing } => {
                count.boundary();
                match rule(&name) {
                    Rule::Drop => {
                        if is_raw_text(&name) {
                            if !self_closing {
                                lexer.skip_raw_text(&name);
                            }
                        } else if !self_closing && !is_void(&name) {
                            skip_subtree(&mut lexer, &name);
                        }
                    }
                    Rule::Unwrap => {}
                    Rule::Keep(tag) => {
                        if open.len() >= MAX_DEPTH {
                            continue;
                        }
                        let Some(clean) = clean_attrs(tag, &attrs, base) else { continue };
                        out.push('<');
                        out.push_str(tag);
                        for (k, v) in &clean {
                            out.push(' ');
                            out.push_str(k);
                            out.push_str("=\"");
                            escape_attr(v, &mut out);
                            out.push('"');
                        }
                        out.push('>');
                        if !is_void(tag) {
                            open.push(tag);
                        }
                    }
                }
            }
            Token::End(name) => {
                count.boundary();
                if let Rule::Keep(tag) = rule(&name) {
                    if let Some(at) = open.iter().rposition(|t| *t == tag) {
                        while open.len() > at {
                            let t = open.pop().unwrap_or(tag);
                            out.push_str("</");
                            out.push_str(t);
                            out.push('>');
                        }
                    }
                }
            }
        }
    }
    while let Some(t) = open.pop() {
        out.push_str("</");
        out.push_str(t);
        out.push('>');
    }
    Article { html: out, words: count.words, cjk_chars: count.cjk }
}

/// Saute un élément retiré et ses descendants (même nom imbriqué compté).
fn skip_subtree(lexer: &mut Lexer<'_>, name: &str) {
    let mut depth = 1usize;
    while let Some(token) = lexer.next() {
        match token {
            Token::Start { name: n, self_closing, .. } => {
                if is_raw_text(&n) && !self_closing {
                    lexer.skip_raw_text(&n);
                } else if n == name && !self_closing {
                    depth += 1;
                }
            }
            Token::End(n) if n == name => {
                depth -= 1;
                if depth == 0 {
                    return;
                }
            }
            _ => {}
        }
    }
}

/// Échappe un texte brut (titre, auteur, nom du site) pour la page de lecture.
pub fn escape_html_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://exemple.fr/blog/article.html";

    fn clean(html: &str) -> String {
        sanitize(html, BASE).html
    }

    #[test]
    fn keeps_basic_structure() {
        let out = clean("<h2>Titre</h2><p>Un <em>texte</em> <strong>fort</strong>.</p><ul><li>a</li></ul>");
        assert_eq!(out, "<h2>Titre</h2><p>Un <em>texte</em> <strong>fort</strong>.</p><ul><li>a</li></ul>");
    }

    #[test]
    fn drops_scripts_and_their_content() {
        let out = clean("<p>a</p><script>alert('</p>')</script><p>b</p><SCRIPT type=x>evil()</SCRIPT >c");
        assert_eq!(out, "<p>a</p><p>b</p>c");
        assert!(!out.to_lowercase().contains("alert"));
    }

    #[test]
    fn drops_style_iframe_form_svg_with_content() {
        let out = clean(
            "<style>p{}</style><iframe src=x>frame</iframe><form><input value=1><p>in form</p></form>\
             <svg><g><svg></svg><text>t</text></g></svg><object><embed src=x></object>ok",
        );
        assert_eq!(out, "ok");
    }

    #[test]
    fn strips_event_handlers_and_styles() {
        let out = clean("<p onclick=\"x()\" style=\"color:red\" class=c id=i>t</p><img src=\"/a.png\" onerror=alert(1)>");
        assert_eq!(
            out,
            "<p>t</p><img src=\"https://exemple.fr/a.png\" alt=\"\" loading=\"lazy\" decoding=\"async\">"
        );
    }

    #[test]
    fn strips_javascript_urls_even_obfuscated() {
        for href in [
            "javascript:alert(1)",
            " JavaScript:alert(1)",
            "jav&#x61;script:alert(1)",
            "&#106;avascript:alert(1)",
            "java\tscript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "vbscript:x",
            "file:///etc/passwd",
        ] {
            let out = clean(&format!("<a href=\"{href}\">lien</a>"));
            assert_eq!(out, "<a>lien</a>", "href {href:?}");
        }
    }

    #[test]
    fn resolves_relative_links() {
        assert_eq!(clean("<a href=\"../x?a=1&amp;b=2\">l</a>"), "<a href=\"https://exemple.fr/x?a=1&amp;b=2\">l</a>");
        assert_eq!(clean("<a href=\"mailto:moi@exemple.fr\">m</a>"), "<a href=\"mailto:moi@exemple.fr\">m</a>");
        assert_eq!(clean("<a href=\"http://autre.org/\">h</a>"), "<a href=\"http://autre.org/\">h</a>");
    }

    #[test]
    fn image_sources_are_restricted() {
        // http : bloqué par la CSP de la page, donc retiré ici.
        assert_eq!(clean("<img src=\"http://exemple.fr/a.png\">"), "");
        assert_eq!(clean("<img src=\"data:image/svg+xml;base64,PHN2Zz4=\">"), "");
        assert_eq!(clean("<img src=\"javascript:x\">"), "");
        assert_eq!(clean("<img>"), "");
        let ok = clean("<img src=\"data:image/png;base64,iVBORw0KGgo=\" alt=\"pixel\" width=10 height=\"20px\">");
        assert_eq!(
            ok,
            "<img src=\"data:image/png;base64,iVBORw0KGgo=\" alt=\"pixel\" width=\"10\" loading=\"lazy\" decoding=\"async\">"
        );
        assert!(clean("<img srcset=\"https://x/a.png 2x\" src=\"https://x/b.png\">").contains("src=\"https://x/b.png\""));
        assert!(!clean("<img srcset=\"https://x/a.png 2x\" src=\"https://x/b.png\">").contains("srcset"));
    }

    #[test]
    fn unwraps_unknown_containers() {
        assert_eq!(clean("<section><span class=x>a</span><font>b</font><my-el>c</my-el></section>"), "abc");
        assert_eq!(clean("<picture><source srcset=x><img src=\"https://x/a.png\"></picture>").matches("<img").count(), 1);
    }

    #[test]
    fn escapes_text_and_attributes() {
        assert_eq!(clean("<p>a < b & c &amp; d &#39; &bogus</p>"), "<p>a &lt; b &amp; c &amp; d &#39; &amp;bogus</p>");
        let out = clean("<a title='\"><script>x</script>' href=/>t</a>");
        assert_eq!(out, "<a href=\"https://exemple.fr/\" title=\"&quot;&gt;&lt;script&gt;x&lt;/script&gt;\">t</a>");
    }

    #[test]
    fn quoted_gt_does_not_end_tag() {
        let out = clean("<img alt=\"a > b\" src=\"https://x/i.png\"><p>t</p>");
        assert!(out.starts_with("<img src=\"https://x/i.png\" alt=\"a &gt; b\""));
        assert!(out.ends_with("<p>t</p>"));
    }

    #[test]
    fn comments_and_doctype_removed() {
        assert_eq!(clean("<!DOCTYPE html><!-- <script>x</script> --><p>a</p><?xml x?>"), "<p>a</p>");
        assert_eq!(clean("<p>a<!-- jamais fermé"), "<p>a</p>");
    }

    #[test]
    fn closes_unbalanced_tags() {
        assert_eq!(clean("<p><em>a"), "<p><em>a</em></p>");
        assert_eq!(clean("<p><em>a</p>b</em>"), "<p><em>a</em></p>b");
        assert_eq!(clean("</div></p>a"), "a");
    }

    #[test]
    fn depth_is_bounded() {
        let deep = "<div>".repeat(500) + "x" + &"</div>".repeat(500);
        let out = clean(&deep);
        assert_eq!(out.matches("<div>").count(), MAX_DEPTH);
        assert_eq!(out.matches("</div>").count(), MAX_DEPTH);
    }

    #[test]
    fn table_attributes() {
        assert_eq!(
            clean("<table><tbody><tr><td colspan=\"2\" rowspan=x bgcolor=red>a</td></tr></tbody></table>"),
            "<table><tbody><tr><td colspan=\"2\">a</td></tr></tbody></table>"
        );
    }

    #[test]
    fn lang_and_dir() {
        assert_eq!(clean("<p lang=\"en-GB\" dir=RTL>a</p>"), "<p lang=\"en-GB\" dir=\"rtl\">a</p>");
        assert_eq!(clean("<p lang=\"en\\\" onload=x\">a</p>"), "<p>a</p>");
        assert_eq!(clean_lang("zh-Hant-TW").as_deref(), Some("zh-Hant-TW"));
        assert_eq!(clean_lang("fr_FR"), None);
        assert_eq!(clean_lang(""), None);
    }

    #[test]
    fn raw_text_close_needs_exact_name() {
        assert_eq!(clean("<script>a</scripty>b</script>c"), "c");
        assert_eq!(clean("<style>never closed <p>x</p>"), "");
    }

    #[test]
    fn counts_words_and_minutes() {
        let a = sanitize("<p>Un deux trois</p><p>quatre<b>cinq</b></p><script>a b c d</script>", BASE);
        assert_eq!(a.words, 5);
        assert_eq!(a.reading_minutes(), 1);
        let long = format!("<p>{}</p>", "mot ".repeat(1000));
        assert_eq!(sanitize(&long, BASE).reading_minutes(), 5);
        let cjk = sanitize(&format!("<p>{}</p>", "読".repeat(1200)), BASE);
        assert_eq!(cjk.cjk_chars, 1200);
        assert_eq!(cjk.reading_minutes(), 3);
    }

    #[test]
    fn invalid_base_keeps_only_absolute_urls() {
        let a = sanitize("<a href=\"/rel\">r</a><a href=\"https://x.org/\">x</a>", "about:blank");
        assert_eq!(a.html, "<a>r</a><a href=\"https://x.org/\">x</a>");
    }

    #[test]
    fn never_panics_on_garbage() {
        for s in [
            "<", "<a", "<a href", "<a href=", "<a href='", "</", "</a", "<!", "<!--", "<?", "<img src=\"",
            "&", "&#", "&#x;", "&#99999999999;", "<p =x>", "<p a=b=c>", "<<<>>>", "<a/b/c>", "é<é>è",
            "<script", "<script>", "<svg><script>", "<div\u{0}>", "\u{0}",
        ] {
            let _ = sanitize(s, BASE);
        }
    }

    #[test]
    fn truncates_huge_input_on_char_boundary() {
        let big = "é".repeat(MAX_INPUT);
        let a = sanitize(&big, BASE);
        assert!(a.html.len() <= MAX_INPUT);
    }

    #[test]
    fn decode_entities_basic() {
        assert_eq!(decode_entities("a&amp;b&#x41;&#66;&unknown;&"), "a&bAB&unknown;&");
        assert_eq!(decode_entities("&#0;"), "\u{FFFD}");
    }

    #[test]
    fn escape_plain_text() {
        assert_eq!(escape_html_text("<b>\"T'\" & co</b>"), "&lt;b&gt;&quot;T&#39;&quot; &amp; co&lt;/b&gt;");
    }
}
