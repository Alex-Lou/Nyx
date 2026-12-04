//! Analyse de risque d'un nom de domaine — détecte les attaques par homographes
//! Unicode (cyrillique vs latin), le punycode brut, les noms qui imitent des
//! sites connus.
//!
//! Deux niveaux :
//!   • [`analyze`] : niveau de risque (affichage ASCII, refus d'auto-fill,
//!     téléchargements) — inchangé pour les noms ASCII ;
//!   • [`lookalike`] : **sosie** d'un site connu (banques, paiement,
//!     administrations françaises, grands services), pour l'alerte de
//!     NyxGuard. Le verdict porte l'adresse réelle (forme ASCII / punycode)
//!     et la position des caractères trompeurs, que l'UI met en évidence.
//!
//! Faux positifs : volontairement rares. Un nom n'est un sosie que s'il
//! ressemble à une marque de [`BRANDS`] (squelette identique, une seule
//! faute de frappe sur un nom long, marque collée par tirets pour quelques
//! cibles d'hameçonnage connues, ou domaine de la marque glissé dans les
//! sous-domaines) sans être l'un de ses domaines. Les IDN légitimes d'un
//! seul alphabet (`société.fr`, `bücher.de`, `日本語.jp`) ne déclenchent
//! rien ; les mélanges japonais / chinois / coréens usuels non plus.
//!
//! **Pas de blocage brutal** : l'UI garde toujours « Continuer quand même ».

use std::collections::HashSet;

use crate::sec_log::{self, Level};
use crate::url;

/// Niveau de risque global d'un domaine.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Risk {
    /// ASCII pur, ou IDN clean (un seul script, pas de ressemblance).
    Safe,
    /// IDN légitime mais mérite l'affichage Unicode + tooltip ASCII.
    Suspicious,
    /// Mixed-script ou imitation de domaine connu → ne JAMAIS auto-fill.
    Dangerous,
}

/// Verdict détaillé pour un host — exposé tel quel à l'UI.
#[derive(Debug, Clone)]
pub struct Analysis {
    pub risk:         Risk,
    /// Forme Unicode affichable (ce que l'œil voit).
    pub unicode_host: String,
    /// Forme ASCII canonique (ce que le DNS résout). Inclut les `xn--`.
    pub ascii_host:   String,
    pub has_punycode: bool,
    pub mixed_script: bool,
}

/// Extrait l'host d'une URL puis analyse. Retourne `None` pour les URLs
/// internes (`nyx://`, `file://`, `data:`…) qui n'ont pas d'host à juger.
pub fn analyze_url(u: &str) -> Option<Analysis> {
    if !matches!(url::scheme_of(u).as_deref(), Some("http" | "https")) {
        return None;
    }
    let host = url::host_of(u)?;
    Some(analyze(host.strip_prefix("www.").unwrap_or(&host)))
}

/// Analyse un host. Idempotent, déterministe, sans I/O — pure logic.
pub fn analyze(host: &str) -> Analysis {
    let host = host.trim().trim_end_matches('.');

    // Punycode (`xn--…`) : WebKit nous donne l'URL en ASCII — on la décode
    // pour juger l'homographe sur sa forme Unicode réelle.
    if host.is_ascii() && host.split('.').any(|l| l.starts_with("xn--")) {
        let (unicode, _) = idna::domain_to_unicode(host);
        if !unicode.is_ascii() {
            return analyze(&unicode);
        }
    }

    // ASCII direct / IP / localhost → pas d'IDN.
    if host.is_ascii() {
        return Analysis {
            risk:         Risk::Safe,
            unicode_host: host.to_string(),
            ascii_host:   host.to_string(),
            has_punycode: host.split('.').any(|l| l.starts_with("xn--")),
            mixed_script: false,
        };
    }

    // Domaine Unicode : on convertit en ASCII (Punycode).
    let ascii = idna::domain_to_ascii(host).unwrap_or_else(|_| host.to_string());
    let unicode = idna::domain_to_unicode(&ascii).0;

    let mixed = has_mixed_scripts(&unicode);
    let imitation = lookalike(&ascii).is_some();

    let risk = if mixed || imitation {
        Risk::Dangerous
    } else {
        Risk::Suspicious  // IDN propre = à afficher en clair, pas à bloquer
    };

    match risk {
        Risk::Dangerous => sec_log::emit(Level::Warn,
            &format!("suspicious IDN: {ascii} ({unicode})")),
        Risk::Suspicious => sec_log::emit(Level::Warn,
            &format!("IDN domain: {ascii} ({unicode})")),
        Risk::Safe => {}
    }

    Analysis {
        risk,
        unicode_host: unicode,
        ascii_host:   ascii,
        has_punycode: true,
        mixed_script: mixed,
    }
}

