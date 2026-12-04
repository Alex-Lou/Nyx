//! Listes de filtrage téléchargées — catalogue, niveaux et règles de
//! téléchargement, purs (le transport HTTPS est injecté). SOURCE UNIQUE des
//! deux coquilles : Windows (`nyx-win`, module `lists`) le lit directement,
//! Android le reçoit en JSON par JNI (`NyxCore.guardListCatalog`, cf.
//! [`catalog_json`]) — mêmes listes, mêmes adresses, mêmes bornes.
//!
//! Niveaux : Standard (pubs, traqueurs, popups, malveillance, hameçonnage)
//! et Strict (+ désagréments : bandeaux de cookies, fenêtres d'inscription,
//! widgets sociaux).
//!
//! Règles : HTTPS uniquement, 6 Mio par fichier, 12 Mio avec ses
//! `!#include` (même dossier, 24 au plus), page d'erreur HTML refusée.
//! Listes de malveillance et d'hameçonnage : rafraîchies chaque jour ;
//! les autres : chaque semaine. Licences : `docs/adblock.md`.

use crate::adfilter::ListKind;

/// Taille max d'un fichier téléchargé.
pub const MAX_LIST_BYTES: usize = 6 * 1024 * 1024;
/// Taille max d'une liste avec ses inclusions.
pub const MAX_TOTAL_BYTES: usize = 12 * 1024 * 1024;
/// Inclusions `!#include` résolues au plus.
pub const MAX_INCLUDES: usize = 24;
/// Rafraîchissement des listes de sécurité (malveillance, hameçonnage).
pub const DAY_SECS: u64 = 24 * 3600;
/// Rafraîchissement des autres listes.
pub const WEEK_SECS: u64 = 7 * DAY_SECS;

/// Niveau de protection choisi dans les Réglages (préférence locale,
/// jamais synchronisée).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Standard,
    /// Standard + listes de désagréments.
    Strict,
}

impl Level {
    /// `standard` / `strict` (valeur des préférences Android et Windows).
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "standard" => Some(Self::Standard),
            "strict" => Some(Self::Strict),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Strict => "strict",
        }
    }
}

/// Une liste téléchargeable : miroirs essayés dans l'ordre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListDef {
    pub id: &'static str,
    pub urls: &'static [&'static str],
    pub kind: ListKind,
    /// Seulement au niveau Strict (désagréments).
    pub strict: bool,
}

impl ListDef {
    /// Liste de sécurité (malveillance / hameçonnage) : chaque jour.
    pub fn period_secs(&self) -> u64 {
        if self.kind == ListKind::Ads { WEEK_SECS } else { DAY_SECS }
    }

    /// Liste de sécurité (malveillance, hameçonnage) ?
    pub fn security(&self) -> bool {
        self.kind != ListKind::Ads
    }
}

