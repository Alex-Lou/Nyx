//! Journal de diagnostic — politique commune au PC et au téléphone.
//!
//! But : que le propriétaire puisse tracer un problème lui-même (« pourquoi
//! la page n'a pas chargé ? », « qu'est-ce qui a planté ? ») sans que le
//! journal ne devienne jamais un historique de navigation ni une fuite de
//! secrets. Tout ce qui est écrit passe par [`redact`] :
//!
//! • adresses web réduites à `schéma://hôte` (jamais le chemin ni la
//!   requête), ou « [adresse masquée] » pour un onglet privé ou une adresse
//!   sans hôte (`data:`, `file:`, `blob:`…) ;
//! • valeurs de `mot_de_passe=…`, `token=…`, `cookie: …`, `Bearer …`
//!   remplacées par « [masqué] » ; jetons longs (clés, JWT) et courriels
//!   masqués ;
//! • chemins sous le profil de l'utilisateur ramenés à `%USERPROFILE%`
//!   (Windows) ou `~` (Linux, stockage partagé d'Android).
//!
//! Ce module ne fait aucune entrée-sortie : niveaux, domaines, mise en
//! forme d'une ligne, relecture d'une ligne, tampon circulaire borné,
//! verbosité (mode détaillé limité à 24 h) et texte d'export. Les coquilles
//! (`nyx-win`, Android via `nyx-ffi`) écrivent les fichiers.

use std::collections::VecDeque;

// ── Niveaux ─────────────────────────────────────────────────────────────

/// Gravité d'un enregistrement, du plus grave au plus bavard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Erreur,
    Avertissement,
    Info,
    /// Seulement en mode « Détaillé » (coupé tout seul après 24 h).
    Detail,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Erreur, Level::Avertissement, Level::Info, Level::Detail];

    /// Étiquette de la ligne (largeur fixe, 6 caractères).
    pub fn tag(self) -> &'static str {
        match self {
            Self::Erreur => "ERREUR",
            Self::Avertissement => "AVERT ",
            Self::Info => "INFO  ",
            Self::Detail => "DÉTAIL",
        }
    }

    /// Nom affiché dans les filtres.
    pub fn label(self) -> &'static str {
        match self {
            Self::Erreur => "Erreur",
            Self::Avertissement => "Avertissement",
            Self::Info => "Info",
            Self::Detail => "Détail",
        }
    }

    /// Identifiant stable (filtres, JNI) : `erreur`, `avert`, `info`, `detail`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Erreur => "erreur",
            Self::Avertissement => "avert",
            Self::Info => "info",
            Self::Detail => "detail",
        }
    }

    /// Lit une étiquette de ligne ou un identifiant (casse ignorée).
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "erreur" | "error" | "e" => Some(Self::Erreur),
            "avert" | "avertissement" | "warn" | "w" => Some(Self::Avertissement),
            "info" | "i" => Some(Self::Info),
            "détail" | "detail" | "d" => Some(Self::Detail),
            _ => None,
        }
    }

    /// Niveau depuis un entier (JNI) : 0 erreur … 3 détail.
    pub fn from_index(i: i32) -> Self {
        match i {
            i32::MIN..=0 => Self::Erreur,
            1 => Self::Avertissement,
            2 => Self::Info,
            _ => Self::Detail,
        }
    }
}

// ── Domaines ────────────────────────────────────────────────────────────

/// Domaines (« d'où vient le message ») partagés par les deux plateformes.
pub mod area {
    pub const DEMARRAGE: &str = "démarrage";
    pub const ONGLETS: &str = "onglets";
    pub const RESEAU: &str = "réseau";
    pub const NYXGUARD: &str = "NyxGuard";
    pub const COFFRE: &str = "coffre";
    pub const SYNCHRO: &str = "synchro";
    pub const MISES_A_JOUR: &str = "mises à jour";
    pub const WEBVIEW: &str = "WebView";
    pub const PLANTAGE: &str = "plantage";
    pub const TELECHARGEMENTS: &str = "téléchargements";
    pub const SESSION: &str = "session";
    pub const PRIVE: &str = "privé";
    pub const JOURNAL: &str = "journal";

    /// Tous les domaines connus (filtre de la page du journal).
    pub const ALL: [&str; 13] = [
        DEMARRAGE, ONGLETS, RESEAU, NYXGUARD, COFFRE, SYNCHRO, MISES_A_JOUR, WEBVIEW, PLANTAGE, TELECHARGEMENTS,
        SESSION, PRIVE, JOURNAL,
    ];
}

// ── Bornes ──────────────────────────────────────────────────────────────

/// Longueur maximale d'un message (caractères), au-delà : « … ».
pub const MAX_MESSAGE_CHARS: usize = 2000;
/// Longueur maximale d'un domaine.
const MAX_AREA_CHARS: usize = 24;
/// Taille d'un fichier de journal avant rotation (≈ 1 Mo).
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Fichiers gardés : `nyx.log`, `nyx.log.1`, `nyx.log.2`.
pub const KEEP_FILES: usize = 3;
/// Nom du fichier courant.
pub const FILE_NAME: &str = "nyx.log";
/// Lignes montrées par la page du journal (et gardées en mémoire).
pub const VIEW_LINES: usize = 500;
/// Durée du mode « Détaillé » avant retour automatique au mode normal.
pub const DETAIL_SECS: i64 = 24 * 3600;

