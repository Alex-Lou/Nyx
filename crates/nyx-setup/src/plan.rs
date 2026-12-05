//! Plan d'installation — pur, testé partout : emplacements, options,
//! valeurs du registre à écrire, demande de premier lancement.
//!
//! Tout est par utilisateur, sans droits administrateur :
//! - Nyx : `%LOCALAPPDATA%\Programs\Nyx\Nyx.exe` (même dossier que l'ancien
//!   installateur Inno Setup : les installations existantes sont mises à
//!   niveau) et une copie de l'installateur, `Nyx-Setup.exe`, pour la
//!   désinstallation ;
//! - raccourcis `Nyx.lnk` sur le Bureau et dans le menu Démarrer ;
//! - registre HKCU uniquement : clé de désinstallation `…\Uninstall\Nyx`
//!   (l'ancienne entrée Inno `{AppId}_is1` est retirée : jamais deux
//!   entrées) et, sur demande, la valeur `Nyx` de `…\Run` ;
//! - données de Nyx (`%APPDATA%\Nyx` : coffre ; `%LOCALAPPDATA%\Nyx` :
//!   profil WebView2, réglages locaux, journaux) : jamais touchées à
//!   l'installation (sauf la petite demande de premier lancement),
//!   effacées à la désinstallation seulement si on le demande.

use std::path::{Path, PathBuf};

use crate::setup_request::{self, Request};
use serde::Deserialize;

pub const APP_NAME: &str = "Nyx";
pub const PUBLISHER: &str = "Cybwu";
pub const EXE: &str = "Nyx.exe";
pub const SETUP_EXE: &str = "Nyx-Setup.exe";
pub const SHORTCUT: &str = "Nyx.lnk";
/// Restes d'une mise à jour intégrée interrompue (cf. nyx-win `update`).
pub const LEFTOVERS: &[&str] = &["Nyx.old.exe", "Nyx.new.exe"];
/// Suffixe des fichiers en cours d'écriture (écriture atomique).
pub const TMP_SUFFIX: &str = ".setup-tmp";

/// Clé de désinstallation (HKCU).
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Nyx";
/// Clé de l'ancienne entrée Inno Setup (HKCU, AppId de l'ancien
/// `packaging/windows/nyx.iss` suivi de `_is1`), retirée.
pub const INNO_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F3E1C2A-8B4D-4E5F-9A7B-1C2D3E4F5A6B}_is1";
/// « Ouvrir avec Windows » (HKCU), valeur [`RUN_VALUE`].
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE: &str = "Nyx";

/// Dossiers de base (variables d'environnement et dossiers connus).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    /// `%LOCALAPPDATA%`
    pub local_appdata: PathBuf,
    /// `%APPDATA%` (coffre de Nyx).
    pub appdata: Option<PathBuf>,
    /// Bureau de l'utilisateur.
    pub desktop: Option<PathBuf>,
    /// Menu Démarrer de l'utilisateur (`…\Start Menu\Programs`).
    pub programs: Option<PathBuf>,
}

/// Variable utilisable : non vide et absolue.
pub fn usable_dir(v: Option<PathBuf>) -> Option<PathBuf> {
    v.filter(|p| !p.as_os_str().is_empty() && is_absolute_any(p))
}

/// Absolu sous Windows (`C:\…`, `\\serveur\…`) comme ailleurs.
fn is_absolute_any(p: &Path) -> bool {
    if p.is_absolute() {
        return true;
    }
    let s = p.to_string_lossy();
    let b = s.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')) || s.starts_with(r"\\")
}