// ─── Scripts ────────────────────────────────────────────────────────────────

#[derive(PartialEq, Eq, Hash, Clone, Copy, Debug)]
enum Script { Common, Latin, Cyrillic, Greek, Hebrew, Arabic, Han, Kana, Hangul, Other }

/// Classifie un caractère par script principal. Chiffres + tirets dans
/// `Common` (jamais mixed à eux seuls).
fn script_of(c: char) -> Option<Script> {
    if c.is_ascii_digit() || c == '-' { return Some(Script::Common); }
    let cp = c as u32;
    Some(match cp {
        0x0041..=0x005A | 0x0061..=0x007A => Script::Latin,   // a-z A-Z
        0x00C0..=0x024F | 0x1E00..=0x1EFF => Script::Latin,   // latin étendu
        0x0250..=0x02AF                   => Script::Latin,   // API (ɑ, ɩ…)
        0x0400..=0x052F                   => Script::Cyrillic,
        0x0370..=0x03FF | 0x1F00..=0x1FFF => Script::Greek,
        0x0590..=0x05FF                   => Script::Hebrew,
        0x0600..=0x06FF                   => Script::Arabic,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF => Script::Han,
        0x3040..=0x30FF | 0x31F0..=0x31FF => Script::Kana,
        0x1100..=0x11FF | 0xAC00..=0xD7AF => Script::Hangul,
        0x3000..=0x303F | 0xFF00..=0xFFEF => Script::Common,  // ponctuation CJK
        _ if c.is_alphabetic() => Script::Other,
        _ => return None, // emojis, combinants…
    })
}

/// Combinaisons admises dans un même label (UTS 39, « Highly Restrictive ») :
/// un seul alphabet, ou latin + écritures japonaise / chinoise / coréenne.
fn allowed_combo(set: &HashSet<Script>) -> bool {
    let mut s: HashSet<Script> = set.iter().copied().filter(|x| *x != Script::Common).collect();
    if s.len() <= 1 {
        return true;
    }
    s.remove(&Script::Latin);
    s.remove(&Script::Han);
    s.is_empty() || s.iter().all(|x| *x == Script::Kana) || s.iter().all(|x| *x == Script::Hangul)
}

/// Mélange d'alphabets interdit dans un label. Le piège classique : un `а`
/// cyrillique (U+0430) au milieu de `paypal.com` (latin).
fn has_mixed_scripts(s: &str) -> bool {
    s.split('.').any(|label| {
        let set: HashSet<Script> = label.chars().filter_map(script_of).collect();
        !allowed_combo(&set)
    })
}

// ─── Squelettes (confusables) ──────────────────────────────────────────────

/// Confusable Unicode → lettre ASCII (liste pragmatique des plus exploités,
/// plus les lettres accentuées latines ramenées à leur base).
fn fold_char(c: char) -> Option<char> {
    Some(match c {
        // Cyrillique.
        'а' | 'ӑ' | 'ӓ' => 'a', 'в' => 'b', 'с' | 'ҫ' => 'c', 'ԁ' => 'd', 'е' | 'ё' | 'ѐ' => 'e',
        'һ' => 'h', 'і' | 'ї' => 'i', 'ӏ' => 'l', 'ј' => 'j', 'к' => 'k', 'м' => 'm', 'н' => 'h', 'о' | 'ӧ' => 'o',
        'р' => 'p', 'ԛ' => 'q', 'ѕ' => 's', 'т' => 't', 'ц' => 'u', 'ѵ' => 'v', 'ԝ' => 'w', 'х' => 'x',
        'у' | 'ү' => 'y', 'ꙇ' => 'l',
        // Grec.
        'α' | 'ά' => 'a', 'β' => 'b', 'ε' | 'έ' => 'e', 'η' => 'n', 'ι' | 'ί' => 'i', 'κ' => 'k',
        'ν' => 'v', 'ο' | 'ό' => 'o', 'ρ' => 'p', 'τ' => 't', 'υ' | 'ύ' => 'u', 'χ' => 'x', 'γ' => 'y',
        // Latin : API, sans point, lettres modifiées.
        'ɑ' => 'a', 'ɡ' => 'g', 'ɩ' | 'ı' | 'ɪ' => 'i', 'ʟ' | 'ⅼ' => 'l', 'ո' => 'n', 'ʀ' => 'r',
        'ꜱ' => 's', 'ᴠ' => 'v', 'ᴡ' => 'w', 'ᴢ' => 'z',
        // Latin accentué → base.
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ǎ' | 'ạ' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c', 'ď' | 'đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'ẹ' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g', 'ĥ' | 'ħ' => 'h',
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ị' => 'i', 'ĵ' => 'j', 'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l', 'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ọ' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r', 'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's', 'ţ' | 'ť' | 'ŧ' | 'ț' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ụ' => 'u', 'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' => 'y', 'ź' | 'ż' | 'ž' => 'z',
        _ => return None,
    })
}