/// Nom du fichier de rang `i` (0 = courant, 1 = précédent…).
pub fn file_name(i: usize) -> String {
    if i == 0 {
        FILE_NAME.to_owned()
    } else {
        format!("{FILE_NAME}.{i}")
    }
}

/// Faut-il tourner avant d'écrire `incoming` octets dans un fichier de
/// `size` octets ? (Jamais pour un fichier vide : une ligne énorme reste
/// écrite.)
pub fn should_rotate(size: u64, incoming: u64) -> bool {
    size > 0 && size + incoming > MAX_FILE_BYTES
}

// ── Enregistrement et ligne ─────────────────────────────────────────────

/// Un enregistrement, déjà masqué (construit par [`Record::new`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Horodatage Unix en millisecondes.
    pub unix_ms: i64,
    /// Décalage de l'heure locale, en minutes (`+60` = UTC+1).
    pub utc_offset_min: i32,
    pub level: Level,
    pub area: String,
    pub message: String,
}

impl Record {
    /// Construit un enregistrement : `message` passe par [`redact`]
    /// (`home` : dossier du profil de l'utilisateur, s'il est connu).
    pub fn new(unix_ms: i64, utc_offset_min: i32, level: Level, area: &str, message: &str, home: Option<&str>) -> Self {
        Self { unix_ms, utc_offset_min, level, area: clean_area(area), message: redact(message, home) }
    }

    /// Une ligne : `2026-12-04 14:03:22.123 +01:00 INFO   [onglets] message`.
    pub fn line(&self) -> String {
        format!("{} {} [{}] {}", stamp(self.unix_ms, self.utc_offset_min), self.level.tag(), self.area, self.message)
    }
}

/// Domaine sans crochets ni caractères de contrôle, borné.
fn clean_area(area: &str) -> String {
    let cleaned: String =
        area.chars().filter(|c| !c.is_control() && *c != '[' && *c != ']').take(MAX_AREA_CHARS).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() { "?".to_owned() } else { cleaned.to_owned() }
}

/// Horodatage local lisible : `AAAA-MM-JJ HH:MM:SS.mmm ±HH:MM`.
pub fn stamp(unix_ms: i64, utc_offset_min: i32) -> String {
    let offset = i64::from(utc_offset_min.clamp(-18 * 60, 18 * 60));
    let local_ms = unix_ms + offset * 60_000;
    let days = local_ms.div_euclid(86_400_000);
    let ms_of_day = local_ms.rem_euclid(86_400_000);
    let (y, m, d) = civil_from_days(days);
    let (h, mi, s, ms) = (ms_of_day / 3_600_000, ms_of_day / 60_000 % 60, ms_of_day / 1000 % 60, ms_of_day % 1000);
    let sign = if offset < 0 { '-' } else { '+' };
    let (oh, om) = (offset.abs() / 60, offset.abs() % 60);
    format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02}.{ms:03} {sign}{oh:02}:{om:02}")
}

/// Jours depuis 1970-01-01 → (année, mois, jour) (algorithme de H. Hinnant).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Ligne relue (page du journal : filtres par niveau et domaine).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parsed<'a> {
    /// `AAAA-MM-JJ HH:MM:SS.mmm ±HH:MM`.
    pub stamp: &'a str,
    pub level: Level,
    pub area: &'a str,
    pub message: &'a str,
}

/// Relit une ligne écrite par [`Record::line`] ; `None` sinon.
pub fn parse_line(line: &str) -> Option<Parsed<'_>> {
    // Horodatage : trois mots (date, heure, décalage).
    let mut idx = 0;
    for _ in 0..3 {
        let rest = &line[idx..];
        let end = rest.find(' ')?;
        idx += end + 1;
    }
    let stamp = line[..idx].trim_end();
    let rest = line[idx..].trim_start();
    let tag_end = rest.find(' ').unwrap_or(rest.len());
    let level = Level::parse(&rest[..tag_end])?;
    let rest = rest[tag_end..].trim_start().strip_prefix('[')?;
    let close = rest.find(']')?;
    let area = &rest[..close];
    let message = rest[close + 1..].strip_prefix(' ').unwrap_or(&rest[close + 1..]);
    Some(Parsed { stamp, level, area, message })
}

/// La ligne correspond-elle aux filtres de la page du journal ? (`level` :
/// ce niveau exactement ; `area` : ce domaine ; `query` : texte cherché,
/// casse ignorée ; `None`/vide = pas de filtre.)
pub fn matches(line: &str, level: Option<Level>, area: Option<&str>, query: &str) -> bool {
    let parsed = parse_line(line);
    if let Some(level) = level {
        if parsed.map(|p| p.level) != Some(level) {
            return false;
        }
    }
    if let Some(area) = area.filter(|a| !a.is_empty()) {
        if parsed.map(|p| p.area) != Some(area) {
            return false;
        }
    }
    let query = query.trim();
    query.is_empty() || line.to_lowercase().contains(&query.to_lowercase())
}

// ── Masquage ────────────────────────────────────────────────────────────