const fn ads(id: &'static str, urls: &'static [&'static str]) -> ListDef {
    ListDef { id, urls, kind: ListKind::Ads, strict: false }
}

const fn strict(id: &'static str, urls: &'static [&'static str]) -> ListDef {
    ListDef { id, urls, kind: ListKind::Ads, strict: true }
}

/// uBlock Origin « Badware risks » (GPLv3).
pub const UBO_BADWARE: ListDef = ListDef {
    id: "ubo-badware",
    urls: &[
        "https://ublockorigin.github.io/uAssets/filters/badware.txt",
        "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/badware.txt",
    ],
    kind: ListKind::Malware,
    strict: false,
};

/// URLhaus (abuse.ch, CC0) mis en forme par malware-filter (MIT / CC0).
pub const URLHAUS: ListDef = ListDef {
    id: "urlhaus",
    urls: &[
        "https://malware-filter.gitlab.io/urlhaus-filter/urlhaus-filter-online.txt",
        "https://malware-filter.gitlab.io/malware-filter/urlhaus-filter-online.txt",
        "https://urlhaus-filter.pages.dev/urlhaus-filter-online.txt",
    ],
    kind: ListKind::Malware,
    strict: false,
};

/// malware-filter « Phishing URL Blocklist » (variante uBlock Origin) :
/// OpenPhish + IPThreat, mise à jour deux fois par jour. Liste CC BY-SA 4.0.
pub const PHISHING: ListDef = ListDef {
    id: "phishing-filter",
    urls: &[
        "https://malware-filter.gitlab.io/malware-filter/phishing-filter.txt",
        "https://malware-filter.gitlab.io/phishing-filter/phishing-filter.txt",
        "https://curbengh.github.io/phishing-filter/phishing-filter.txt",
        "https://malware-filter.pages.dev/phishing-filter.txt",
        "https://phishing-filter.pages.dev/phishing-filter.txt",
    ],
    kind: ListKind::Phishing,
    strict: false,
};

/// Catalogue complet, dans l'ordre de compilation (après EasyList et
/// EasyPrivacy intégrées). Les `id` sont les noms des fichiers gardés par
/// les deux coquilles : ne jamais en renommer un.
pub const CATALOG: &[ListDef] = &[
    // uBlock Origin (GPLv3) : filtres, badware, vie privée, correctifs.
    ads(
        "ubo-filters",
        &[
            "https://ublockorigin.github.io/uAssets/filters/filters.txt",
            "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/filters.txt",
        ],
    ),
    UBO_BADWARE,
    ads(
        "ubo-privacy",
        &[
            "https://ublockorigin.github.io/uAssets/filters/privacy.txt",
            "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/privacy.txt",
        ],
    ),
    ads(
        "ubo-quick-fixes",
        &[
            "https://ublockorigin.github.io/uAssets/filters/quick-fixes.txt",
            "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/quick-fixes.txt",
        ],
    ),
    ads(
        "ubo-unbreak",
        &[
            "https://ublockorigin.github.io/uAssets/filters/unbreak.txt",
            "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/unbreak.txt",
        ],
    ),
    // Peter Lowe (serveurs de pub et de pistage), format Adblock Plus.
    ads("peter-lowe", &["https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext"]),
    URLHAUS,
    PHISHING,
    // AdGuard (GPLv3), variante « syntaxe uBlock Origin » : régies mobiles,
    // et popups / popunders / pages de redirection.
    ads("adguard-mobile", &["https://filters.adtidy.org/extension/ublock/filters/11.txt"]),
    ads("adguard-popups", &["https://filters.adtidy.org/extension/ublock/filters/19.txt"]),
    // Strict : désagréments (Fanboy, uBlock Origin).
    strict(
        "fanboy-annoyance",
        &["https://secure.fanboy.co.nz/fanboy-annoyance.txt", "https://easylist.to/easylist/fanboy-annoyance.txt"],
    ),
    strict(
        "ubo-annoyances-cookies",
        &[
            "https://ublockorigin.github.io/uAssets/filters/annoyances-cookies.txt",
            "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/annoyances-cookies.txt",
        ],
    ),
    strict(
        "ubo-annoyances-others",
        &[
            "https://ublockorigin.github.io/uAssets/filters/annoyances-others.txt",
            "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/annoyances-others.txt",
        ],
    ),
];

/// Listes de sécurité du catalogue (malveillance, hameçonnage).
pub const SECURITY_LISTS: &[ListDef] = &[UBO_BADWARE, URLHAUS, PHISHING];

/// Listes actives au niveau `level`, dans l'ordre du catalogue.
pub fn active(level: Level) -> impl Iterator<Item = &'static ListDef> {
    CATALOG.iter().filter(move |d| !d.strict || level == Level::Strict)
}

/// Catalogue en JSON pour Android (`[{id, urls, kind, strict}]`, `kind` :
/// 0 pubs, 1 malveillance, 2 hameçonnage — cf. `guard_api::list_kind`).
pub fn catalog_json() -> String {
    let lists: Vec<serde_json::Value> = CATALOG
        .iter()
        .map(|d| {
            let kind = match d.kind {
                ListKind::Ads => 0,
                ListKind::Malware => 1,
                ListKind::Phishing => 2,
            };
            serde_json::json!({"id": d.id, "urls": d.urls, "kind": kind, "strict": d.strict})
        })
        .collect();
    serde_json::Value::Array(lists).to_string()
}

/// Une liste de filtres, pas une page d'erreur HTML.
pub fn looks_like_list(text: &str) -> bool {
    let head: String = text.trim_start().chars().take(512).collect::<String>().to_ascii_lowercase();
    !head.is_empty() && !head.starts_with("<!doctype") && !head.starts_with("<html")
}

/// Mise à jour due ? `last` : date (secondes Unix) du dernier
/// téléchargement réussi de cette liste, 0 = jamais.
pub fn due(def: &ListDef, last: u64, now: u64) -> bool {
    last == 0 || now.saturating_sub(last) >= def.period_secs()
}

/// Nom de fichier d'une inclusion `!#include x.txt` (même dossier
/// seulement : lettres, chiffres, `._-`).
fn include_name(line: &str) -> Option<&str> {
    let name = line.trim().strip_prefix("!#include ")?.trim();
    let ok = !name.is_empty()
        && !name.starts_with('.')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    ok.then_some(name)
}

/// Télécharge `def` (miroirs dans l'ordre) avec ses inclusions. `fetch`
/// rend le texte d'une URL HTTPS bornée à `max` octets, ou une erreur.
pub fn download(def: &ListDef, fetch: &mut dyn FnMut(&str, usize) -> Result<String, String>) -> Result<String, String> {
    let mut last = String::from("aucun miroir");
    for url in def.urls {
        if !url.starts_with("https://") {
            continue;
        }
        match fetch(url, MAX_LIST_BYTES) {
            Ok(text) if looks_like_list(&text) => return resolve_includes(url, &text, fetch),
            Ok(_) => last = "contenu inattendu".into(),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Remplace chaque `!#include` (un niveau, même dossier) par son contenu.
pub fn resolve_includes(
    base_url: &str,
    text: &str,
    fetch: &mut dyn FnMut(&str, usize) -> Result<String, String>,
) -> Result<String, String> {
    if !text.contains("!#include ") {
        return Ok(text.to_owned());
    }
    let base = &base_url[..base_url.rfind('/').map_or(base_url.len(), |i| i + 1)];
    let mut out = String::with_capacity(text.len() * 2);
    let mut includes = 0;
    for line in text.lines() {
        if let Some(name) = include_name(line) {
            if includes < MAX_INCLUDES && out.len() < MAX_TOTAL_BYTES {
                includes += 1;
                if let Ok(sub) = fetch(&format!("{base}{name}"), MAX_LIST_BYTES) {
                    if looks_like_list(&sub) {
                        out.push_str(&sub);
                        out.push('\n');
                    }
                }
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    if out.len() > MAX_TOTAL_BYTES {
        return Err("liste trop grande".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_https_and_typed() {
        for d in SECURITY_LISTS {
            assert!(d.urls.iter().all(|u| u.starts_with("https://")), "{}", d.id);
            assert_ne!(d.kind, ListKind::Ads);
            assert_eq!(d.period_secs(), DAY_SECS);
        }
        assert_eq!(PHISHING.kind, ListKind::Phishing);
        assert!(PHISHING.urls[0].ends_with("/phishing-filter.txt"));
    }

    #[test]
    fn catalog_matches_both_shells() {
        // Même ensemble qu'Android avant le passage au catalogue partagé.
        let ids: Vec<&str> = CATALOG.iter().map(|d| d.id).collect();
        assert_eq!(
            ids,
            [
                "ubo-filters",
                "ubo-badware",
                "ubo-privacy",
                "ubo-quick-fixes",
                "ubo-unbreak",
                "peter-lowe",
                "urlhaus",
                "phishing-filter",
                "adguard-mobile",
                "adguard-popups",
                "fanboy-annoyance",
                "ubo-annoyances-cookies",
                "ubo-annoyances-others",
            ]
        );
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), ids.len(), "identifiants uniques");
        for d in CATALOG {
            assert!(!d.urls.is_empty() && d.urls.iter().all(|u| u.starts_with("https://")), "{}", d.id);
            assert!(!(d.strict && d.security()), "{} : la sécurité ne dépend pas du niveau", d.id);
            assert!(d.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'), "{}", d.id);
        }
        for d in SECURITY_LISTS {
            assert!(CATALOG.contains(d) && d.security());
        }
        assert_eq!(CATALOG.iter().filter(|d| d.security()).count(), SECURITY_LISTS.len());
        assert_eq!(active(Level::Standard).count(), 10);
        assert_eq!(active(Level::Strict).count(), CATALOG.len());
        assert!(active(Level::Standard).all(|d| !d.strict));
        assert_eq!(Level::parse(" strict "), Some(Level::Strict));
        assert_eq!(Level::parse("standard").map(Level::as_str), Some("standard"));
        assert_eq!(Level::parse("max"), None);
        assert_eq!(Level::default(), Level::Standard);
    }

    #[test]
    fn catalog_json_for_android() {
        let v: serde_json::Value = serde_json::from_str(&catalog_json()).unwrap();
        let a = v.as_array().unwrap();
        assert_eq!(a.len(), CATALOG.len());
        assert_eq!((a[0]["id"].as_str(), a[0]["kind"].as_i64(), a[0]["strict"].as_bool()), (Some("ubo-filters"), Some(0), Some(false)));
        assert_eq!(a[1]["kind"], 1);
        assert_eq!((a[7]["id"].as_str(), a[7]["kind"].as_i64()), (Some("phishing-filter"), Some(2)));
        assert_eq!(a[7]["urls"].as_array().map(Vec::len), Some(5));
        assert_eq!(a[12]["strict"], true);
        assert_eq!(a[5]["urls"][0], "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext");
    }

    #[test]
    fn due_rules() {
        assert!(due(&PHISHING, 0, 1000));
        assert!(!due(&PHISHING, 1000, 1000 + DAY_SECS - 1));
        assert!(due(&PHISHING, 1000, 1000 + DAY_SECS));
        let ads = ListDef { id: "x", urls: &[], kind: ListKind::Ads, strict: false };
        assert!(!due(&ads, 1000, 1000 + DAY_SECS * 3));
        // Horloge reculée : pas de panique, pas de mise à jour en boucle.
        assert!(!due(&PHISHING, 5000, 10));
    }

    #[test]
    fn rejects_html_and_falls_back_to_mirrors() {
        let mut calls = Vec::new();
        let mut fetch = |u: &str, _: usize| -> Result<String, String> {
            calls.push(u.to_owned());
            match calls.len() {
                1 => Err("HTTP 503".into()),
                2 => Ok("<!DOCTYPE html><p>erreur".into()),
                _ => Ok("! Title: x\n||phish.example^\n".into()),
            }
        };
        let text = download(&PHISHING, &mut fetch).unwrap();
        assert!(text.contains("||phish.example^"));
        assert_eq!(calls.len(), 3);
        let mut fail = |_: &str, _: usize| -> Result<String, String> { Err("hors ligne".into()) };
        assert_eq!(download(&URLHAUS, &mut fail), Err("hors ligne".into()));
    }

    #[test]
    fn includes_same_folder_only_and_bounded() {
        let mut seen = Vec::new();
        let mut fetch = |u: &str, _: usize| -> Result<String, String> {
            seen.push(u.to_owned());
            Ok(format!("||{}.example^", seen.len()))
        };
        let text = "a\n!#include part-1.txt\n!#include ../evil.txt\n!#include https://x/y\nb\n";
        let out = resolve_includes("https://h.example/filters/main.txt", text, &mut fetch).unwrap();
        assert_eq!(seen, vec!["https://h.example/filters/part-1.txt"]);
        assert!(out.contains("||1.example^") && out.contains("a\n") && out.contains("b\n"));
        // Inclusion refusée : la ligne reste un simple commentaire `!`.
        assert!(!out.contains("||2.example^"));
        let many: String = (0..40).map(|i| format!("!#include p{i}.txt\n")).collect();
        let mut n = 0;
        let mut count = |_: &str, _: usize| -> Result<String, String> {
            n += 1;
            Ok("x".into())
        };
        resolve_includes("https://h.example/f.txt", &many, &mut count).unwrap();
        assert_eq!(n, MAX_INCLUDES);
        assert!(looks_like_list("  ! Title\n") && !looks_like_list("<html>") && !looks_like_list("  "));
    }
}
