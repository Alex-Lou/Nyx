//! Navigateurs connus pour l'import (Windows) : où vivent leurs profils, où
//! est leur exécutable, comment exporter leurs mots de passe. Détection pure
//! (racines passées en paramètre, testée sur l'hôte avec de faux dossiers).
//!
//! Seuls les fichiers de favoris et d'historique sont lus ensuite :
//! `Bookmarks` / `History` (famille Chromium), `places.sqlite` (famille
//! Firefox), plus `Preferences` (nom du profil Chromium) et `profiles.ini`.
//! Jamais `Login Data`, `Cookies`, `Local State`, `logins.json`, `key4.db`
//! ni `cookies.sqlite` : les mots de passe passent par un export CSV fait
//! par l'utilisateur (Chrome 127+ les chiffre avec une clé liée à
//! l'application ; les lire serait fragile et déplacé).

use std::path::{Path, PathBuf};

use super::firefox;

/// Moteur : décide des fichiers lus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Chromium,
    Firefox,
}

/// Dossier de base d'un chemin connu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    /// `%LOCALAPPDATA%`
    Local,
    /// `%APPDATA%`
    Roaming,
    /// `%ProgramFiles%`
    ProgramFiles,
    /// `%ProgramFiles(x86)%`
    ProgramFilesX86,
}

/// Racines réelles (variables d'environnement Windows) ; `None` si absente.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roots {
    pub local: Option<PathBuf>,
    pub roaming: Option<PathBuf>,
    pub program_files: Option<PathBuf>,
    pub program_files_x86: Option<PathBuf>,
}

impl Roots {
    pub fn get(&self, root: Root) -> Option<&Path> {
        match root {
            Root::Local => self.local.as_deref(),
            Root::Roaming => self.roaming.as_deref(),
            Root::ProgramFiles => self.program_files.as_deref(),
            Root::ProgramFilesX86 => self.program_files_x86.as_deref(),
        }
    }

    /// `root` + chemin relatif écrit avec `/`.
    pub fn join(&self, root: Root, rel: &str) -> Option<PathBuf> {
        Some(rel.split('/').fold(self.get(root)?.to_path_buf(), |p, seg| p.join(seg)))
    }
}

/// Navigateur connu.
#[derive(Debug, PartialEq, Eq)]
pub struct BrowserKind {
    /// Identifiant stable (`chrome`, `opera-gx`…), échangé avec l'interface.
    pub id: &'static str,
    pub name: &'static str,
    /// Pastille : initiale(s) et couleur (`#rrggbb`).
    pub initial: &'static str,
    pub color: &'static str,
    pub engine: Engine,
    /// Dossier des données (« User Data », dossier Firefox…).
    pub data: (Root, &'static str),
    /// Emplacements possibles de l'exécutable, dans l'ordre.
    pub exes: &'static [(Root, &'static str)],
    /// Page des mots de passe, passée à l'exécutable par « Ouvrir … »
    /// (`None` : pas d'export CSV possible).
    pub passwords_url: Option<&'static str>,
    /// Étapes d'export des mots de passe (français, une par ligne).
    pub steps: &'static [&'static str],
}

