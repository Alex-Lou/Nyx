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

// ── Balises de traçage ────────────────────────────────────────────────
// Les dernières actions de Nyx (évènements traités, appels et rappels du
// moteur web), gardées en mémoire et écrites dans le rapport au moment
// d'un plantage : elles désignent ce qui a déclenché l'arrêt. Jamais
// d'adresse ni de texte saisi : seulement des noms d'étapes.

use std::sync::Mutex;

const CRUMBS: usize = 64;
static TRAIL: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Note une étape (tronquée, sans texte entre guillemets).
pub fn crumb(step: &str) {
    let clean = scrub(step);
    if let Ok(mut t) = TRAIL.try_lock() {
        if t.len() >= CRUMBS {
            t.remove(0);
        }
        t.push(clean);
    }
}

/// Note l'étape décrite par `Debug` sans jamais formater plus de 120
/// caractères (un évènement peut porter de gros tampons).
pub fn crumb_debug(value: &dyn std::fmt::Debug) {
    crumb(&capped_debug(value));
}

/// `Debug` de `value`, coupé à 120 caractères sans formater le reste.
pub fn capped_debug(value: &dyn std::fmt::Debug) -> String {
    struct Capped(String);
    impl std::fmt::Write for Capped {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            let room = 120usize.saturating_sub(self.0.len());
            if room == 0 {
                return Err(std::fmt::Error);
            }
            let cut = s.char_indices().map(|(i, _)| i).take_while(|&i| i < room).last().map_or(0, |i| i + 1);
            self.0.push_str(&s[..cut.min(s.len())]);
            if s.len() > room { Err(std::fmt::Error) } else { Ok(()) }
        }
    }
    let mut out = Capped(String::new());
    let _ = std::fmt::write(&mut out, format_args!("{value:?}"));
    out.0
}

/// Retire tout texte entre guillemets (adresses, titres…) et borne la taille.
pub fn scrub(step: &str) -> String {
    let mut out = String::with_capacity(step.len().min(80));
    let mut quoted = false;
    for c in step.chars() {
        if c == '"' {
            quoted = !quoted;
            if quoted {
                out.push('…');
            }
            continue;
        }
        if !quoted {
            out.push(c);
        }
        if out.len() >= 80 {
            break;
        }
    }
    out
}

/// Dernières étapes, de la plus ancienne à la plus récente (sans attendre :
/// appelé depuis un gestionnaire de plantage).
pub fn trail() -> String {
    match TRAIL.try_lock() {
        Ok(t) if !t.is_empty() => format!("dernières étapes :\n  {}\n", t.join("\n  ")),
        Ok(_) => String::new(),
        Err(_) => "dernières étapes : (indisponibles)\n".into(),
    }
}

/// Le lancement précédent s'est-il terminé par un plantage ? (posé au
/// démarrage, avant la restauration des onglets).
static PREVIOUS_CRASHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_previous_crashed() {
    PREVIOUS_CRASHED.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn previous_crashed() -> bool {
    PREVIOUS_CRASHED.load(std::sync::atomic::Ordering::Relaxed)
}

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
    out.push_str(&trail());
    out.push_str("pile :\n");
    out.push_str(backtrace);
    out.push_str("\n\n");
    out
}

/// En-tête d'une exception native, sans les balises (écrit en premier).
pub fn native_head(version: &str, when_unix: u64, code: u32, address: usize) -> String {
    format!(
        "=== Nyx a planté (exception native) ===\nversion : {version}\nhorodatage (unix) : {when_unix}\ncode : 0x{code:08X} ({})\nadresse : 0x{address:X}\n",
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
    (!last.is_empty()).then(|| last.chars().take(3500).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crumbs_hide_quoted_text() {
        assert_eq!(scrub(r#"Load { tab: 3, url: "https://bank.example/" }"#), "Load { tab: 3, url: … }");
        // Fil global partagé avec les autres tests : vérifié par les
        // fonctions pures seulement.
        assert!(capped_debug(&vec![7u8; 100_000]).len() <= 120);
    }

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
        assert!(native_head("v1", 5, 0xC000_0005, 0x1234).contains("violation d'accès"));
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
