//! Partie Windows : emplacements réels, effets (`Os`), copie temporaire
//! de la désinstallation, mode silencieux, ménage à la sortie, fenêtre.

mod process;
mod registry;
mod shell;
mod window;

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

use crate::args::{self, Args, Mode};
use crate::install::{self, Os};
use crate::payload;
use crate::plan::{self, Options, Places, RegValue};

/// Processus sans console (`cmd.exe` du ménage).
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Le vrai Windows.
pub struct Windows;

impl Os for Windows {
    fn close_nyx(&mut self, exe: &Path) -> Result<(), String> {
        process::close_nyx(exe)
    }
    fn shortcut(&mut self, lnk: &Path, target: &Path, workdir: &Path) -> Result<(), String> {
        shell::shortcut(lnk, target, workdir)
    }
    fn write_key(&mut self, key: &str, values: &[(&'static str, RegValue)]) -> Result<(), String> {
        registry::write_key(key, values)
    }
    fn delete_key(&mut self, key: &str) -> Result<(), String> {
        registry::delete_key(key)
    }
    fn set_value(&mut self, key: &str, name: &str, value: Option<&str>) -> Result<(), String> {
        registry::set_value(key, name, value)
    }
}

fn env_dir(name: &str) -> Option<PathBuf> {
    plan::usable_dir(std::env::var_os(name).map(PathBuf::from))
}

/// Emplacements de cet utilisateur.
pub fn places() -> Option<Places> {
    Some(Places {
        local_appdata: env_dir("LOCALAPPDATA")?,
        appdata: env_dir("APPDATA"),
        desktop: shell::known_folder(&shell::FOLDERID_Desktop),
        programs: shell::known_folder(&shell::FOLDERID_Programs),
    })
}

/// Version de Nyx embarquée (fichier VERSION du dépôt).
pub fn version() -> &'static str {
    crate::VERSION.trim()
}

/// Nyx.exe embarqué, décompressé et vérifié (SHA-256).
pub fn unpack_payload() -> Result<Vec<u8>, String> {
    let embedded = payload::EMBEDDED.ok_or_else(|| payload::MISSING.to_owned())?;
    embedded.unpack().map_err(|e| e.to_string())
}

/// Dossier du profil WebView2 de la fenêtre (temporaire, effacé à la sortie).
fn webview_dir() -> PathBuf {
    std::env::temp_dir().join("Nyx-Setup.WebView2")
}

/// Ménage après la sortie : `cmd.exe` caché attend quelques secondes (fin
/// de ce processus et de WebView2), puis supprime ces fichiers / dossiers.
/// Chemins suspects (guillemets, `%`) ignorés : jamais d'expansion.
fn delete_after_exit(files: &[PathBuf], dirs: &[PathBuf]) {
    let ok = |p: &&PathBuf| {
        let s = p.to_string_lossy();
        !s.is_empty() && !s.contains(['"', '%', '\r', '\n'])
    };
    let mut line = String::from("/d /c ping -n 4 127.0.0.1 >nul");
    for f in files.iter().filter(ok) {
        line.push_str(&format!(" & del /f /q \"{}\"", f.display()));
    }
    for d in dirs.iter().filter(ok) {
        line.push_str(&format!(" & rmdir /s /q \"{}\"", d.display()));
    }
    let Some(root) = std::env::var_os("SystemRoot") else { return };
    let cmd = PathBuf::from(root).join("System32").join("cmd.exe");
    let _ = std::process::Command::new(cmd)
        .raw_arg(line)
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Ménage de fin de cette instance (profil WebView2, copie temporaire).
pub fn cleanup_on_exit(args: &Args, with_window: bool) {
    let mut files = Vec::new();
    if args.temp_copy {
        if let Ok(me) = std::env::current_exe() {
            files.push(me);
        }
    }
    let dirs = if with_window { vec![webview_dir()] } else { Vec::new() };
    if !files.is_empty() || !dirs.is_empty() {
        delete_after_exit(&files, &dirs);
    }
}

/// Désinstallation lancée depuis le dossier d'installation : l'installateur
/// se copie dans %TEMP% et relance la copie, qui peut alors tout supprimer.
/// `Ok(true)` : relancé, cette instance s'arrête.
fn relaunch_from_temp(args: &Args, places: &Places) -> Result<bool, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let inside = me.parent().is_some_and(|d| crate::fsops::same_file(d, &places.install_dir()));
    if !inside {
        return Ok(false);
    }
    let copy = std::env::temp_dir().join(format!("Nyx-Desinstallation-{}.exe", std::process::id()));
    std::fs::copy(&me, &copy).map_err(|e| format!("Copie temporaire impossible : {e}"))?;
    std::process::Command::new(&copy)
        .args(args::temp_copy_args(args.silent))
        .current_dir(std::env::temp_dir())
        .spawn()
        .map_err(|e| format!("Lancement de la désinstallation impossible : {e}"))?;
    Ok(true)
}

/// Point d'entrée Windows ; code de sortie.
pub fn main() -> i32 {
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            shell::error_box(&e);
            return 2;
        }
    };
    let Some(places) = places() else {
        if !args.silent {
            shell::error_box("Dossier %LOCALAPPDATA% introuvable : installation impossible.");
        }
        return 1;
    };
    // Sinon (pas dans le dossier d'installation, ou copie impossible) :
    // désinstallation sur place, seul Nyx-Setup.exe restera.
    if args.mode == Mode::Uninstall && !args.temp_copy && relaunch_from_temp(&args, &places) == Ok(true) {
        return 0;
    }
    if args.silent {
        let code = silent(&args, &places);
        cleanup_on_exit(&args, false);
        return code;
    }
    match window::run(args, places.clone()) {
        Ok(()) => 0,
        Err(e) => {
            // Fenêtre impossible (runtime WebView2 absent…) : à l'installation,
            // proposer les options par défaut, sans fenêtre.
            let code = if args.mode == Mode::Install
                && shell::ask(&format!(
                    "La fenêtre de l'installateur ne peut pas s'ouvrir ({e}).\n\n\
                     Installer Nyx quand même, avec les options par défaut ?"
                )) {
                match silent(&args, &places) {
                    0 => {
                        shell::info_box("Nyx est installé. Il est dans le menu Démarrer et sur le Bureau.");
                        0
                    }
                    c => c,
                }
            } else {
                shell::error_box(&format!("La fenêtre de l'installateur ne peut pas s'ouvrir : {e}"));
                1
            };
            cleanup_on_exit(&args, true);
            code
        }
    }
}

/// Mode silencieux : installation avec les options par défaut, ou
/// désinstallation qui garde les données. Aucune fenêtre.
fn silent(args: &Args, places: &Places) -> i32 {
    let mut os = Windows;
    let result = match args.mode {
        Mode::Install => {
            let me = std::env::current_exe().ok();
            install::install(
                places,
                &Options::default(),
                version(),
                &mut unpack_payload,
                me.as_deref(),
                &mut os,
                &mut |_, _| {},
            )
        }
        Mode::Uninstall => install::uninstall(places, true, &mut os, &mut |_, _| {}),
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            // Silencieux : seul le code de sortie parle, sauf repli fenêtré.
            if !args.silent {
                shell::error_box(&e);
            }
            1
        }
    }
}

/// Lance Nyx installé (« Ouvrir Nyx »).
pub fn launch_nyx(places: &Places) -> Result<(), String> {
    std::process::Command::new(places.exe())
        .current_dir(places.install_dir())
        .spawn()
        .map(drop)
        .map_err(|e| format!("Nyx n'a pas pu s'ouvrir : {e}"))
}
