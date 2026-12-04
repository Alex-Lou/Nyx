//! Listes de filtrage téléchargées — catalogue et règles de téléchargement,
//! purs (le transport HTTPS est injecté). Utilisé par Windows (`nyx-win`,
//! module `lists`) ; Android garde le même catalogue côté Kotlin
//! (`NyxGuardAndroid.LISTS`), mêmes adresses, mêmes bornes.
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

/// Une liste téléchargeable : miroirs essayés dans l'ordre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListDef {
    pub id: &'static str,
    pub urls: &'static [&'static str],
    pub kind: ListKind,
}

impl ListDef {
    /// Liste de sécurité (malveillance / hameçonnage) : chaque jour.
    pub fn period_secs(&self) -> u64 {
        if self.kind == ListKind::Ads { WEEK_SECS } else { DAY_SECS }
    }
}

/// uBlock Origin « Badware risks » (GPLv3).
pub const UBO_BADWARE: ListDef = ListDef {
    id: "ubo-badware",
    urls: &[
        "https://ublockorigin.github.io/uAssets/filters/badware.txt",
        "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/badware.txt",
    ],
    kind: ListKind::Malware,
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
};

/// Listes de sécurité téléchargées par Windows (les listes publicitaires
/// restent les listes intégrées EasyList + EasyPrivacy).
pub const SECURITY_LISTS: &[ListDef] = &[UBO_BADWARE, URLHAUS, PHISHING];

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
    fn due_rules() {
        assert!(due(&PHISHING, 0, 1000));
        assert!(!due(&PHISHING, 1000, 1000 + DAY_SECS - 1));
        assert!(due(&PHISHING, 1000, 1000 + DAY_SECS));
        let ads = ListDef { id: "x", urls: &[], kind: ListKind::Ads };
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