const CHROME_STEPS: &[&str] = &[
    "Cliquez sur « Ouvrir Chrome » ci-dessous (ou tapez chrome://password-manager/settings dans Chrome).",
    "Paramètres → « Exporter les mots de passe » → « Télécharger le fichier ». Windows peut demander le code de votre session.",
    "Revenez dans Nyx : « Choisir le fichier CSV », ou déposez le fichier sur cette fenêtre.",
];
const BRAVE_STEPS: &[&str] = &[
    "Cliquez sur « Ouvrir Brave » ci-dessous (ou tapez brave://password-manager/settings dans Brave).",
    "Paramètres → « Exporter les mots de passe » → « Télécharger le fichier ».",
    "Revenez dans Nyx : « Choisir le fichier CSV », ou déposez le fichier sur cette fenêtre.",
];
const EDGE_STEPS: &[&str] = &[
    "Cliquez sur « Ouvrir Edge » ci-dessous (ou tapez edge://settings/passwords dans Edge).",
    "« ⋯ » à côté de « Mots de passe enregistrés » (ou Paramètres du portefeuille) → « Exporter les mots de passe ».",
    "Revenez dans Nyx : « Choisir le fichier CSV », ou déposez le fichier sur cette fenêtre.",
];
const OPERA_STEPS: &[&str] = &[
    "Cliquez sur « Ouvrir » ci-dessous (ou tapez opera://settings/passwords dans Opera).",
    "« ⋮ » à côté de « Mots de passe enregistrés » → « Exporter les mots de passe ».",
    "Revenez dans Nyx : « Choisir le fichier CSV », ou déposez le fichier sur cette fenêtre.",
];
const VIVALDI_STEPS: &[&str] = &[
    "Cliquez sur « Ouvrir Vivaldi » ci-dessous.",
    "Paramètres → Confidentialité et sécurité → Mots de passe → « Exporter les mots de passe ».",
    "Revenez dans Nyx : « Choisir le fichier CSV », ou déposez le fichier sur cette fenêtre.",
];
const FIREFOX_STEPS: &[&str] = &[
    "Cliquez sur « Ouvrir » ci-dessous (ou tapez about:logins dans Firefox).",
    "« ⋯ » en haut à droite → « Exporter les identifiants… » → confirmez.",
    "Revenez dans Nyx : « Choisir le fichier CSV », ou déposez le fichier sur cette fenêtre.",
];
const YANDEX_STEPS: &[&str] = &[
    "Yandex ne propose pas d'export de ses mots de passe en fichier.",
    "Importez-les d'abord dans Chrome ou Firefox, puis exportez-les depuis celui-ci.",
];

/// « Autre gestionnaire » : Safari, Bitwarden, 1Password, KeePass… (CSV).
pub const OTHER_STEPS: &[&str] = &[
    "Exportez vos mots de passe en fichier CSV depuis votre gestionnaire : Safari (Fichier → Exporter → Mots de passe), Mots de passe iCloud, Bitwarden (Outils → Exporter le coffre → .csv), 1Password (Fichier → Exporter → CSV), KeePass ou KeePassXC (Fichier → Exporter → CSV).",
    "Revenez dans Nyx : « Choisir le fichier CSV », ou déposez le fichier sur cette fenêtre. Le format est reconnu tout seul.",
];

