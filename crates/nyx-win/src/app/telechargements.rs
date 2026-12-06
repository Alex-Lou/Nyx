//! Téléchargements de Nyx (à la place de la fenêtre et du panneau d'Edge).
//! Liste et page pures dans `crate::telechargements` ; ici, la page
//! servie, les petites infos et les actions (Explorateur, annulation).

use std::path::{Path, PathBuf};

use super::{App, Responder};
use crate::protocol::{self, Asset};
use crate::tabs::TabId;
use crate::telechargements::{self, Op, State};
use crate::webview2;

impl App {
    /// Bouton ⤓, Ctrl+J, Paramètres › Téléchargements : l'onglet déjà
    /// ouvert sur la page est montré (et relu), sinon un nouvel onglet.
    pub(super) fn open_downloads_page(&mut self) {
        let found = self.tabs.iter().find(|t| t.url.starts_with(telechargements::PAGE)).map(|t| t.id);
        match found {
            Some(id) => {
                self.select(id);
                if let Some(t) = self.tabs.get(id) {
                    let _ = t.view.reload();
                }
            }
            None => {
                let private = self.tabs.active_id().is_some_and(|id| self.is_private(id));
                if self.open_tab_kind(telechargements::PAGE, true, private).is_err() {
                    self.toast("Impossible d'ouvrir un onglet");
                }
            }
        }
    }

    /// Page `nyx://telechargements`.
    pub(super) fn serve_downloads(&self, responder: Responder) {
        let asset = Asset::page(telechargements::render(&self.downloads));
        responder.0.respond(protocol::to_response(asset));
    }

    pub(super) fn on_download_started(&mut self, id: u32, name: String, path: String) {
        self.downloads.start(id, name, path);
    }

    /// Nouvel état ; fin du téléchargement : petite info.
    pub(super) fn on_download_state(&mut self, id: u32, state: State) {
        let notice = self.downloads.update(id, state).and_then(telechargements::notice);
        if let Some(text) = notice {
            self.toast(&text);
        }
    }

    /// Actions de la page (émetteur interne vérifié par `nav`).
    pub(super) fn on_downloads_op(&mut self, tab: TabId, op: Op) {
        match op {
            Op::Show(0) => show_in_explorer(None, &self.downloads_dir()),
            Op::Show(id) => {
                let Some(e) = self.downloads.get(id).filter(|e| e.state == State::Done) else { return };
                show_in_explorer(Some(Path::new(&e.path)), &self.downloads_dir());
            }
            Op::Cancel(id) => {
                webview2::cancel_download(id);
                if let Some(t) = self.tabs.get(tab) {
                    let _ = t.view.reload();
                }
            }
        }
    }

    /// Dossier du dernier téléchargement, sinon `%USERPROFILE%\Downloads`.
    fn downloads_dir(&self) -> PathBuf {
        self.downloads
            .entries()
            .filter_map(|e| Path::new(&e.path).parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf))
            .next()
            .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Downloads")))
            .unwrap_or_default()
    }
}

/// Explorateur Windows : le fichier sélectionné dans son dossier, ou le
/// dossier seul. Jamais d'ouverture du fichier lui-même.
fn show_in_explorer(file: Option<&Path>, dir: &Path) {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("explorer.exe");
    match file.filter(|f| f.exists()) {
        // `/select,"C:\…"` : un seul argument, chemin entre guillemets
        // (un nom de fichier Windows ne peut pas contenir de guillemet).
        Some(f) => cmd.raw_arg(format!("/select,\"{}\"", f.display())),
        None if dir.is_dir() => cmd.arg(dir),
        None => return,
    };
    let _ = cmd.spawn();
}
