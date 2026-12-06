//! Nyx-Setup.exe — l'installateur Windows de Nyx, fait maison.
//!
//! Même pile que Nyx (tao + wry, WebView2) : une petite fenêtre de nuit
//! sans bordure, dont l'écran est une page embarquée (`ui/setup.html`,
//! scène WebGL de la maquette validée). Par utilisateur, sans droits
//! administrateur, sans réseau ni télémétrie.
//!
//! Modules purs (compilés et testés partout) : `args` (ligne de commande),
//! `plan` (emplacements, options, registre à écrire), `payload` (Nyx.exe
//! embarqué, SHA-256), `fsops` (écriture atomique, ménage), `install`
//! (déroulé, effets Windows derrière le trait `Os`), `ipc` (pont avec la
//! page). Modules Windows : `win` (fenêtre, registre HKCU, raccourcis,
//! fermeture de Nyx — seuls modules `unsafe`).

#![cfg_attr(windows, windows_subsystem = "windows")]
// Hors Windows, seuls les tests utilisent les modules purs.
#![cfg_attr(not(windows), allow(dead_code))]

mod args;
/// Navigateurs du catalogue de Nyx présents sur ce PC.
mod browsers;
mod fsops;
mod install;
mod ipc;
/// Textes des boîtes de Windows de dernier recours (ton de Nyx).
mod notices;
mod payload;
mod plan;
/// Demande de premier lancement : même source que `nyx_core::setup_request`
/// (lue par nyx-win), sans dépendre de tout nyx-core. L'installateur ne
/// fait qu'écrire : la lecture ne sert qu'aux tests ici.
#[path = "../../nyx-core/src/setup_request.rs"]
#[allow(dead_code)]
mod setup_request;

#[cfg(windows)]
mod win;

/// Version de Nyx (fichier VERSION du dépôt), pas celle du paquet Rust.
pub const VERSION: &str = include_str!("../../../VERSION");

#[cfg(windows)]
fn main() {
    std::process::exit(win::main());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Nyx-Setup est réservé à Windows (WebView2).");
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_du_depot() {
        let v = crate::plan::display_version(crate::VERSION);
        assert!(v.split('.').count() == 3 && v.split('.').all(|n| n.parse::<u32>().is_ok()), "{v}");
    }
}