/// Squelette d'un label : confusables ramenés à l'ASCII, puis chiffres et
/// digrammes trompeurs (`0`→`o`, `1`→`l`, `rn`→`m`, `vv`→`w`).
fn skeleton(label: &str) -> String {
    let folded: String = label.chars().map(|c| if c.is_ascii() { c } else { fold_char(c).unwrap_or(c) }).collect();
    folded.replace('0', "o").replace('1', "l").replace("rn", "m").replace("vv", "w")
}

/// Label entièrement fait de lettres cyrilliques / grecques qui imitent
/// toutes une lettre latine (`аррӏе`, `сосо`) : illisible pour l'œil.
fn whole_script_confusable(label: &str) -> bool {
    let letters: Vec<char> = label.chars().filter(|c| *c != '-' && !c.is_ascii_digit()).collect();
    !letters.is_empty()
        && letters.iter().all(|c| matches!(script_of(*c), Some(Script::Cyrillic | Script::Greek)))
        && letters.iter().all(|c| fold_char(*c).is_some())
}

/// Au plus une modification (substitution, insertion, suppression, ou
/// inversion de deux lettres voisines) entre `a` et `b`, différents.
fn one_edit(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a == b || a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let p = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let s = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
    if a.len() == b.len() {
        // Substitution, ou deux voisines inversées.
        p + s + 1 >= a.len() || (p + 2 + s == a.len() && a[p] == b[p + 1] && a[p + 1] == b[p])
    } else {
        p + s >= a.len().min(b.len())
    }
}

// ─── Sites connus ───────────────────────────────────────────────────────────

/// Une cible connue : `label` = nom tel qu'il apparaît dans le domaine,
/// `domains` = ses domaines enregistrables légitimes (jamais signalés).
#[derive(Debug)]
pub struct Brand {
    pub label: &'static str,
    pub name: &'static str,
    pub domains: &'static [&'static str],
    /// Faute de frappe signalée (nom long et peu ambigu seulement).
    typo: bool,
    /// Marque collée par tirets (`paypal-securite.com`) signalée : cibles
    /// d'hameçonnage dont les noms composés tiers sont rares.
    token: bool,
}

const fn b(label: &'static str, name: &'static str, domains: &'static [&'static str], typo: bool, token: bool) -> Brand {
    Brand { label, name, domains, typo, token }
}