/// Remplacement d'une adresse qu'on ne montre pas.
pub const MASKED_URL: &str = "[adresse masquée]";
/// Remplacement d'une valeur secrète.
pub const MASKED: &str = "[masqué]";
/// Remplacement d'un jeton long (clé, JWT, identifiant complet).
pub const MASKED_TOKEN: &str = "[jeton masqué]";
/// Remplacement d'un courriel.
pub const MASKED_EMAIL: &str = "[courriel masqué]";

/// Réduit une adresse à `schéma://hôte[:port]`. `private` (onglet privé),
/// adresse sans hôte (`data:`, `file:`, `blob:`, `javascript:`…) ou
/// illisible : « [adresse masquée] ». Jamais d'identifiants, de chemin, de
/// requête ni de fragment.
pub fn redact_url(url: &str, private: bool) -> String {
    if private {
        return MASKED_URL.to_owned();
    }
    let Ok(parsed) = url::Url::parse(url.trim()) else { return MASKED_URL.to_owned() };
    let scheme = parsed.scheme();
    if matches!(scheme, "file" | "data" | "blob" | "javascript" | "filesystem") {
        return MASKED_URL.to_owned();
    }
    match parsed.host_str() {
        Some(host) if !host.is_empty() => match parsed.port() {
            Some(port) => format!("{scheme}://{host}:{port}"),
            None => format!("{scheme}://{host}"),
        },
        _ => MASKED_URL.to_owned(),
    }
}

/// Hôte seul (refus de certificat, erreurs réseau) ; « [adresse masquée] »
/// si privé ou illisible.
pub fn host_only(url: &str, private: bool) -> String {
    if private {
        return MASKED_URL.to_owned();
    }
    url::Url::parse(url.trim())
        .ok()
        .and_then(|u| u.host_str().filter(|h| !h.is_empty()).map(str::to_owned))
        .unwrap_or_else(|| MASKED_URL.to_owned())
}

/// Masque tout ce qui ne doit pas finir dans un journal (cf. en-tête du
/// module). Idempotent : `redact(redact(x)) == redact(x)`. `home` : dossier
/// du profil (`C:\Users\Lou`, `/home/lou`), remplacé où qu'il apparaisse.
pub fn redact(text: &str, home: Option<&str>) -> String {
    // Une ligne par enregistrement : retours à la ligne visibles, contrôles retirés.
    let mut flat = String::with_capacity(text.len().min(MAX_MESSAGE_CHARS * 4));
    for c in text.chars() {
        match c {
            '\n' => flat.push_str(" ⏎ "),
            '\r' => {}
            '\t' => flat.push(' '),
            c if c.is_control() => {}
            c => flat.push(c),
        }
    }
    let text = mask_profile_paths(&flat, home);
    let text = mask_words(&text);
    truncate_chars(text.trim(), MAX_MESSAGE_CHARS)
}

fn truncate_chars(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_owned(),
    }
}

