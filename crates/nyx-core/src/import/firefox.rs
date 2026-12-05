//! Données Firefox (et dérivés : LibreWolf, Waterfox) — parseurs purs :
//! `profiles.ini` (liste des profils) et arbre des marque-pages de
//! `places.sqlite` (les lignes brutes sont lues par `vault::foreign`).
//!
//! Seuls `profiles.ini` et `places.sqlite` (marque-pages + historique) sont
//! lus : jamais `logins.json`, `key4.db`, `cookies.sqlite` ni rien d'autre.

use std::path::{Path, PathBuf};

use crate::state::bookmarks::Bookmark;

/// Un profil déclaré dans `profiles.ini`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IniProfile {
    /// Nom donné au profil (`default-release`, « Travail »…).
    pub name: String,
    /// Dossier du profil (relatif résolu contre le dossier de `profiles.ini`).
    pub dir: PathBuf,
    /// Profil par défaut (`Default=1`, ou désigné par une section `[Install…]`).
    pub default: bool,
}

/// Lit `profiles.ini` (`base` : son dossier). Sections `[ProfileN]` :
/// `Name`, `Path`, `IsRelative`, `Default` ; les sections `[Install…]`
/// désignent le profil par défaut des Firefox récents. `Path` utilise `/`.
pub fn parse_profiles_ini(ini: &str, base: &Path) -> Vec<IniProfile> {
    struct Section {
        profile: bool,
        name: String,
        path: String,
        relative: bool,
        default: bool,
    }
    let mut sections: Vec<Section> = Vec::new();
    let mut install_defaults: Vec<String> = Vec::new();
    let mut in_install = false;
    for line in ini.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(head) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            in_install = head.starts_with("Install");
            let profile = head.starts_with("Profile");
            sections.push(Section { profile, name: String::new(), path: String::new(), relative: true, default: false });
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if in_install {
            if k == "Default" {
                install_defaults.push(v.to_string());
            }
            continue;
        }
        let Some(s) = sections.last_mut() else { continue };
        match k {
            "Name" => s.name = v.to_string(),
            "Path" => s.path = v.to_string(),
            "IsRelative" => s.relative = v != "0",
            "Default" => s.default = v == "1",
            _ => {}
        }
    }
    sections
        .into_iter()
        .filter(|s| s.profile && !s.path.is_empty())
        .map(|s| {
            let default = s.default || install_defaults.contains(&s.path);
            let dir = if s.relative {
                s.path.split(['/', '\\']).filter(|p| !p.is_empty()).fold(base.to_path_buf(), |d, p| d.join(p))
            } else {
                PathBuf::from(&s.path)
            };
            let name = if s.name.is_empty() { s.path.clone() } else { s.name };
            IniProfile { name, dir, default }
        })
        .collect()
}

/// Ligne brute de `moz_bookmarks` jointe à `moz_places`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacesItem {
    pub id: i64,
    pub parent: i64,
    /// 1 = marque-page, 2 = dossier, 3 = séparateur.
    pub kind: i64,
    pub position: i64,
    pub title: String,
    pub url: Option<String>,
    pub guid: String,
}

/// Racines de Firefox → dossier Nyx (mêmes noms que l'import Chromium, pour
/// que deux imports se rangent ensemble). `tags________` est ignoré.
const ROOTS: &[(&str, &str)] = &[
    ("toolbar_____", "Barre de favoris"),
    ("menu________", "Menu des favoris"),
    ("unfiled_____", "Autres favoris"),
    ("mobile______", "Favoris sur mobile"),
];

/// Aplatit l'arbre des marque-pages (ordre de Firefox conservé). URLs non
/// navigables (`place:`, `javascript:`…) ignorées ; un dossier dont un
/// ancêtre manque n'est pas rattaché (base incohérente → ignoré).
pub fn bookmarks_from_places(items: &[PlacesItem]) -> Vec<Bookmark> {
    let mut children: std::collections::HashMap<i64, Vec<&PlacesItem>> = std::collections::HashMap::new();
    for it in items {
        children.entry(it.parent).or_default().push(it);
    }
    for list in children.values_mut() {
        list.sort_by_key(|i| (i.position, i.id));
    }
    let mut out = Vec::new();
    for (guid, label) in ROOTS {
        if let Some(root) = items.iter().find(|i| i.guid == *guid) {
            walk(root.id, label, &children, &mut out, 0);
        }
    }
    out
}

fn walk(
    id: i64,
    folder: &str,
    children: &std::collections::HashMap<i64, Vec<&PlacesItem>>,
    out: &mut Vec<Bookmark>,
    depth: usize,
) {
    // Garde-fou contre une base corrompue (cycle parent ↔ enfant).
    if depth > 64 {
        return;
    }
    for child in children.get(&id).map(Vec::as_slice).unwrap_or(&[]) {
        match child.kind {
            1 => {
                let Some(url) = child.url.as_deref() else { continue };
                if crate::url::is_navigable(url) {
                    let title = if child.title.is_empty() { url } else { &child.title };
                    out.push(Bookmark { url: url.to_string(), title: title.to_string(), folder: folder.to_string() });
                }
            }
            2 => {
                let seg = child.title.replace('/', "-");
                let sub = if seg.is_empty() { folder.to_string() } else { format!("{folder}/{seg}") };
                walk(child.id, &sub, children, out, depth + 1);
            }
            _ => {}
        }
    }
}