/// Catalogue, dans l'ordre d'affichage.
pub const BROWSERS: &[BrowserKind] = &[
    BrowserKind {
        id: "chrome",
        name: "Chrome",
        initial: "C",
        color: "#4285f4",
        engine: Engine::Chromium,
        data: (Root::Local, "Google/Chrome/User Data"),
        exes: &[
            (Root::ProgramFiles, "Google/Chrome/Application/chrome.exe"),
            (Root::ProgramFilesX86, "Google/Chrome/Application/chrome.exe"),
            (Root::Local, "Google/Chrome/Application/chrome.exe"),
        ],
        passwords_url: Some("chrome://password-manager/settings"),
        steps: CHROME_STEPS,
    },
    BrowserKind {
        id: "chrome-beta",
        name: "Chrome Beta",
        initial: "Cβ",
        color: "#1a73e8",
        engine: Engine::Chromium,
        data: (Root::Local, "Google/Chrome Beta/User Data"),
        exes: &[
            (Root::ProgramFiles, "Google/Chrome Beta/Application/chrome.exe"),
            (Root::ProgramFilesX86, "Google/Chrome Beta/Application/chrome.exe"),
            (Root::Local, "Google/Chrome Beta/Application/chrome.exe"),
        ],
        passwords_url: Some("chrome://password-manager/settings"),
        steps: CHROME_STEPS,
    },
    BrowserKind {
        id: "brave",
        name: "Brave",
        initial: "B",
        color: "#fb542b",
        engine: Engine::Chromium,
        data: (Root::Local, "BraveSoftware/Brave-Browser/User Data"),
        exes: &[
            (Root::ProgramFiles, "BraveSoftware/Brave-Browser/Application/brave.exe"),
            (Root::ProgramFilesX86, "BraveSoftware/Brave-Browser/Application/brave.exe"),
            (Root::Local, "BraveSoftware/Brave-Browser/Application/brave.exe"),
        ],
        passwords_url: Some("brave://password-manager/settings"),
        steps: BRAVE_STEPS,
    },
    BrowserKind {
        id: "edge",
        name: "Edge",
        initial: "E",
        color: "#0c8484",
        engine: Engine::Chromium,
        data: (Root::Local, "Microsoft/Edge/User Data"),
        exes: &[
            (Root::ProgramFilesX86, "Microsoft/Edge/Application/msedge.exe"),
            (Root::ProgramFiles, "Microsoft/Edge/Application/msedge.exe"),
        ],
        passwords_url: Some("edge://settings/passwords"),
        steps: EDGE_STEPS,
    },
    BrowserKind {
        id: "opera",
        name: "Opera",
        initial: "O",
        color: "#ff1b2d",
        engine: Engine::Chromium,
        data: (Root::Roaming, "Opera Software/Opera Stable"),
        exes: &[
            (Root::Local, "Programs/Opera/launcher.exe"),
            (Root::Local, "Programs/Opera/opera.exe"),
            (Root::ProgramFiles, "Opera/launcher.exe"),
        ],
        passwords_url: Some("opera://settings/passwords"),
        steps: OPERA_STEPS,
    },
    BrowserKind {
        id: "opera-gx",
        name: "Opera GX",
        initial: "GX",
        color: "#fa1e4e",
        engine: Engine::Chromium,
        data: (Root::Roaming, "Opera Software/Opera GX Stable"),
        exes: &[
            (Root::Local, "Programs/Opera GX/launcher.exe"),
            (Root::Local, "Programs/Opera GX/opera.exe"),
            (Root::ProgramFiles, "Opera GX/launcher.exe"),
        ],
        passwords_url: Some("opera://settings/passwords"),
        steps: OPERA_STEPS,
    },
    BrowserKind {
        id: "vivaldi",
        name: "Vivaldi",
        initial: "V",
        color: "#ef3939",
        engine: Engine::Chromium,
        data: (Root::Local, "Vivaldi/User Data"),
        exes: &[(Root::Local, "Vivaldi/Application/vivaldi.exe"), (Root::ProgramFiles, "Vivaldi/Application/vivaldi.exe")],
        passwords_url: Some("vivaldi://settings/privacy"),
        steps: VIVALDI_STEPS,
    },
    BrowserKind {
        id: "firefox",
        name: "Firefox",
        initial: "F",
        color: "#ff7139",
        engine: Engine::Firefox,
        data: (Root::Roaming, "Mozilla/Firefox"),
        exes: &[
            (Root::ProgramFiles, "Mozilla Firefox/firefox.exe"),
            (Root::ProgramFilesX86, "Mozilla Firefox/firefox.exe"),
            (Root::Local, "Mozilla Firefox/firefox.exe"),
        ],
        passwords_url: Some("about:logins"),
        steps: FIREFOX_STEPS,
    },
    BrowserKind {
        id: "chromium",
        name: "Chromium",
        initial: "Ch",
        color: "#5f8fd6",
        engine: Engine::Chromium,
        data: (Root::Local, "Chromium/User Data"),
        exes: &[(Root::Local, "Chromium/Application/chrome.exe")],
        passwords_url: Some("chrome://password-manager/settings"),
        steps: CHROME_STEPS,
    },
    BrowserKind {
        id: "librewolf",
        name: "LibreWolf",
        initial: "LW",
        color: "#00acff",
        engine: Engine::Firefox,
        data: (Root::Roaming, "librewolf"),
        exes: &[(Root::ProgramFiles, "LibreWolf/librewolf.exe")],
        passwords_url: Some("about:logins"),
        steps: FIREFOX_STEPS,
    },
    BrowserKind {
        id: "waterfox",
        name: "Waterfox",
        initial: "W",
        color: "#1a73a8",
        engine: Engine::Firefox,
        data: (Root::Roaming, "Waterfox"),
        exes: &[(Root::ProgramFiles, "Waterfox/waterfox.exe")],
        passwords_url: Some("about:logins"),
        steps: FIREFOX_STEPS,
    },
    BrowserKind {
        id: "yandex",
        name: "Yandex",
        initial: "Y",
        color: "#fc3f1d",
        engine: Engine::Chromium,
        data: (Root::Local, "Yandex/YandexBrowser/User Data"),
        exes: &[(Root::Local, "Yandex/YandexBrowser/Application/browser.exe")],
        passwords_url: None,
        steps: YANDEX_STEPS,
    },
];

/// Navigateur du catalogue par identifiant.
pub fn kind(id: &str) -> Option<&'static BrowserKind> {
    BROWSERS.iter().find(|b| b.id == id)
}