/// Position (octets) de `needle` dans `hay`, casse ASCII ignorée, à partir de `from`.
fn find_ci(hay: &str, needle: &str, from: usize) -> Option<usize> {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    (from..=h.len() - n.len()).find(|&i| hay.is_char_boundary(i) && h[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// Chemins sous le profil : `home` exact, puis formes génériques
/// (`X:\Users\nom`, `/home/nom`, `/Users/nom`, stockage partagé d'Android).
fn mask_profile_paths(text: &str, home: Option<&str>) -> String {
    let mut out = text.to_owned();
    if let Some(home) = home.map(|h| h.trim_end_matches(['\\', '/'])).filter(|h| h.len() >= 3) {
        let repl = if home.contains('\\') || home.as_bytes().get(1) == Some(&b':') { "%USERPROFILE%" } else { "~" };
        let mut from = 0;
        while let Some(i) = find_ci(&out, home, from) {
            out.replace_range(i..i + home.len(), repl);
            from = i + repl.len();
        }
    }
    // Windows : `C:\Users\<nom>` ou `C:/Users/<nom>` (nom jusqu'au séparateur suivant).
    for sep in ['\\', '/'] {
        let pat = format!(":{sep}users{sep}");
        let mut from = 0;
        while let Some(i) = find_ci(&out, &pat, from) {
            let Some(start) = i.checked_sub(1).filter(|&s| out.as_bytes()[s].is_ascii_alphabetic()) else {
                from = i + pat.len();
                continue;
            };
            let name_start = i + pat.len();
            let rest = &out[name_start..];
            let name_len = rest.find(['\\', '/']).unwrap_or_else(|| rest.find(char::is_whitespace).unwrap_or(rest.len()));
            if name_len == 0 {
                from = name_start;
                continue;
            }
            out.replace_range(start..name_start + name_len, "%USERPROFILE%");
            from = start + "%USERPROFILE%".len();
        }
    }
    // Unix : `/home/<nom>`, `/Users/<nom>` ; Android : `/storage/emulated/<n>`, `/sdcard`.
    for prefix in ["/home/", "/Users/", "/storage/emulated/"] {
        let mut from = 0;
        while let Some(i) = out[from..].find(prefix).map(|i| i + from) {
            // Pas au milieu d'un mot (`https://x/home/…` est déjà une adresse).
            if i > 0 && !out[..i].ends_with([' ', '"', '\'', '(', '=', ':']) {
                from = i + prefix.len();
                continue;
            }
            let name_start = i + prefix.len();
            let rest = &out[name_start..];
            let name_len = rest.find(['/', ' ', '"', '\'', ')']).unwrap_or(rest.len());
            if name_len == 0 {
                from = name_start;
                continue;
            }
            out.replace_range(i..name_start + name_len, "~");
            from = i + 1;
        }
    }
    let mut from = 0;
    while let Some(i) = out[from..].find("/sdcard").map(|i| i + from) {
        let end = i + "/sdcard".len();
        let boundary_before = i == 0 || out[..i].ends_with([' ', '"', '\'', '(', '=', ':']);
        let boundary_after = out[end..].chars().next().is_none_or(|c| c == '/' || !c.is_alphanumeric());
        if boundary_before && boundary_after {
            out.replace_range(i..end, "~");
            from = i + 1;
        } else {
            from = end;
        }
    }
    out
}

/// Clés dont la valeur est toujours secrète, après `=` ou `:`.
const STRONG_KEYS: [&str; 16] = [
    "password",
    "passwd",
    "passphrase",
    "motdepasse",
    "mot_de_passe",
    "mdp",
    "secret",
    "token",
    "cookie",
    "authorization",
    "apikey",
    "api_key",
    "api-key",
    "bearer",
    "credential",
    "otp",
];
/// Clés secrètes seulement sous la forme `clé=valeur` (paramètres).
const WEAK_KEYS: [&str; 10] = ["pwd", "pass", "key", "sid", "session", "sessionid", "auth", "code", "pin", "csrf"];

/// Nom de clé normalisé : minuscules, sans guillemets ni ponctuation autour.
fn key_name(raw: &str) -> String {
    raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-').to_lowercase()
}

fn is_strong_key(key: &str) -> bool {
    STRONG_KEYS.iter().any(|k| key == *k || key.ends_with(&format!("_{k}")) || key.ends_with(&format!("-{k}")))
        || key.contains("password")
        || key.contains("token")
        || key.contains("secret")
        || key.contains("cookie")
}

fn is_secret_key(key: &str, strong_only: bool) -> bool {
    is_strong_key(key) || (!strong_only && WEAK_KEYS.contains(&key))
}

/// Traitement mot à mot (séparateurs d'espaces conservés).
fn mask_words(text: &str) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    // `Bearer x`, `token: x`, `Cookie: a=b; c=d` : le(s) mot(s) suivant(s) masqué(s).
    let mut mask_next = 0usize;
    let mut mask_rest = false;
    for word in words {
        if word.is_empty() {
            out.push(String::new());
            continue;
        }
        if mask_rest {
            continue;
        }
        if mask_next > 0 {
            mask_next -= 1;
            out.push(MASKED.to_owned());
            continue;
        }
        let lower = key_name(word);
        if (lower == "bearer" || lower == "basic") && !word.contains(['=', ':']) {
            out.push(word.to_owned());
            mask_next = 1;
            continue;
        }
        // `clé:` / `clé=` isolé, valeur dans le mot suivant.
        if let Some(key) = word.strip_suffix(':').or_else(|| word.strip_suffix('=')) {
            let k = key_name(key);
            if k == "cookie" || k == "set-cookie" || k == "authorization" {
                out.push(word.to_owned());
                out.push(MASKED.to_owned());
                mask_rest = true;
                continue;
            }
            if is_secret_key(&k, word.ends_with(':')) {
                out.push(word.to_owned());
                mask_next = 1;
                continue;
            }
        }
        out.push(mask_word(word));
    }
    out.join(" ")
}

/// Un mot : adresse, courriel, jeton long, paires `clé=valeur`, requête.
fn mask_word(word: &str) -> String {
    // Adresse web (`schéma://…`) n'importe où dans le mot.
    if let Some(sep) = word.find("://") {
        let start = word[..sep]
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            .last()
            .map_or(sep, |(i, _)| i);
        if start < sep {
            // Fin de l'adresse : ponctuation finale exclue.
            let tail = &word[sep + 3..];
            let len = tail.find(['"', '\'', '<', '>', '`', ')', ']', '}', '|']).unwrap_or(tail.len());
            let mut end = sep + 3 + len;
            while end > sep + 3 && word[..end].ends_with(['.', ',', ';', '!']) {
                end -= 1;
            }
            let url = &word[start..end];
            let reduced = if is_redacted_url(url) { url.to_owned() } else { redact_url(url, false) };
            // `blob:`, `filesystem:` collés devant : rien à montrer.
            let mut prefix = &word[..start];
            let mut reduced = reduced;
            for wrapper in ["blob:", "filesystem:"] {
                if let Some(p) = prefix.strip_suffix(wrapper) {
                    prefix = p;
                    reduced = MASKED_URL.to_owned();
                }
            }
            return format!("{}{}{}", mask_word(prefix), reduced, mask_word(&word[end..]));
        }
    }
    let bare = word.trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | '<' | '>' | ',' | ';' | '.' | '[' | ']'));
    let lower = bare.to_ascii_lowercase();
    if ["data:", "javascript:", "blob:", "file:"].iter().any(|p| lower.starts_with(p)) && bare.len() > 5 {
        return word.replacen(bare, MASKED_URL, 1);
    }
    if is_email(bare) {
        return word.replacen(bare, MASKED_EMAIL, 1);
    }
    if is_long_token(bare) {
        return word.replacen(bare, MASKED_TOKEN, 1);
    }
    let mut word = mask_pairs(word);
    // Requête d'un chemin sans schéma (`/api/x?a=1`) : coupée.
    if let Some(q) = word.find('?') {
        if word[q..].contains('=') {
            word.truncate(q);
            word.push_str("?[…]");
        }
    }
    word
}

