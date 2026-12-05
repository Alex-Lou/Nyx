//! Paramètres rangés en catégories (accordéon) et leur recherche,
//! partagés par les coquilles Windows et Android.
//!
//! * [`index`] : catégories, réglages, synonymes (données) ;
//! * [`fold`] : texte replié (accents, casse, ponctuation) ;
//! * [`search`] : réglages et identifiants du coffre qui répondent à une
//!   recherche, en JSON pour les deux coquilles.

pub mod fold;
pub mod index;
pub mod search;

pub use index::{category, entry, Category, Entry, ANDROID, BOTH, CATEGORIES, ENTRIES, WINDOWS};
pub use search::{search, search_json, Hit, Login, LoginHit, Results};

/// Coquille par son nom (`"windows"`, `"android"`), Android par défaut.
pub fn platform(name: &str) -> u8 {
    if name.eq_ignore_ascii_case("windows") {
        WINDOWS
    } else {
        ANDROID
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const WINDOWS_TEMPLATE: &str = include_str!("../../../nyx-win/src/pages/settings.html");
    const WINDOWS_SECTIONS: &[&str] = &[
        include_str!("../../../nyx-win/src/pages/mod.rs"),
        include_str!("../../../nyx-win/src/pages/sections.rs"),
    ];

    #[test]
    fn ids_are_unique_and_well_formed() {
        let cats: BTreeSet<&str> = CATEGORIES.iter().map(|c| c.id).collect();
        assert_eq!(cats.len(), CATEGORIES.len());
        assert_eq!(CATEGORIES[0].id, "maj", "« Mises à jour » en tête");
        let ids: BTreeSet<&str> = ENTRIES.iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), ENTRIES.len());
        for e in ENTRIES {
            assert!(cats.contains(e.category), "{} : catégorie inconnue", e.id);
            assert!(e.id.starts_with(&format!("{}.", e.category)), "{} : préfixe", e.id);
            assert!(e.on & BOTH != 0, "{} : aucune coquille", e.id);
            assert!(e.id.bytes().all(|b| b.is_ascii_lowercase() || b == b'.'), "{}", e.id);
        }
        for c in CATEGORIES {
            assert!(ENTRIES.iter().any(|e| e.category == c.id), "{} : catégorie vide", c.id);
            assert!(c.icon.starts_with('M') && !c.icon.contains('"'), "{} : tracé", c.id);
        }
        for (word, alts) in index::SYNONYMS {
            assert_eq!(fold::fold(word), *word, "synonyme non replié : {word}");
            for a in *alts {
                assert_eq!(fold::fold(a), *a, "expression non repliée : {a}");
            }
        }
    }

    /// Chaque réglage Windows est relié à un élément (`data-s`).
    #[test]
    fn windows_links_every_entry() {
        let all: String = std::iter::once(WINDOWS_TEMPLATE).chain(WINDOWS_SECTIONS.iter().copied()).collect();
        for e in ENTRIES.iter().filter(|e| e.on & WINDOWS != 0) {
            assert!(all.contains(e.id), "Windows : {} non relié", e.id);
        }
    }

    #[test]
    fn platform_names() {
        assert_eq!(platform("windows"), WINDOWS);
        assert_eq!(platform("Android"), ANDROID);
        assert_eq!(platform(""), ANDROID);
    }
}