/// Sites souvent imités (banques dont françaises, paiement, administrations,
/// livraison, grands services). Extensible : ajouter `domains` légitimes
/// pour chaque nouvelle entrée.
pub const BRANDS: &[Brand] = &[
    // Grands services.
    b("google", "Google", &["google.com", "google.fr", "gmail.com", "youtube.com"], false, false),
    b("gmail", "Gmail", &["gmail.com", "google.com"], false, false),
    b("youtube", "YouTube", &["youtube.com", "youtu.be", "google.com"], true, false),
    b("apple", "Apple", &["apple.com", "icloud.com"], false, false),
    b("appleid", "Apple", &["apple.com"], false, true),
    b("icloud", "iCloud", &["icloud.com", "apple.com"], false, true),
    b("microsoft", "Microsoft", &["microsoft.com", "microsoftonline.com", "live.com", "office.com", "windows.com"], true, false),
    b("microsoftonline", "Microsoft", &["microsoftonline.com", "microsoft.com"], true, false),
    b("outlook", "Outlook", &["outlook.com", "live.com", "microsoft.com", "office.com"], true, false),
    b("office365", "Microsoft 365", &["office.com", "microsoft.com"], true, false),
    b("amazon", "Amazon", &["amazon.fr", "amazon.com", "amazon.de", "amazon.co.uk", "amazon.es", "amazon.it"], false, false),
    b("paypal", "PayPal", &["paypal.com", "paypal.fr", "paypal.me", "paypalobjects.com"], true, true),
    b("facebook", "Facebook", &["facebook.com", "fb.com", "facebook.net"], true, false),
    b("instagram", "Instagram", &["instagram.com"], true, false),
    b("whatsapp", "WhatsApp", &["whatsapp.com", "whatsapp.net"], true, false),
    b("twitter", "X (Twitter)", &["twitter.com", "x.com"], true, false),
    b("linkedin", "LinkedIn", &["linkedin.com"], true, false),
    b("tiktok", "TikTok", &["tiktok.com"], false, false),
    b("snapchat", "Snapchat", &["snapchat.com"], true, false),
    b("netflix", "Netflix", &["netflix.com"], true, true),
    b("spotify", "Spotify", &["spotify.com"], true, false),
    b("leboncoin", "leboncoin", &["leboncoin.fr"], true, true),
    b("vinted", "Vinted", &["vinted.fr", "vinted.com"], false, false),
    b("dropbox", "Dropbox", &["dropbox.com"], true, false),
    b("docusign", "DocuSign", &["docusign.com", "docusign.net"], true, false),
    b("steamcommunity", "Steam", &["steamcommunity.com", "steampowered.com"], true, false),
    b("steampowered", "Steam", &["steampowered.com", "steamcommunity.com"], true, false),
    b("binance", "Binance", &["binance.com"], false, false),
    b("coinbase", "Coinbase", &["coinbase.com"], true, false),
    // Livraison, opérateurs.
    b("laposte", "La Poste", &["laposte.fr", "laposte.net", "labanquepostale.fr", "colissimo.fr"], true, true),
    b("colissimo", "Colissimo", &["colissimo.fr", "laposte.fr"], true, true),
    b("chronopost", "Chronopost", &["chronopost.fr"], true, true),
    b("orange", "Orange", &["orange.fr", "orange.com"], false, false),
    // Administrations françaises.
    b("impots", "impots.gouv.fr", &["impots.gouv.fr"], false, true),
    b("ameli", "ameli (Assurance Maladie)", &["ameli.fr"], false, true),
    b("caf", "CAF", &["caf.fr"], false, true),
    b("antai", "ANTAI (amendes)", &["antai.gouv.fr"], false, true),
    b("franceconnect", "FranceConnect", &["franceconnect.gouv.fr", "franceconnect.fr"], true, true),
    b("service-public", "Service-Public.fr", &["service-public.fr"], true, true),
    b("francetravail", "France Travail", &["francetravail.fr", "pole-emploi.fr"], true, true),
    // Banques.
    b("labanquepostale", "La Banque Postale", &["labanquepostale.fr", "laposte.fr"], true, true),
    b("credit-agricole", "Crédit Agricole", &["credit-agricole.fr", "credit-agricole.com", "ca-cib.com"], true, false),
    b("creditmutuel", "Crédit Mutuel", &["creditmutuel.fr", "creditmutuel.com"], true, false),
    b("societegenerale", "Société Générale", &["societegenerale.fr", "societegenerale.com", "sg.fr"], true, false),
    b("bnpparibas", "BNP Paribas", &["bnpparibas.com", "bnpparibas.fr", "mabanque.bnpparibas"], true, false),
    b("boursorama", "BoursoBank", &["boursorama.com", "boursobank.com", "boursorama-banque.com"], true, false),
    b("boursobank", "BoursoBank", &["boursobank.com", "boursorama.com"], true, false),
    b("caisse-epargne", "Caisse d'Épargne", &["caisse-epargne.fr"], true, false),
    b("banquepopulaire", "Banque Populaire", &["banquepopulaire.fr"], true, false),
    b("lcl", "LCL", &["lcl.fr", "lcl.com"], false, false),
    b("hsbc", "HSBC", &["hsbc.fr", "hsbc.com", "hsbc.co.uk"], false, false),
    b("revolut", "Revolut", &["revolut.com"], false, false),
    b("ingdirect", "ING", &["ing.fr", "ingdirect.fr"], true, false),
];

/// Pourquoi un nom est un sosie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Lettres d'un autre alphabet ou chiffres qui imitent la marque.
    Homograph,
    /// Une seule faute de frappe sur le nom de la marque.
    Typo,
    /// Marque collée par tirets à d'autres mots.
    Embedded,
    /// Domaine de la marque glissé dans les sous-domaines.
    Subdomain,
    /// Mélange d'alphabets dans un label (sans marque reconnue).
    MixedScript,
    /// Label entièrement en lettres étrangères qui imitent du latin.
    WholeScript,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Homograph => "homograph",
            Self::Typo => "typo",
            Self::Embedded => "embedded",
            Self::Subdomain => "subdomain",
            Self::MixedScript => "mixed",
            Self::WholeScript => "wholescript",
        }
    }
}

/// Sosie détecté.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookalike {
    /// Adresse réelle (ASCII / punycode) : ce que le DNS résout.
    pub ascii_host: String,
    /// Ce que l'œil voit.
    pub unicode_host: String,
    /// Domaine enregistrable réel (ASCII).
    pub site: String,
    /// Marque imitée (nom affichable) et son domaine principal.
    pub brand: Option<(&'static str, &'static str)>,
    pub reason: Reason,
    /// Positions (en caractères de `unicode_host`) des caractères trompeurs.
    pub marks: Vec<usize>,
}