/// Profil détecté d'un navigateur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// Libellé affiché (« Profil principal », « Travail »…).
    pub label: String,
    pub dir: PathBuf,
    /// Fichier des favoris (`Bookmarks` ou `places.sqlite`), s'il existe.
    pub bookmarks: Option<PathBuf>,
    /// Base d'historique (`History` ou `places.sqlite`), si elle existe.
    pub history: Option<PathBuf>,
}

/// Navigateur installé (exécutable trouvé) ou ayant au moins un profil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    pub kind: &'static BrowserKind,
    pub profiles: Vec<Profile>,
    pub exe: Option<PathBuf>,
}

/// Détecte les navigateurs du catalogue sous `roots`.
pub fn detect(roots: &Roots) -> Vec<Detected> {
    BROWSERS
        .iter()
        .filter_map(|kind| {
            let profiles = roots.join(kind.data.0, kind.data.1).map_or_else(Vec::new, |dir| match kind.engine {
                Engine::Chromium => chromium_profiles(&dir),
                Engine::Firefox => firefox_profiles(&dir),
            });
            let exe = kind.exes.iter().filter_map(|(r, rel)| roots.join(*r, rel)).find(|p| p.is_file());
            (!profiles.is_empty() || exe.is_some()).then_some(Detected { kind, profiles, exe })
        })
        .collect()
}

/// Taille maximale de `Preferences` lue pour le nom du profil.
const MAX_PREFERENCES_BYTES: u64 = 8 * 1024 * 1024;