/// Déjà réduite par [`redact_url`] (`schéma://hôte[:port]`, sans chemin) ?
fn is_redacted_url(url: &str) -> bool {
    url.split_once("://").is_some_and(|(_, rest)| !rest.is_empty() && !rest.contains(['/', '?', '#', '@']))
}

/// `clé=valeur` / `"clé":"valeur"` dans un mot : valeurs secrètes masquées.
fn mask_pairs(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut rest = word;
    loop {
        let Some(i) = rest.find(['=', ':']) else {
            out.push_str(rest);
            return out;
        };
        let sep = rest.as_bytes()[i];
        // Nom de clé : remonte jusqu'à un délimiteur.
        let key_start = rest[..i].rfind(['&', '?', ';', ',', '{', ' ', '(']).map_or(0, |p| p + 1);
        let key = key_name(&rest[key_start..i]);
        out.push_str(&rest[..=i]);
        rest = &rest[i + 1..];
        if !key.is_empty() && is_secret_key(&key, sep == b':') {
            // Valeur : jusqu'au délimiteur suivant (guillemets conservés).
            let quoted = rest.starts_with('"') || rest.starts_with('\'');
            let body = if quoted { &rest[1..] } else { rest };
            let end = if quoted {
                body.find(['"', '\'']).unwrap_or(body.len())
            } else {
                body.find(['&', ';', ',', '}', ')']).unwrap_or(body.len())
            };
            if end > 0 && &body[..end] != MASKED {
                if quoted {
                    out.push(rest.as_bytes()[0] as char);
                }
                out.push_str(MASKED);
                rest = &body[end..];
            }
        }
    }
}

fn is_email(s: &str) -> bool {
    let Some((user, domain)) = s.split_once('@') else { return false };
    !user.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && user.chars().all(|c| c.is_alphanumeric() || "._%+-".contains(c))
        && domain.chars().all(|c| c.is_alphanumeric() || ".-".contains(c))
}

/// Jeton probable : ≥ 32 caractères base64/hex avec chiffres et lettres, ou
/// JWT (`eyJ….….…`).
fn is_long_token(s: &str) -> bool {
    if s.starts_with("eyJ") && s.split('.').count() == 3 && s.len() >= 30 {
        return true;
    }
    s.chars().count() >= 32
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '_' | '-'))
        && s.chars().any(|c| c.is_ascii_digit())
        && s.chars().any(|c| c.is_ascii_alphabetic())
}

// ── Tampon circulaire ───────────────────────────────────────────────────

/// Dernières lignes en mémoire (borné : les plus anciennes sortent).
#[derive(Debug, Clone)]
pub struct Ring<T> {
    cap: usize,
    items: VecDeque<T>,
}

impl<T> Ring<T> {
    pub fn new(cap: usize) -> Self {
        Self { cap: cap.max(1), items: VecDeque::new() }
    }

    pub fn push(&mut self, item: T) {
        if self.items.len() == self.cap {
            self.items.pop_front();
        }
        self.items.push_back(item);
    }

    /// Ajoute des éléments plus anciens devant (relecture du fichier au
    /// démarrage), dans la limite de la place restante.
    pub fn prepend(&mut self, older: impl IntoIterator<Item = T, IntoIter: DoubleEndedIterator>) {
        for item in older.into_iter().rev() {
            if self.items.len() == self.cap {
                break;
            }
            self.items.push_front(item);
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }
}

/// Les `n` dernières lignes non vides d'un texte.
pub fn tail_lines(text: &str, n: usize) -> Vec<&str> {
    let mut lines: Vec<&str> = text.lines().rev().filter(|l| !l.trim().is_empty()).take(n).collect();
    lines.reverse();
    lines
}

/// Lignes d'une trace système (Android : rapport d'ANR ou tombstone),
/// `max` au plus, 300 caractères chacune. Texte → ses lignes non vides ;
/// binaire (tombstone protobuf, Android 12+) → ses suites de caractères
/// imprimables (≥ 6), où se lisent les fonctions et bibliothèques de la
/// pile. À masquer ensuite comme tout message ([`Record::new`]).
pub fn trace_lines(bytes: &[u8], max: usize) -> Vec<String> {
    let clip = |s: &str| s.trim_end().chars().take(300).collect::<String>();
    if let Ok(text) = std::str::from_utf8(bytes) {
        let control = text.chars().filter(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')).count();
        if control * 50 <= text.chars().count() {
            return text.lines().filter(|l| !l.trim().is_empty()).take(max).map(clip).collect();
        }
    }
    let mut out = Vec::new();
    let mut run = String::new();
    for &b in bytes.iter().chain(std::iter::once(&0u8)) {
        if (0x20..0x7f).contains(&b) {
            run.push(b as char);
            continue;
        }
        if run.trim().len() >= 6 {
            out.push(clip(run.trim()));
            if out.len() == max {
                break;
            }
        }
        run.clear();
    }
    out
}

// ── Verbosité ───────────────────────────────────────────────────────────

/// Réglage « Journal de diagnostic » : Normal (erreur, avertissement,
/// info) ou Détaillé (plus détail), ce dernier jusqu'à `until` (Unix, s).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Verbosity {
    #[default]
    Normal,
    Detailed {
        until: i64,
    },
}

impl Verbosity {
    /// Mode détaillé pour 24 h à partir de `now` (Unix, s).
    pub fn detailed_from(now: i64) -> Self {
        Self::Detailed { until: now.saturating_add(DETAIL_SECS) }
    }