impl Places {
    /// `%LOCALAPPDATA%\Programs\Nyx`
    pub fn install_dir(&self) -> PathBuf {
        self.local_appdata.join("Programs").join(APP_NAME)
    }
    pub fn exe(&self) -> PathBuf {
        self.install_dir().join(EXE)
    }
    /// Copie de l'installateur (désinstallation).
    pub fn setup_copy(&self) -> PathBuf {
        self.install_dir().join(SETUP_EXE)
    }
    pub fn desktop_lnk(&self) -> Option<PathBuf> {
        self.desktop.as_ref().map(|d| d.join(SHORTCUT))
    }
    pub fn start_lnk(&self) -> Option<PathBuf> {
        self.programs.as_ref().map(|d| d.join(SHORTCUT))
    }
    /// `%LOCALAPPDATA%\Nyx\premier-lancement.txt` (lu puis supprimé par Nyx).
    pub fn request_file(&self) -> PathBuf {
        self.local_appdata.join(APP_NAME).join(setup_request::FILE_NAME)
    }
    /// Données de Nyx : `%LOCALAPPDATA%\Nyx` et `%APPDATA%\Nyx`.
    pub fn data_dirs(&self) -> Vec<PathBuf> {
        let mut v = vec![self.local_appdata.join(APP_NAME)];
        if let Some(a) = &self.appdata {
            v.push(a.join(APP_NAME));
        }
        v
    }
    /// Nyx déjà installé ici (mise à niveau).
    pub fn upgrade(&self, exists: impl Fn(&Path) -> bool) -> bool {
        exists(&self.exe())
    }
}

/// Choix de l'écran « Tes options » (et du mode silencieux : défauts).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Options {
    pub desktop: bool,
    pub start_menu: bool,
    pub autostart: bool,
    pub auto_update: bool,
    /// Identifiants du catalogue des navigateurs (`chrome`, `edge`…).
    #[serde(default)]
    pub import: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self { desktop: true, start_menu: true, autostart: false, auto_update: true, import: Vec::new() }
    }
}

impl Options {
    /// Demande de premier lancement : seulement ce qui diffère de Nyx par
    /// défaut (mises à jour coupées, import choisi). Vide → pas de fichier.
    /// Identifiants filtrés : seuls ceux du catalogue passent.
    pub fn request(&self) -> Request {
        let mut import: Vec<String> = Vec::new();
        for id in &self.import {
            let known = crate::browsers::is_known(id);
            if known && setup_request::is_browser_id(id) && !import.contains(id) {
                import.push(id.clone());
            }
        }
        import.truncate(setup_request::MAX_BROWSERS);
        Request { auto_update: (!self.auto_update).then_some(false), import }
    }
}

/// Valeur du registre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegValue {
    Sz(String),
    Dword(u32),
}

/// `"C:\…\Nyx.exe"` (guillemets : chemin avec espaces).
pub fn quoted(p: &Path) -> String {
    format!("\"{}\"", p.display())
}

/// Commande de « Ouvrir avec Windows ».
pub fn run_command(places: &Places) -> String {
    quoted(&places.exe())
}

/// `v0.17.1` → `0.17.1`.
pub fn display_version(tag: &str) -> String {
    tag.trim().trim_start_matches(['v', 'V']).to_owned()
}

/// Valeurs de la clé de désinstallation ([`UNINSTALL_KEY`]).
pub fn uninstall_values(places: &Places, version: &str, size_bytes: u64) -> Vec<(&'static str, RegValue)> {
    let dir = places.install_dir();
    let setup = quoted(&places.setup_copy());
    let kb = u32::try_from(size_bytes.div_ceil(1024)).unwrap_or(u32::MAX);
    vec![
        ("DisplayName", RegValue::Sz(APP_NAME.into())),
        ("DisplayVersion", RegValue::Sz(display_version(version))),
        ("Publisher", RegValue::Sz(PUBLISHER.into())),
        ("DisplayIcon", RegValue::Sz(format!("{},0", places.exe().display()))),
        ("InstallLocation", RegValue::Sz(dir.display().to_string())),
        ("UninstallString", RegValue::Sz(format!("{setup} --uninstall"))),
        ("QuietUninstallString", RegValue::Sz(format!("{setup} --uninstall --silent"))),
        ("EstimatedSize", RegValue::Dword(kb)),
        ("NoModify", RegValue::Dword(1)),
        ("NoRepair", RegValue::Dword(1)),
    ]
}

/// Taille installée estimée : Nyx.exe + copie de l'installateur.
pub fn estimated_size(exe: u64, setup: u64) -> u64 {
    exe.saturating_add(setup)
}

