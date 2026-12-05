//! Navigateurs proposés à l'import : ceux du catalogue de Nyx
//! (`nyx_core::import::browsers`) dont le dossier de données existe.
//!
//! Copie minimale du catalogue (identifiant, nom, dossier) pour garder
//! l'installateur petit et sans dépendance lourde ; un test (nyx-core en
//! dépendance de développement seulement) vérifie qu'elle reste identique.
//! Rien n'est lu dans ces dossiers : Nyx fera l'import lui-même au premier
//! lancement, avec l'écran existant.

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    /// `%LOCALAPPDATA%`
    Local,
    /// `%APPDATA%`
    Roaming,
}

/// Entrée du catalogue.
#[derive(Debug)]
pub struct Known {
    pub id: &'static str,
    pub name: &'static str,
    pub root: Root,
    /// Dossier des données, relatif, écrit avec `/`.
    pub data: &'static str,
}

const fn k(id: &'static str, name: &'static str, root: Root, data: &'static str) -> Known {
    Known { id, name, root, data }
}

/// Catalogue de Nyx, même ordre.
pub const KNOWN: &[Known] = &[
    k("chrome", "Chrome", Root::Local, "Google/Chrome/User Data"),
    k("chrome-beta", "Chrome Beta", Root::Local, "Google/Chrome Beta/User Data"),
    k("brave", "Brave", Root::Local, "BraveSoftware/Brave-Browser/User Data"),
    k("edge", "Edge", Root::Local, "Microsoft/Edge/User Data"),
    k("opera", "Opera", Root::Roaming, "Opera Software/Opera Stable"),
    k("opera-gx", "Opera GX", Root::Roaming, "Opera Software/Opera GX Stable"),
    k("vivaldi", "Vivaldi", Root::Local, "Vivaldi/User Data"),
    k("firefox", "Firefox", Root::Roaming, "Mozilla/Firefox"),
    k("chromium", "Chromium", Root::Local, "Chromium/User Data"),
    k("librewolf", "LibreWolf", Root::Roaming, "librewolf"),
    k("waterfox", "Waterfox", Root::Roaming, "Waterfox"),
    k("yandex", "Yandex", Root::Local, "Yandex/YandexBrowser/User Data"),
];

/// Identifiant connu du catalogue.
pub fn is_known(id: &str) -> bool {
    KNOWN.iter().any(|b| b.id == id)
}

/// Navigateur proposé à l'écran « Tes options ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Browser {
    pub id: &'static str,
    pub name: &'static str,
}

/// Navigateurs présents : dossier de données existant (`exists` injecté).
pub fn present(local: Option<&Path>, roaming: Option<&Path>, exists: impl Fn(&Path) -> bool) -> Vec<Browser> {
    KNOWN
        .iter()
        .filter(|b| {
            let base = match b.root {
                Root::Local => local,
                Root::Roaming => roaming,
            };
            base.map(|base| b.data.split('/').fold(base.to_path_buf(), |p, s| p.join(s)))
                .is_some_and(|dir: PathBuf| exists(&dir))
        })
        .map(|b| Browser { id: b.id, name: b.name })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_core::import::browsers::{self as core, BROWSERS};

    #[test]
    fn meme_catalogue_que_nyx() {
        assert_eq!(KNOWN.len(), BROWSERS.len());
        for (mine, theirs) in KNOWN.iter().zip(BROWSERS) {
            let root = match theirs.data.0 {
                core::Root::Local => Root::Local,
                core::Root::Roaming => Root::Roaming,
                other => panic!("racine inattendue pour {} : {other:?}", theirs.id),
            };
            assert_eq!((mine.id, mine.name, mine.root, mine.data), (theirs.id, theirs.name, root, theirs.data.1));
        }
        assert!(is_known("opera-gx") && !is_known("netscape"));
    }

    #[test]
    fn navigateurs_presents() {
        let (l, r) = (PathBuf::from("L"), PathBuf::from("R"));
        let found = |p: &Path| {
            let s = p.to_string_lossy().replace('\\', "/");
            s == "L/Google/Chrome/User Data" || s == "R/Mozilla/Firefox"
        };
        let ids: Vec<&str> = present(Some(&l), Some(&r), found).iter().map(|b| b.id).collect();
        assert_eq!(ids, ["chrome", "firefox"]);
        assert!(present(Some(&l), Some(&r), |_| false).is_empty());
        assert!(present(None, None, |_| true).is_empty());
        assert_eq!(present(None, Some(&r), |_| true).len(), 5, "seulement les dossiers itinérants");
    }
}