/// Temps Firefox (µs depuis 1970) → secondes Unix. `None` si 0/invalide.
pub fn firefox_time_to_unix(micros: i64) -> Option<i64> {
    (micros > 0).then_some(micros / 1_000_000).filter(|s| *s > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_ini_relative_absolute_and_install_default() {
        let ini = "\u{feff}[General]\nStartWithLastProfile=1\nVersion=2\n\n\
            [Profile1]\nName=default\nIsRelative=1\nPath=Profiles/abcd.default\nDefault=1\n\n\
            [Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/wxyz.default-release\n\n\
            [Profile2]\nName=Travail\nIsRelative=0\nPath=D:\\Firefox\\travail\n\n\
            [Profile3]\nName=Sans chemin\n\n\
            [Install308046B0AF4A39CB]\nDefault=Profiles/wxyz.default-release\nLocked=1\n";
        let base = Path::new("/r/Mozilla/Firefox");
        let p = parse_profiles_ini(ini, base);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0], IniProfile { name: "default".into(), dir: base.join("Profiles").join("abcd.default"), default: true });
        assert_eq!(p[1].dir, base.join("Profiles").join("wxyz.default-release"));
        assert!(p[1].default, "désigné par [Install…]");
        assert_eq!(p[2].dir, PathBuf::from("D:\\Firefox\\travail"));
        assert!(!p[2].default);
        assert!(parse_profiles_ini("n'importe quoi\n[[", base).is_empty());
        assert!(parse_profiles_ini("", base).is_empty());
    }

    fn item(id: i64, parent: i64, kind: i64, position: i64, title: &str, url: Option<&str>, guid: &str) -> PlacesItem {
        PlacesItem { id, parent, kind, position, title: title.into(), url: url.map(Into::into), guid: guid.into() }
    }

    #[test]
    fn places_tree_flattened_in_order() {
        let items = vec![
            item(1, 0, 2, 0, "", None, "root________"),
            item(2, 1, 2, 0, "menu", None, "menu________"),
            item(3, 1, 2, 1, "toolbar", None, "toolbar_____"),
            item(4, 1, 2, 2, "tags", None, "tags________"),
            item(5, 1, 2, 3, "unfiled", None, "unfiled_____"),
            item(10, 3, 1, 1, "MDN", Some("https://developer.mozilla.org/"), "a"),
            item(11, 3, 1, 0, "", Some("https://www.mozilla.org/"), "b"),
            item(12, 3, 2, 2, "Dev/Outils", None, "c"),
            item(13, 12, 1, 0, "Rust", Some("https://rust-lang.org/"), "d"),
            item(14, 12, 3, 1, "", None, "e"),
            item(15, 3, 1, 3, "Les plus visités", Some("place:sort=8&maxResults=10"), "f"),
            item(16, 4, 2, 0, "étiquette", None, "g"),
            item(17, 16, 1, 0, "tag", Some("https://tag.example/"), "h"),
            item(18, 5, 1, 0, "Plus tard", Some("https://later.example/"), "i"),
            item(19, 2, 1, 0, "Menu", Some("http://menu.example/"), "j"),
            item(20, 999, 1, 0, "orphelin", Some("https://orphan.example/"), "k"),
        ];
        let got: Vec<(String, String, String)> =
            bookmarks_from_places(&items).into_iter().map(|b| (b.folder, b.title, b.url)).collect();
        let want = [
            ("Barre de favoris", "https://www.mozilla.org/", "https://www.mozilla.org/"),
            ("Barre de favoris", "MDN", "https://developer.mozilla.org/"),
            ("Barre de favoris/Dev-Outils", "Rust", "https://rust-lang.org/"),
            ("Menu des favoris", "Menu", "http://menu.example/"),
            ("Autres favoris", "Plus tard", "https://later.example/"),
        ];
        let want: Vec<(String, String, String)> =
            want.iter().map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string())).collect();
        assert_eq!(got, want);
    }

    #[test]
    fn places_cycle_does_not_hang() {
        // La racine a pour parent son propre descendant : profondeur bornée.
        let items = vec![
            item(3, 6, 2, 0, "", None, "toolbar_____"),
            item(4, 5, 2, 0, "a", None, "x"),
            item(5, 4, 2, 0, "b", None, "y"),
            item(6, 3, 2, 0, "c", None, "z"),
            item(7, 6, 1, 0, "ok", Some("https://ok.example/"), "w"),
        ];
        let got = bookmarks_from_places(&items);
        assert!(!got.is_empty() && got.len() <= 64);
        assert!(got.iter().all(|b| b.url == "https://ok.example/"));
        assert!(bookmarks_from_places(&[]).is_empty());
    }

    #[test]
    fn firefox_time() {
        assert_eq!(firefox_time_to_unix(1_700_000_000_123_456), Some(1_700_000_000));
        assert_eq!(firefox_time_to_unix(0), None);
        assert_eq!(firefox_time_to_unix(-1), None);
        assert_eq!(firefox_time_to_unix(999_999), None);
    }
}