/// Fichier laissé par l'ancien désinstalleur Inno (`unins000.exe`,
/// `unins000.dat`, `unins001.msg`…), retiré à la mise à niveau.
pub fn is_inno_leftover(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("unins") else { return false };
    let Some((num, ext)) = rest.split_once('.') else { return false };
    num.len() == 3 && num.bytes().all(|b| b.is_ascii_digit()) && matches!(ext, "exe" | "dat" | "msg")
}

/// Même chemin Windows : `C:\…\Nyx.exe` ≡ `\\?\C:\…\nyx.exe` (casse,
/// préfixe long et `/` ignorés). Sert à reconnaître Nyx parmi les processus.
pub fn same_windows_path(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim_start_matches(r"\\?\").replace('/', "\\");
    norm(a).eq_ignore_ascii_case(&norm(b))
}

/// Dossier de données effaçable : `<racine absolue>\Nyx`, rien d'autre.
pub fn is_data_dir(places: &Places, dir: &Path) -> bool {
    places.data_dirs().iter().any(|d| d == dir)
        && dir.file_name().is_some_and(|n| n == APP_NAME)
        && dir.parent().is_some_and(is_absolute_any)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> Places {
        Places {
            local_appdata: PathBuf::from(r"C:\Users\Lou\AppData\Local"),
            appdata: Some(PathBuf::from(r"C:\Users\Lou\AppData\Roaming")),
            desktop: Some(PathBuf::from(r"C:\Users\Lou\Desktop")),
            programs: Some(PathBuf::from(r"C:\Users\Lou\AppData\Roaming\Microsoft\Windows\Start Menu\Programs")),
        }
    }

    /// Chemins écrits avec `\` sous Windows, `/` ailleurs : on compare les
    /// composants.
    fn parts(p: &Path) -> Vec<String> {
        p.to_string_lossy().split(['\\', '/']).map(str::to_owned).collect()
    }

    #[test]
    fn emplacements() {
        let p = places();
        assert_eq!(parts(&p.exe())[4..], ["Local", "Programs", "Nyx", "Nyx.exe"]);
        assert_eq!(parts(&p.setup_copy()).last().map(String::as_str), Some("Nyx-Setup.exe"));
        assert!(parts(&p.desktop_lnk().expect("bureau")).ends_with(&["Desktop".into(), "Nyx.lnk".into()]));
        assert!(parts(&p.start_lnk().expect("menu")).ends_with(&["Programs".into(), "Nyx.lnk".into()]));
        assert_eq!(parts(&p.request_file())[4..], ["Local", "Nyx", "premier-lancement.txt"]);
        let data: Vec<Vec<String>> = p.data_dirs().iter().map(|d| parts(d)[4..].to_vec()).collect();
        assert_eq!(data, [vec!["Local", "Nyx"], vec!["Roaming", "Nyx"]]);
        let sans = Places { desktop: None, programs: None, appdata: None, ..p.clone() };
        assert_eq!((sans.desktop_lnk(), sans.start_lnk(), sans.data_dirs().len()), (None, None, 1));
        assert!(p.upgrade(|f| f.ends_with("Nyx.exe")) && !p.upgrade(|_| false));
    }

    #[test]
    fn variables_utilisables() {
        assert!(usable_dir(Some(PathBuf::from(r"C:\Users\Lou"))).is_some());
        assert!(usable_dir(Some(PathBuf::from(r"\\serveur\profil"))).is_some());
        // Sous Windows, « /home/lou » n'a pas de lecteur : pas absolu.
        #[cfg(not(windows))]
        assert!(usable_dir(Some(PathBuf::from("/home/lou"))).is_some());
        assert_eq!(usable_dir(Some(PathBuf::from(""))), None);
        assert_eq!(usable_dir(Some(PathBuf::from(r"relatif\dossier"))), None);
        assert_eq!(usable_dir(None), None);
    }

    #[test]
    fn registre_de_desinstallation() {
        let p = places();
        let v = uninstall_values(&p, "v0.17.1\n", 30 * 1024 * 1024 + 1);
        let get = |k: &str| v.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone()).expect(k);
        assert_eq!(get("DisplayName"), RegValue::Sz("Nyx".into()));
        assert_eq!(get("DisplayVersion"), RegValue::Sz("0.17.1".into()));
        assert_eq!(get("Publisher"), RegValue::Sz("Cybwu".into()));
        assert_eq!(get("EstimatedSize"), RegValue::Dword(30 * 1024 + 1));
        assert_eq!((get("NoModify"), get("NoRepair")), (RegValue::Dword(1), RegValue::Dword(1)));
        let RegValue::Sz(un) = get("UninstallString") else { panic!("sz") };
        assert!(un.starts_with('"') && un.ends_with("Nyx-Setup.exe\" --uninstall"), "{un}");
        let RegValue::Sz(quiet) = get("QuietUninstallString") else { panic!("sz") };
        assert!(quiet.ends_with("--uninstall --silent"));
        let RegValue::Sz(icon) = get("DisplayIcon") else { panic!("sz") };
        assert!(icon.ends_with("Nyx.exe,0"));
        let RegValue::Sz(loc) = get("InstallLocation") else { panic!("sz") };
        assert!(loc.ends_with("Nyx") && loc.contains("Programs"));
        assert!(run_command(&p).starts_with('"') && run_command(&p).ends_with("Nyx.exe\""));
        assert_eq!(estimated_size(u64::MAX, 1), u64::MAX);
        assert!(INNO_KEY.ends_with(r"\{6F3E1C2A-8B4D-4E5F-9A7B-1C2D3E4F5A6B}_is1"));
        assert!(UNINSTALL_KEY.starts_with(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\"));
    }

    #[test]
    fn demande_de_premier_lancement() {
        assert!(Options::default().request().is_empty(), "défauts : aucun fichier");
        let o = Options {
            auto_update: false,
            import: vec!["chrome".into(), "netscape".into(), "../x".into(), "chrome".into(), "firefox".into()],
            ..Options::default()
        };
        let r = o.request();
        assert_eq!(r.auto_update, Some(false));
        assert_eq!(r.import, ["chrome", "firefox"]);
        let json = r#"{"desktop":false,"startMenu":true,"autostart":true,"autoUpdate":true,"import":["edge"]}"#;
        let parsed: Options = serde_json::from_str(json).expect("options");
        assert!(!parsed.desktop && parsed.autostart && parsed.import == ["edge"]);
        assert!(serde_json::from_str::<Options>(r#"{"desktop":true}"#).is_err());
        assert!(serde_json::from_str::<Options>(
            r#"{"desktop":true,"startMenu":true,"autostart":true,"autoUpdate":true,"path":"C:\\"}"#
        )
        .is_err());
    }

    #[test]
    fn restes_inno_et_donnees() {
        for ok in ["unins000.exe", "UNINS000.DAT", "unins001.msg"] {
            assert!(is_inno_leftover(ok), "{ok}");
        }
        for no in ["unins.exe", "unins0000.exe", "unins000.txt", "Nyx.exe", "uninsabc.dat", "xunins000.exe"] {
            assert!(!is_inno_leftover(no), "{no}");
        }
        let p = places();
        for d in p.data_dirs() {
            assert!(is_data_dir(&p, &d));
        }
        assert!(!is_data_dir(&p, &p.local_appdata));
        assert!(!is_data_dir(&p, &p.install_dir()));
        assert!(!is_data_dir(&p, Path::new(r"Nyx")));
    }

    #[test]
    fn chemins_windows_equivalents() {
        let exe = r"C:\Users\Lou\AppData\Local\Programs\Nyx\Nyx.exe";
        assert!(same_windows_path(r"\\?\C:\Users\Lou\AppData\Local\Programs\Nyx\nyx.exe", exe));
        assert!(same_windows_path("C:/Users/Lou/AppData/Local/Programs/Nyx/NYX.EXE", exe));
        assert!(!same_windows_path(r"C:\Autre\Nyx.exe", exe));
        assert!(!same_windows_path(r"C:\Users\Lou\AppData\Local\Programs\Nyx\Nyx.exe.bak", exe));
    }
}