    /// Mode en vigueur à `now` (le détaillé expiré redevient normal).
    pub fn effective(self, now: i64) -> Self {
        match self {
            Self::Detailed { until } if now >= until => Self::Normal,
            v => v,
        }
    }

    pub fn is_detailed(self, now: i64) -> bool {
        matches!(self.effective(now), Self::Detailed { .. })
    }

    /// `level` est-il écrit à `now` ?
    pub fn allows(self, level: Level, now: i64) -> bool {
        level != Level::Detail || self.is_detailed(now)
    }

    /// Fichier de réglage : `normal` ou `detail <until>`.
    pub fn serialize(self) -> String {
        match self {
            Self::Normal => "normal".to_owned(),
            Self::Detailed { until } => format!("detail {until}"),
        }
    }

    /// Lecture tolérante (inconnu → normal).
    pub fn parse(s: &str) -> Self {
        let mut it = s.split_whitespace();
        match (it.next(), it.next().and_then(|u| u.parse().ok())) {
            (Some("detail"), Some(until)) => Self::Detailed { until },
            _ => Self::Normal,
        }
    }
}

// ── Export ──────────────────────────────────────────────────────────────

/// Note affichée avant l'export / le partage, et en tête du fichier.
pub const EXPORT_NOTE: &str = "Les adresses visitées sont réduites au nom du site (ou masquées pour les onglets \
privés) ; mots de passe, jetons, cookies, contenu du coffre et valeurs de formulaires ne sont jamais écrits.";

/// Texte du fichier exporté : en-tête puis lignes (masquées à nouveau,
/// par précaution). `platform` : « Windows », « Android » ; `when` :
/// horodatage lisible de l'export.
pub fn export_text<'a>(platform: &str, version: &str, when: &str, lines: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = format!("Journal de diagnostic Nyx — {platform} {version}\nExporté le {when}\n{EXPORT_NOTE}\n\n");
    for line in lines {
        out.push_str(&redact_line(line));
        out.push('\n');
    }
    out
}

/// Remasque une ligne déjà écrite (préfixe horodaté conservé tel quel).
pub fn redact_line(line: &str) -> String {
    match parse_line(line) {
        Some(p) => {
            let head_len = line.len() - p.message.len();
            format!("{}{}", &line[..head_len], redact(p.message, None))
        }
        None => redact(line, None),
    }
}