impl Lookalike {
    /// Phrase d'explication (français) pour les alertes.
    pub fn explain(&self) -> String {
        let (name, real) = self.brand.unwrap_or(("", ""));
        match self.reason {
            Reason::Homograph => format!("ce nom utilise des caractères qui imitent {name} ({real})"),
            Reason::Typo => format!("ce nom ressemble à {name} ({real}) à une lettre près"),
            Reason::Embedded => format!("ce nom reprend « {name} » sans appartenir à {real}"),
            Reason::Subdomain => format!("ce site est {}, pas {real}", self.site),
            Reason::MixedScript => "ce nom mélange plusieurs alphabets".to_owned(),
            Reason::WholeScript => "ce nom est écrit en lettres étrangères qui imitent l'alphabet latin".to_owned(),
        }
    }

    /// Verdict pour l'UI (JSON) : `ascii`, `unicode`, `site`, `brand`,
    /// `real`, `reason`, `why`, `marks`.
    pub fn to_json(&self) -> String {
        let (name, real) = self.brand.unwrap_or(("", ""));
        serde_json::json!({
            "ascii": self.ascii_host,
            "unicode": self.unicode_host,
            "site": self.site,
            "brand": name,
            "real": real,
            "reason": self.reason.as_str(),
            "why": self.explain(),
            "marks": self.marks,
        })
        .to_string()
    }
}

/// Sosie pour une URL http(s) ; `None` sinon.
pub fn lookalike_url(u: &str) -> Option<Lookalike> {
    if !matches!(url::scheme_of(u).as_deref(), Some("http" | "https")) {
        return None;
    }
    lookalike(&url::host_of(u)?)
}

fn is_ip(host: &str) -> bool {
    host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[')
}

/// Ce host imite-t-il un site connu ? Pur, sans I/O, borné (labels ≤ 63).
pub fn lookalike(host: &str) -> Option<Lookalike> {
    let host = host.trim().trim_end_matches('.').to_lowercase();
    if host.is_empty() || host.len() > 253 || is_ip(&host) || !host.contains('.') {
        return None;
    }
    let ascii = idna::domain_to_ascii(&host).ok()?;
    let unicode = idna::domain_to_unicode(&ascii).0;
    let site = psl::domain_str(&ascii)?.to_owned();
    if BRANDS.iter().any(|br| br.domains.contains(&site.as_str())) {
        return None;
    }
    let label_ascii = site.split('.').next()?;
    let label = idna::domain_to_unicode(label_ascii).0;
    if label.chars().count() > 63 {
        return None;
    }
    // Position (caractères) du label enregistrable dans la forme Unicode.
    let sub_ascii = ascii.strip_suffix(site.as_str()).unwrap_or("").trim_end_matches('.');
    let offset = if sub_ascii.is_empty() { 0 } else { idna::domain_to_unicode(sub_ascii).0.chars().count() + 1 };
    let found = |brand: &'static Brand, reason, marks: Vec<usize>| Lookalike {
        ascii_host: ascii.clone(),
        unicode_host: unicode.clone(),
        site: site.clone(),
        brand: Some((brand.name, brand.domains[0])),
        reason,
        marks: marks.into_iter().map(|m| m + offset).collect(),
    };

    let skel = skeleton(&label);
    for brand in BRANDS {
        if label == brand.label {
            continue;
        }
        if skel == skeleton(brand.label) {
            let reason = if label.is_ascii() { Reason::Typo } else { Reason::Homograph };
            let reason = if reason == Reason::Typo && skel != label { Reason::Homograph } else { reason };
            return Some(found(brand, reason, confusable_marks(&label, brand.label)));
        }
    }
    for brand in BRANDS {
        if label == brand.label {
            continue;
        }
        if brand.typo && label.is_ascii() && label.len() >= 6 && brand.label.len() >= 7 && one_edit(&label, brand.label) {
            return Some(found(brand, Reason::Typo, diff_marks(&label, brand.label)));
        }
        if brand.token && embeds(&skel, brand.label) {
            return Some(found(brand, Reason::Embedded, Vec::new()));
        }
    }
    // Domaine d'une marque glissé dans les sous-domaines.
    if !sub_ascii.is_empty() {
        let dotted = format!(".{sub_ascii}.");
        for brand in BRANDS {
            if brand.domains.iter().any(|d| d.contains('.') && dotted.contains(&format!(".{d}."))) {
                return Some(Lookalike {
                    ascii_host: ascii.clone(),
                    unicode_host: unicode.clone(),
                    site: site.clone(),
                    brand: Some((brand.name, brand.domains[0])),
                    reason: Reason::Subdomain,
                    marks: Vec::new(),
                });
            }
        }
    }
    // Sans marque : mélange d'alphabets, ou label tout en lettres imitées
    // sous un domaine de premier niveau ASCII.
    let tld_ascii = site.rsplit('.').next().is_some_and(|t| !t.starts_with("xn--"));
    for (i, l) in unicode.split('.').enumerate() {
        let start: usize = unicode.split('.').take(i).map(|x| x.chars().count() + 1).sum();
        let set: HashSet<Script> = l.chars().filter_map(script_of).collect();
        let reason = if !allowed_combo(&set) {
            Reason::MixedScript
        } else if tld_ascii && whole_script_confusable(l) {
            Reason::WholeScript
        } else {
            continue;
        };
        let marks = l.chars().enumerate().filter(|(_, c)| !c.is_ascii()).map(|(j, _)| start + j).collect();
        return Some(Lookalike {
            ascii_host: ascii.clone(),
            unicode_host: unicode.clone(),
            site: site.clone(),
            brand: None,
            reason,
            marks,
        });
    }
    None
}