/// Nom choisi par l'utilisateur (`profile.name` de `Preferences`).
fn chromium_profile_name(dir: &Path) -> Option<String> {
    let path = dir.join("Preferences");
    if std::fs::metadata(&path).ok()?.len() > MAX_PREFERENCES_BYTES {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let name = v.pointer("/profile/name")?.as_str()?.trim();
    (!name.is_empty()).then(|| name.chars().take(80).collect())
}

/// Profils Chromium : `Default`, `Profile N`… (sous-dossiers ayant
/// `Bookmarks` ou `History`) ; Opera range aussi le profil principal à la
/// racine même du dossier. Profils invité et système ignorés.
pub fn chromium_profiles(user_data: &Path) -> Vec<Profile> {
    let mut dirs = vec![user_data.to_path_buf()];
    if let Ok(rd) = std::fs::read_dir(user_data) {
        let mut subs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        // « Default » d'abord, puis « Profile 2 » avant « Profile 10 ».
        subs.sort_by_key(|p| {
            let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let num = n.strip_prefix("Profile ").and_then(|x| x.parse::<u32>().ok()).unwrap_or(u32::MAX);
            (n != "Default", num, n)
        });
        dirs.extend(subs);
    }
    dirs.into_iter()
        .filter(|d| {
            let n = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            n != "Guest Profile" && n != "System Profile"
        })
        .filter_map(|dir| {
            let bookmarks = Some(dir.join("Bookmarks")).filter(|p| p.is_file());
            let history = Some(dir.join("History")).filter(|p| p.is_file());
            if bookmarks.is_none() && history.is_none() {
                return None;
            }
            let dir_name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let fallback = if dir == user_data || dir_name == "Default" { "Profil principal".to_string() } else { dir_name };
            let label = chromium_profile_name(&dir).unwrap_or(fallback);
            Some(Profile { label, dir, bookmarks, history })
        })
        .collect()
}

/// Profils Firefox (`profiles.ini`), le profil par défaut d'abord.
pub fn firefox_profiles(base: &Path) -> Vec<Profile> {
    let Ok(ini) = std::fs::read_to_string(base.join("profiles.ini")) else { return Vec::new() };
    let mut found = firefox::parse_profiles_ini(&ini, base);
    found.sort_by_key(|p| !p.default);
    found
        .into_iter()
        .filter_map(|p| {
            let places = Some(p.dir.join("places.sqlite")).filter(|f| f.is_file())?;
            let label = if p.default { "Profil principal".to_string() } else { p.name.chars().take(80).collect() };
            Some(Profile { label, dir: p.dir, bookmarks: Some(places.clone()), history: Some(places) })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("nyx_browsers_{}_{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
        fn file(&self, rel: &str, body: &str) {
            let p = rel.split('/').fold(self.0.clone(), |p, s| p.join(s));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn catalog_is_consistent() {
        let mut ids: Vec<&str> = BROWSERS.iter().map(|b| b.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), BROWSERS.len(), "identifiants uniques");
        for b in BROWSERS {
            assert!(!b.steps.is_empty() && b.color.starts_with('#') && b.color.len() == 7, "{}", b.id);
            assert!(b.exes.iter().all(|(_, e)| e.ends_with(".exe")));
        }
        for id in ["chrome", "chrome-beta", "brave", "edge", "opera", "opera-gx", "vivaldi", "firefox", "chromium"] {
            assert!(kind(id).is_some_and(|k| k.passwords_url.is_some()), "{id}");
        }
        assert_eq!(kind("firefox").map(|k| k.engine), Some(Engine::Firefox));
        assert!(kind("../chrome").is_none());
    }

    #[test]
    fn detects_chromium_opera_and_firefox() {
        let t = Tmp::new("detect");
        let roots = Roots {
            local: Some(t.0.join("Local")),
            roaming: Some(t.0.join("Roaming")),
            program_files: Some(t.0.join("PF")),
            program_files_x86: None,
        };
        // Chrome : deux profils (un nommé), profil invité ignoré, cache ignoré.
        t.file("Local/Google/Chrome/User Data/Default/Bookmarks", "{}");
        t.file("Local/Google/Chrome/User Data/Default/History", "");
        t.file("Local/Google/Chrome/User Data/Profile 10/History", "");
        t.file("Local/Google/Chrome/User Data/Profile 2/Bookmarks", "{}");
        t.file("Local/Google/Chrome/User Data/Profile 2/Preferences", r#"{"profile":{"name":"Travail"}}"#);
        t.file("Local/Google/Chrome/User Data/Guest Profile/History", "");
        t.file("Local/Google/Chrome/User Data/ShaderCache/x", "");
        t.file("Local/Google/Chrome/User Data/Local State", "{}");
        t.file("PF/Google/Chrome/Application/chrome.exe", "");
        // Opera : profil à la racine. Opera GX : exécutable seul.
        t.file("Roaming/Opera Software/Opera Stable/Bookmarks", "{}");
        t.file("Local/Programs/Opera GX/opera.exe", "");
        // Firefox : profiles.ini, un profil sans places.sqlite ignoré.
        t.file(
            "Roaming/Mozilla/Firefox/profiles.ini",
            "[Profile0]\nName=default\nIsRelative=1\nPath=Profiles/a.default\n\n\
             [Profile1]\nName=default-release\nIsRelative=1\nPath=Profiles/b.default-release\n\n\
             [Install1]\nDefault=Profiles/b.default-release\n",
        );
        t.file("Roaming/Mozilla/Firefox/Profiles/b.default-release/places.sqlite", "");
        t.file("Roaming/Mozilla/Firefox/Profiles/b.default-release/logins.json", "{}");

        let found = detect(&roots);
        let ids: Vec<&str> = found.iter().map(|d| d.kind.id).collect();
        assert_eq!(ids, ["chrome", "opera", "opera-gx", "firefox"]);

        let chrome = &found[0];
        let labels: Vec<&str> = chrome.profiles.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, ["Profil principal", "Travail", "Profile 10"]);
        assert!(chrome.profiles[0].bookmarks.is_some() && chrome.profiles[0].history.is_some());
        assert!(chrome.profiles[1].history.is_none());
        assert!(chrome.exe.as_ref().is_some_and(|e| e.ends_with("chrome.exe")));

        assert_eq!(found[1].profiles.len(), 1);
        assert_eq!(found[1].profiles[0].label, "Profil principal");
        assert!(found[1].exe.is_none());
        assert!(found[2].profiles.is_empty() && found[2].exe.is_some());

        let ff = &found[3].profiles;
        assert_eq!(ff.len(), 1);
        assert_eq!(ff[0].label, "Profil principal");
        assert_eq!(ff[0].bookmarks, ff[0].history);
        assert!(ff[0].history.as_ref().is_some_and(|p| p.ends_with("places.sqlite")));
    }

    #[test]
    fn nothing_installed() {
        assert!(detect(&Roots::default()).is_empty());
        let roots = Roots { local: Some(PathBuf::from("/nonexistent-nyx")), ..Roots::default() };
        assert!(detect(&roots).is_empty());
    }
}