/// Nom proposé pour l'export : `nyx-journal-AAAA-MM-JJ.txt`.
pub fn export_file_name(unix_ms: i64, utc_offset_min: i32) -> String {
    format!("nyx-journal-{}.txt", &stamp(unix_ms, utc_offset_min)[..10])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> String {
        redact(s, None)
    }

    // ── Adresses ──

    #[test]
    fn urls_keep_scheme_and_host_only() {
        assert_eq!(redact_url("https://bank.example/compte/123?token=abc#frag", false), "https://bank.example");
        assert_eq!(redact_url("http://user:pw@site.test:8080/p", false), "http://site.test:8080");
        assert_eq!(redact_url("https://bank.example/x", true), MASKED_URL);
        for masked in ["data:text/html,<b>x</b>", "file:///C:/Users/Lou/a.pdf", "javascript:alert(1)", "pas une url", ""] {
            assert_eq!(redact_url(masked, false), MASKED_URL, "{masked}");
        }
        assert_eq!(host_only("https://xn--80ak6aa92e.com/a?b=c", false), "xn--80ak6aa92e.com");
        assert_eq!(host_only("https://a.test/", true), MASKED_URL);
        assert_eq!(host_only("about:blank", false), MASKED_URL);
    }

    #[test]
    fn urls_in_free_text_are_reduced() {
        let out = r("échec de https://mail.example.com/inbox/42?session=XYZ#m, puis (http://a.test/b).");
        assert_eq!(out, "échec de https://mail.example.com, puis (http://a.test).");
        assert!(!r("voir \"https://x.test/secret/path\"").contains("secret"));
        assert_eq!(r("blob:https://site.test/1234-5678"), MASKED_URL);
        assert_eq!(r("wss://chat.test/socket?auth=1"), "wss://chat.test");
        assert_eq!(r("data:image/png;base64,iVBORw0KGgo="), MASKED_URL);
        assert!(!r("nyx://settings?x=1").contains("x=1"));
    }

    #[test]
    fn query_strings_are_cut_without_scheme() {
        assert_eq!(r("GET /api/login?user=lou&next=/home"), "GET /api/login?[…]");
        assert_eq!(r("pourquoi?"), "pourquoi?");
    }

    // ── Secrets ──

    #[test]
    fn secrets_never_survive() {
        let cases = [
            "password=hunter2",
            "mot_de_passe=hunter2",
            "token=hunter2",
            "access_token=hunter2&x=1",
            "\"password\":\"hunter2\"",
            "{\"refresh_token\": \"hunter2\"}",
            "Authorization: Bearer hunter2",
            "Cookie: SID=hunter2; HSID=hunter2",
            "set-cookie: a=hunter2",
            "passphrase: hunter2",
            "api_key=hunter2",
            "x-api-key=hunter2",
            "mdp: hunter2",
            "Bearer hunter2",
            "pwd=hunter2",
            "sid=hunter2",
            "code=hunter2",
        ];
        for c in cases {
            let out = r(c);
            assert!(!out.contains("hunter2"), "{c} → {out}");
            assert!(out.contains(MASKED), "{c} → {out}");
        }
    }

    #[test]
    fn harmless_text_is_kept() {
        for s in [
            "Onglet 3 fermé",
            "HRESULT 0x80070005 (accès refusé)",
            "session : 4 onglets restaurés",
            "erreur : délai dépassé",
            "liste EasyList : 1234567 octets en 840 ms",
            "pair 3f9a2c1b : 12 envoyés, 4 reçus",
            "crates/nyx-win/src/webview2.rs:120:5",
        ] {
            assert_eq!(r(s), s);
        }
    }

    #[test]
    fn long_tokens_and_emails_are_masked() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
        assert_eq!(r(&format!("jeton {jwt}")), format!("jeton {MASKED_TOKEN}"));
        assert_eq!(r("clé 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"), format!("clé {MASKED_TOKEN}"));
        assert_eq!(r("compte lou.dupont+nyx@mail.example.fr connecté"), format!("compte {MASKED_EMAIL} connecté"));
        assert_eq!(r("(lou@x.org)"), format!("({MASKED_EMAIL})"));
    }

    // ── Chemins ──

    #[test]
    fn profile_paths_are_hidden() {
        assert_eq!(
            redact(r"ouvert C:\Users\Jean Dupont\AppData\Local\Nyx\vault.db", Some(r"C:\Users\Jean Dupont")),
            r"ouvert %USERPROFILE%\AppData\Local\Nyx\vault.db"
        );
        assert_eq!(r(r"ouvert c:\users\lou\Downloads\relevé.pdf"), r"ouvert %USERPROFILE%\Downloads\relevé.pdf");
        assert_eq!(r("C:/Users/lou/x"), "%USERPROFILE%/x");
        assert_eq!(r(r"\\?\C:\Users\lou"), r"\\?\%USERPROFILE%");
        assert_eq!(r("lu /home/lou/.config/nyx"), "lu ~/.config/nyx");
        assert_eq!(r("/storage/emulated/0/Download/a.pdf"), "~/Download/a.pdf");
        assert_eq!(r("dans /sdcard/Download"), "dans ~/Download");
        assert_eq!(redact("/home/lou/x", Some("/home/lou")), "~/x");
        // Dossier propre à l'app (pas le profil) : gardé.
        assert_eq!(r("/data/user/0/io.nyx.browser/files"), "/data/user/0/io.nyx.browser/files");
    }

    #[test]
    fn redaction_is_idempotent_and_total() {
        let samples = [
            "https://a.test/x?token=1 password=p C:\\Users\\lou\\x lou@x.org",
            "Cookie: a=b",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
            "ligne 1\nligne 2\r\n\tfin",
        ];
        for s in samples {
            let once = r(s);
            assert_eq!(r(&once), once, "{s}");
            assert!(!once.contains('\n') && !once.contains('\t'));
        }
    }

    #[test]
    fn hostile_input_never_panics_and_is_bounded() {
        for s in ["", "://", "a://", "=:=:", "\"password\":", "token=", "Bearer", "C:\\Users\\", "/home/", "日本://x", "x?=", "@", "a@b"] {
            let _ = r(s);
            let _ = redact(s, Some("C:\\Users\\x"));
            let _ = parse_line(s);
        }
        let huge = "é".repeat(10_000);
        assert_eq!(r(&huge).chars().count(), MAX_MESSAGE_CHARS + 1);
    }

    // ── Lignes ──

    #[test]
    fn stamp_is_local_and_exact() {
        // 2026-12-04 13:03:22.123 UTC.
        let ms = 1_796_389_402_123;
        assert_eq!(stamp(ms, 60), "2026-12-04 14:03:22.123 +01:00");
        assert_eq!(stamp(ms, -300), "2026-12-04 08:03:22.123 -05:00");
        assert_eq!(stamp(0, 0), "1970-01-01 00:00:00.000 +00:00");
        assert_eq!(stamp(951_782_400_000, 0), "2000-02-29 00:00:00.000 +00:00");
    }

    #[test]
    fn line_round_trip() {
        let rec = Record::new(1_796_389_402_123, 60, Level::Avertissement, "mises à jour", "échec https://u.test/a?k=v", None);
        let line = rec.line();
        assert_eq!(line, "2026-12-04 14:03:22.123 +01:00 AVERT  [mises à jour] échec https://u.test");
        let p = parse_line(&line).unwrap();
        assert_eq!((p.level, p.area, p.message), (Level::Avertissement, "mises à jour", "échec https://u.test"));
        assert_eq!(p.stamp, "2026-12-04 14:03:22.123 +01:00");
        let d = Record::new(0, 0, Level::Detail, "[x]\n", "m", None).line();
        assert_eq!(parse_line(&d).map(|p| (p.level, p.area)), Some((Level::Detail, "x")));
        assert!(parse_line("n'importe quoi").is_none());
    }

    #[test]
    fn filters() {
        let line = Record::new(0, 0, Level::Erreur, area::RESEAU, "Certificat refusé : bank.test", None).line();
        assert!(matches(&line, None, None, ""));
        assert!(matches(&line, Some(Level::Erreur), Some("réseau"), "CERTIFICAT"));
        assert!(!matches(&line, Some(Level::Info), None, ""));
        assert!(!matches(&line, None, Some("coffre"), ""));
        assert!(!matches(&line, None, None, "absent"));
        for l in Level::ALL {
            assert_eq!(Level::parse(l.tag()), Some(l));
            assert_eq!(Level::parse(l.id()), Some(l));
        }
        assert_eq!(Level::from_index(3), Level::Detail);
        assert_eq!(Level::from_index(-4), Level::Erreur);
    }

    // ── Bornes ──

    #[test]
    fn ring_is_bounded() {
        let mut ring = Ring::new(3);
        for i in 0..10 {
            ring.push(i);
        }
        assert_eq!(ring.iter().copied().collect::<Vec<_>>(), [7, 8, 9]);
        let mut ring = Ring::new(4);
        ring.push(10);
        ring.prepend([1, 2, 3, 4, 5]);
        assert_eq!(ring.iter().copied().collect::<Vec<_>>(), [3, 4, 5, 10]);
        ring.clear();
        assert!(ring.is_empty());
        assert_eq!(tail_lines("a\n\nb\nc\n", 2), ["b", "c"]);
    }

    #[test]
    fn traces_text_and_binary() {
        let text = b"*** *** ***\nBuild fingerprint: 'x'\n\nbacktrace:\n  #00 pc 0001 libnyx_ffi.so (boom+12)\n";
        assert_eq!(trace_lines(text, 3), ["*** *** ***", "Build fingerprint: 'x'", "backtrace:"]);
        let mut proto = vec![0x0a, 0x12];
        proto.extend_from_slice(b"libnyx_ffi.so");
        proto.extend_from_slice(&[0x10, 0x01, 0x1a, 0x05]);
        proto.extend_from_slice(b"ab");
        proto.extend_from_slice(&[0x22, 0x0c]);
        proto.extend_from_slice(b"nyx_ffi::boom");
        assert_eq!(trace_lines(&proto, 10), ["libnyx_ffi.so", "nyx_ffi::boom"]);
        assert_eq!(trace_lines(&proto, 1).len(), 1);
        assert!(trace_lines(&[], 5).is_empty());
        assert_eq!(trace_lines("x".repeat(400).as_bytes(), 5)[0].len(), 300);
    }

    #[test]
    fn rotation_policy() {
        assert_eq!((file_name(0), file_name(2)), ("nyx.log".to_owned(), "nyx.log.2".to_owned()));
        assert!(!should_rotate(0, MAX_FILE_BYTES * 2));
        assert!(!should_rotate(10, 100));
        assert!(should_rotate(MAX_FILE_BYTES - 10, 100));
    }

    #[test]
    fn verbosity_expires_after_a_day() {
        let v = Verbosity::detailed_from(1000);
        assert!(v.allows(Level::Detail, 1000 + DETAIL_SECS - 1));
        assert!(!v.allows(Level::Detail, 1000 + DETAIL_SECS));
        assert!(v.allows(Level::Info, 1000 + DETAIL_SECS));
        assert!(!Verbosity::Normal.allows(Level::Detail, 0));
        assert_eq!(Verbosity::parse(&v.serialize()), v);
        assert_eq!(Verbosity::parse("bidon"), Verbosity::Normal);
        assert_eq!(v.effective(i64::MAX), Verbosity::Normal);
    }

    #[test]
    fn export_has_note_and_remasks() {
        let lines = ["2026-12-04 14:03:22.123 +01:00 INFO   [x] voir https://a.test/p?token=1", "brut password=p"];
        let text = export_text("Windows", "0.15.0", "04/12/2026 14:05", lines);
        assert!(text.starts_with("Journal de diagnostic Nyx — Windows 0.15.0\n"));
        assert!(text.contains(EXPORT_NOTE));
        assert!(text.contains("[x] voir https://a.test\n") && !text.contains("token=1"));
        assert!(text.contains("password=[masqué]"));
        assert_eq!(export_file_name(1_796_389_402_123, 60), "nyx-journal-2026-12-04.txt");
    }
}