/// `brand` présent comme mot entier, séparé par des tirets.
fn embeds(label: &str, brand: &str) -> bool {
    label.split('-').any(|t| t == brand)
        || (brand.contains('-') && (label.starts_with(&format!("{brand}-")) || label.ends_with(&format!("-{brand}")) || label.contains(&format!("-{brand}-"))))
}

/// Caractères trompeurs d'un label au squelette identique à la marque.
fn confusable_marks(label: &str, brand: &str) -> Vec<usize> {
    let chars: Vec<char> = label.chars().collect();
    let mut marks = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let pair = |a: char, z: char, whole: &str| c == a && chars.get(i + 1) == Some(&z) && !brand.contains(whole);
        if pair('r', 'n', "rn") || pair('v', 'v', "vv") {
            marks.extend([i, i + 1]);
            i += 2;
            continue;
        }
        if !c.is_ascii() || matches!(c, '0' | '1') {
            marks.push(i);
        }
        i += 1;
    }
    marks
}

/// Zone qui diffère entre deux noms à une faute près.
fn diff_marks(label: &str, brand: &str) -> Vec<usize> {
    let (a, b): (Vec<char>, Vec<char>) = (label.chars().collect(), brand.chars().collect());
    let p = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let s = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
    let end = a.len().saturating_sub(s).max(p + 1).min(a.len());
    (p.min(a.len().saturating_sub(1))..end).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_clean_is_safe() {
        let a = analyze("example.com");
        assert_eq!(a.risk, Risk::Safe);
        assert!(!a.has_punycode);
        assert!(!a.mixed_script);
    }

    #[test]
    fn localhost_and_ip_are_safe() {
        assert_eq!(analyze("localhost").risk, Risk::Safe);
        assert_eq!(analyze("127.0.0.1").risk, Risk::Safe);
    }

    #[test]
    fn punycode_ascii_is_decoded_then_judged() {
        // WebKit livre les hosts en punycode : on juge la forme Unicode.
        // bücher.de (IDN légitime) → Suspicious, plus jamais Safe par défaut.
        let a = analyze("xn--bcher-kva.de");
        assert_eq!(a.risk, Risk::Suspicious);
        assert_eq!(a.unicode_host, "bücher.de");
    }

    #[test]
    fn punycode_homograph_is_dangerous() {
        // pаypal.com (а cyrillique) arrive en xn--… : doit être Dangerous.
        let ascii = idna::domain_to_ascii("pаypal.com").unwrap();
        assert!(ascii.starts_with("xn--"));
        assert_eq!(analyze(&ascii).risk, Risk::Dangerous);
        assert_eq!(analyze_url(&format!("https://u:p@{ascii}/login")).unwrap().risk, Risk::Dangerous);
    }

    #[test]
    fn legitimate_idn_is_suspicious_not_dangerous() {
        // bücher.de est légitime → Suspicious (à afficher en clair), pas Dangerous.
        let a = analyze("bücher.de");
        assert_eq!(a.risk, Risk::Suspicious);
        assert!(a.has_punycode);
        assert!(!a.mixed_script);
        assert!(a.ascii_host.starts_with("xn--"));
    }

    #[test]
    fn cyrillic_paypal_is_dangerous() {
        // Le 'а' (U+0430) est cyrillique. Imitation classique de paypal.com.
        let a = analyze("pаypal.com");
        assert_eq!(a.risk, Risk::Dangerous);
        assert!(a.mixed_script);
    }

    #[test]
    fn full_cyrillic_apple_is_dangerous() {
        // аррӏе.com — tous cyrilliques, pas mixed, mais ressemble à apple.
        let a = analyze("аррӏе.com");
        assert_eq!(a.risk, Risk::Dangerous); // détecté par lookalike
    }

    #[test]
    fn real_apple_is_safe() {
        assert_eq!(analyze("apple.com").risk, Risk::Safe);
    }

    #[test]
    fn subdomain_doesnt_trigger() {
        // sub.example.com doit être Safe même si example est dans un nom connu.
        assert_eq!(analyze("sub.notgoogle.com").risk, Risk::Safe);
    }

    #[test]
    fn empty_and_weird_dont_panic() {
        for s in ["", ".", "..", "  ", "a..b", "..com", "日本.jp", "xn--", "xn--.com", "-.-", "a.b.c.d.e.f.g.h"] {
            let _ = analyze(s);
            let _ = lookalike(s);
        }
    }

    #[test]
    fn analyze_url_skips_internal_schemes() {
        assert!(analyze_url("nyx://newtab").is_none());
        assert!(analyze_url("file:///etc/passwd").is_none());
        assert!(analyze_url("data:text/html,x").is_none());
        assert!(analyze_url("").is_none());
        assert!(lookalike_url("nyx://newtab").is_none());
    }

    #[test]
    fn analyze_url_handles_real_urls() {
        let a = analyze_url("https://www.example.com/path?q=1").unwrap();
        assert_eq!(a.risk, Risk::Safe);
        assert_eq!(a.ascii_host, "example.com");

        let a = analyze_url("http://pаypal.com/login").unwrap();
        assert_eq!(a.risk, Risk::Dangerous);
    }

    #[test]
    fn stress_many_hosts() {
        let samples = [
            "example.com", "pаypal.com", "google.com", "xn--bcher-kva.de",
            "127.0.0.1", "localhost", "sub.domain.co.uk", "аррӏе.com",
            "日本.jp", "bücher.de",
        ];
        for i in 0..2_000 {
            let _ = analyze(samples[i % samples.len()]);
            let _ = lookalike(samples[i % samples.len()]);
        }
    }

    // ─── Sosies ────────────────────────────────────────────────────────

    fn look(host: &str) -> Lookalike {
        lookalike(host).unwrap_or_else(|| panic!("{host} devrait être un sosie"))
    }

    fn marked(l: &Lookalike) -> String {
        l.unicode_host.chars().enumerate().filter(|(i, _)| l.marks.contains(i)).map(|(_, c)| c).collect()
    }

    #[test]
    fn unicode_homographs_show_ascii_and_marks() {
        let l = look("pаypal.com");
        assert_eq!(l.reason, Reason::Homograph);
        assert_eq!(l.brand, Some(("PayPal", "paypal.com")));
        assert!(l.ascii_host.starts_with("xn--"));
        assert_eq!(marked(&l), "а");
        assert_eq!(l.marks, vec![1]);
        // Même chose reçu en punycode (forme livrée par la WebView).
        assert_eq!(lookalike(&l.ascii_host).unwrap().marks, vec![1]);
        let l = look("www.аррӏе.com");
        assert_eq!(l.reason, Reason::Homograph);
        assert_eq!(marked(&l), "аррӏе");
        assert_eq!(l.marks, vec![4, 5, 6, 7, 8], "décalé après « www. »");
        // Lettre accentuée qui imite la marque.
        assert_eq!(look("amazôn.fr").brand.unwrap().0, "Amazon");
        assert_eq!(look("crédit-agricole.fr").reason, Reason::Homograph);
        assert_eq!(look("impôts-gouv.fr").reason, Reason::Embedded);
    }

    #[test]
    fn ascii_lookalikes() {
        let l = look("paypa1.com");
        assert_eq!((l.reason, marked(&l).as_str()), (Reason::Homograph, "1"));
        let l = look("rnicrosoft.com");
        assert_eq!((l.reason, marked(&l).as_str()), (Reason::Homograph, "rn"));
        assert_eq!(look("g00gle.com").brand.unwrap().1, "google.com");
        // Une faute sur un nom long.
        let l = look("faceboook.com");
        assert_eq!(l.reason, Reason::Typo);
        assert_eq!(look("linkedln.com").reason, Reason::Typo);
        assert_eq!(look("netflx.com").reason, Reason::Typo);
        assert_eq!(look("boursorarna.com").reason, Reason::Homograph);
        assert_eq!(look("societegeneral.fr").reason, Reason::Typo);
        assert_eq!(look("leboncion.fr").reason, Reason::Typo, "inversion");
        // Marque collée (cibles d'hameçonnage).
        assert_eq!(look("paypal-securite.com").reason, Reason::Embedded);
        assert_eq!(look("impots-gouv-remboursement.fr").reason, Reason::Embedded);
        assert_eq!(look("ameli-assure.fr").reason, Reason::Embedded);
        assert_eq!(look("mon-caf-aide.fr").reason, Reason::Embedded);
        assert_eq!(look("suivi-colissimo.info").reason, Reason::Embedded);
        assert_eq!(look("service-public-amende.fr").reason, Reason::Embedded);
        // Domaine de la marque dans les sous-domaines.
        let l = look("impots.gouv.fr.verif-compte.com");
        assert_eq!((l.reason, l.site.as_str()), (Reason::Subdomain, "verif-compte.com"));
        assert!(l.explain().contains("verif-compte.com"));
        assert_eq!(look("www.paypal.com.secure.login.example.net").reason, Reason::Subdomain);
    }

    #[test]
    fn scripts_without_brand() {
        let l = look("bаnk-online.com");
        assert_eq!((l.reason, l.brand), (Reason::MixedScript, None));
        assert_eq!(marked(&l), "а");
        assert_eq!(look("сосо.com").reason, Reason::WholeScript);
        assert!(lookalike("сосо.рф").is_none(), "domaine cyrillique sous .рф : normal");
    }

    #[test]
    fn legitimate_names_are_quiet() {
        let legit = [
            // Les vrais sites, leurs sous-domaines, d'autres extensions.
            "paypal.com", "www.paypal.com", "paypal.fr", "google.fr", "mail.google.com", "google.de", "google.com.au",
            "amazon.co.uk", "accounts.google.com", "login.microsoftonline.com", "outlook.live.com", "impots.gouv.fr",
            "www.impots.gouv.fr", "assure.ameli.fr", "caf.fr", "wwwd.caf.fr", "www.labanquepostale.fr",
            "particuliers.societegenerale.fr", "credit-agricole.fr", "www.credit-agricole.fr",
            "mabanque.bnpparibas", "clients.boursobank.com", "www.laposte.fr", "laposte.net", "appleid.apple.com",
            "www.icloud.com", "www.leboncoin.fr", "www.service-public.fr", "franceconnect.gouv.fr",
            // IDN légitimes d'un seul alphabet, mélanges CJK usuels.
            "société.fr", "www.société-générale-immobilier.fr", "bücher.de", "müller.de", "çalışma.com.tr",
            "日本語.jp", "ドメイン名例.jp", "日本語ドメイン.jp", "한국어.kr", "яндекс.рф", "пример.испытание",
            "ελλάδα.gr",
            // Noms proches mais légitimes ou trop courts pour juger.
            "appie.nl", "fortune.com", "googleblog.com", "applebees.com", "amazonaws.com", "microsoft-careers.example",
            "cafe.fr", "cafes.fr", "caffe.it", "amazonia.org", "netflixtechblog.com", "orangina.fr",
            "lcl-immo.fr", "hsbc-group.example", "revolt.com", "spotifycharts.com", "outlook-tips.example",
            "github.com", "example.com", "localhost", "192.168.1.10", "[::1]", "nas.local",
            "news.ycombinator.com", "boursier.com", "bourse.fr", "postes.fr", "chrono24.fr", "finance.com",
            "applied.com", "steamcommunity.com", "spotify.com",
        ];
        for host in legit {
            assert_eq!(lookalike(host), None, "{host}");
        }
        // Squelette inchangé : `société.fr` ne devient jamais Dangerous.
        assert_eq!(analyze("société.fr").risk, Risk::Suspicious);
        assert_eq!(analyze("日本語ドメイン.jp").risk, Risk::Suspicious);
    }

    #[test]
    fn one_edit_rules() {
        assert!(one_edit("netflx", "netflix"));
        assert!(one_edit("netflixx", "netflix"));
        assert!(one_edit("nteflix", "netflix"));
        assert!(one_edit("netflox", "netflix"));
        assert!(!one_edit("netflix", "netflix"));
        assert!(!one_edit("ntelfix", "netflix"));
        assert!(!one_edit("abc", "abcde"));
    }

    #[test]
    fn json_for_ui() {
        let j = look("pаypal.com").to_json();
        let v: serde_json::Value = serde_json::from_str(&j).unwrap();
        assert_eq!(v["reason"], "homograph");
        assert_eq!(v["real"], "paypal.com");
        assert_eq!(v["marks"][0], 1);
        assert!(v["ascii"].as_str().unwrap().starts_with("xn--"));
        assert!(v["why"].as_str().unwrap().contains("PayPal"));
    }
}
