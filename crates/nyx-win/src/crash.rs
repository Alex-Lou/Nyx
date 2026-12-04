//! Journal de plantage — `%LOCALAPPDATA%\Nyx\crash.log`.
//!
//! Un plantage de Nyx sur PC ne laissait aucune trace : la fenêtre
//! disparaissait. Désormais :
//! • panique Rust → message, fichier, ligne, pile d'appels et version
//!   ajoutés au journal (crochet installé au tout début de `main`) ;
//! • plantage natif (exception non gérée, côté COM / WebView2) → code
//!   d'exception et adresse (filtre installé par `webview2`) ;
//! • au lancement suivant, le dernier rapport non lu est montré une fois
//!   (puis renommé en `crash.log.lu`) pour pouvoir le transmettre.
//!
//! Rien ne quitte l'ordinateur : aucun envoi réseau, jamais. Le journal
//! ne contient ni adresse visitée ni donnée du coffre — seulement l'endroit
//! du code qui a lâché. Taille bornée ([`MAX_LOG`]).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Taille maximale du journal (au-delà, il est recommencé).
pub const MAX_LOG: u64 = 256 * 1024;

/// Chemin du journal (`None` sans `%LOCALAPPDATA%`).
pub fn log_path(localappdata: Option<&str>) -> Option<PathBuf> {
    let base = localappdata.filter(|d| !d.trim().is_empty())?;
    Some(Path::new(base).join("Nyx").join("crash.log"))
}

/// Rapport d'une panique (texte du journal).
pub fn panic_report(version: &str, when_unix: u64, thread: &str, message: &str, location: &str, backtrace: &str) -> String {
    let mut out = String::with_capacity(512 + backtrace.len());
    out.push_str("=== Nyx a planté (panique) ===\n");
    out.push_str(&format!("version : {version}\nhorodatage (unix) : {when_unix}\nfil : {thread}\n"));
    out.push_str(&format!("message : {}\nemplacement : {location}\n", sanitize(message)));
    out.push_str("pile :\n");
    out.push_str(backtrace);
    out.push_str("\n\n");
    out
}

/// Rapport d'une exception native non gérée.
pub fn native_report(version: &str, when_unix: u64, code: u32, address: usize) -> String {
    format!(
        "=== Nyx a planté (exception native) ===\nversion : {version}\nhorodatage (unix) : {when_unix}\ncode : 0x{code:08X} ({})\nadresse : 0x{address:X}\n\n",
        code_name(code)
    )
}

/// Nom lisible des codes d'exception courants.
pub fn code_name(code: u32) -> &'static str {
    match code {
        0xC000_0005 => "violation d'accès",
        0xC000_0409 => "dépassement de pile protégée / arrêt rapide",
        0xC000_00FD => "débordement de pile",
        0xC000_001D => "instruction illégale",
        0x8000_0003 => "point d'arrêt",
        0xC000_0374 => "tas corrompu",
        0xE06D_7363 => "exception C++",
        _ => "inconnu",
    }
}

/// Retire d'un message de panique ce qui ressemble à une adresse web :
/// le journal ne doit jamais révéler les sites visités.
pub fn sanitize(message: &str) -> String {
    message
        .split_whitespace()
        .map(|w| if w.contains("://") { "[adresse masquée]" } else { w })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Ajoute `report` au journal (recommencé au-delà de [`MAX_LOG`]).
pub fn append(path: &Path, report: &str) {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let too_big = fs::metadata(path).map(|m| m.len() > MAX_LOG).unwrap_or(false);
    let file = if too_big {
        OpenOptions::new().create(true).write(true).truncate(true).open(path)
    } else {
        OpenOptions::new().create(true).append(true).open(path)
    };
    if let Ok(mut f) = file {
        let _ = f.write_all(report.as_bytes());
        let _ = f.flush();
    }
}

/// Dernier rapport non lu (fin du journal), puis journal marqué lu.
pub fn take_unread(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let _ = fs::rename(path, path.with_extension("log.lu"));
    let last = text.rfind("=== Nyx a planté").map_or(text.as_str(), |i| &text[i..]);
    let last = last.trim();
    (!last.is_empty()).then(|| last.chars().take(1800).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_under_localappdata() {
        assert_eq!(log_path(Some("C:\\L")).unwrap(), Path::new("C:\\L").join("Nyx").join("crash.log"));
        assert!(log_path(None).is_none());
        assert!(log_path(Some("  ")).is_none());
    }

    #[test]
    fn reports_hide_urls_and_name_codes() {
        let r = panic_report("v1", 5, "main", "boom on https://bank.example/x?token=1", "src/a.rs:1:2", "frames");
        assert!(r.contains("[adresse masquée]") && !r.contains("bank.example"));
        assert!(r.contains("src/a.rs:1:2") && r.contains("frames"));
        assert!(native_report("v1", 5, 0xC000_0005, 0x1234).contains("violation d'accès"));
    }

    #[test]
    fn append_then_take_last_once() {
        let dir = std::env::temp_dir().join(format!("nyx-crash-{}", std::process::id()));
        let p = dir.join("crash.log");
        append(&p, &panic_report("v1", 1, "main", "premier", "a.rs:1:1", ""));
        append(&p, &panic_report("v1", 2, "main", "second", "b.rs:2:2", ""));
        let last = take_unread(&p).unwrap();
        assert!(last.contains("second") && !last.contains("premier"));
        assert!(take_unread(&p).is_none(), "déjà lu");
        let _ = fs::remove_dir_all(dir);
    }
}
