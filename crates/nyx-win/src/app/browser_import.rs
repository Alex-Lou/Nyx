//! Écran « Importer depuis un autre navigateur » : un pas par
//! `UserEvent::BrowserImportStep` (la boucle UI redessine les barres et
//! traite « Annuler » entre deux pas), guide des mots de passe (« Ouvrir
//! <navigateur> », sélecteur natif ou fichier déposé sur la fenêtre),
//! résumé. Logique dans `crate::browser_import` (pure, testée).
//!
//! Glisser-déposer : le chrome (`build_chrome`) signale les fichiers
//! glissés ; un fichier déposé n'est pris que si un panneau d'import attend
//! justement un fichier CSV (sinon ignoré).

use std::path::PathBuf;

use nyx_core::import::browsers;

use crate::browser_import::{Action, Choice, Session, Stage};
use crate::ipc::Overlay;
use crate::pw_import::{Job, PwStage};

use super::{App, UserEvent};

/// Choix laissés par l'installateur (`%LOCALAPPDATA%\Nyx\premier-lancement.txt`,
/// `nyx_core::setup_request`) : le fichier est supprimé AVANT d'agir, pour
/// ne jamais rejouer la demande. `None` s'il n'y en a pas.
pub(super) fn take_setup_request() -> Option<nyx_core::setup_request::Request> {
    use std::io::Read;
    let path = PathBuf::from(crate::paths::setup_request_path(std::env::var("LOCALAPPDATA").ok().as_deref())?);
    let mut text = String::new();
    let read = std::fs::File::open(&path)
        .and_then(|f| f.take(nyx_core::setup_request::MAX_BYTES).read_to_string(&mut text));
    let _ = std::fs::remove_file(&path);
    read.ok()?;
    let req = nyx_core::setup_request::Request::parse(&text);
    crate::journal::info(
        crate::journal::area::DEMARRAGE,
        format!("Choix de l'installateur : mises à jour auto {:?}, import {:?}", req.auto_update, req.import),
    );
    Some(req)
}

impl App {
    /// `nyx://import/browsers` (Réglages) : détection, puis l'écran. Une
    /// session encore occupée (panneau refermé entre-temps) est reprise.
    pub(super) fn open_browser_import(&mut self) {
        if !self.browser_job.as_ref().is_some_and(Session::is_busy) {
            self.browser_job = Some(Session::new(browsers::detect(&crate::browser_import::env_roots())));
        }
        self.show_browser_import(String::new());
    }

    /// Import choisi dans l'installateur : l'écran s'ouvre et démarre tout
    /// seul pour les navigateurs demandés encore présents (sinon rien).
    pub(super) fn start_setup_import(&mut self, ids: &[String]) {
        if ids.is_empty() || self.browser_job.as_ref().is_some_and(Session::is_busy) {
            return;
        }
        let detected = browsers::detect(&crate::browser_import::env_roots());
        let items = crate::browser_import::setup_choices(ids, &detected);
        if items.is_empty() {
            return;
        }
        let mut session = Session::new(detected);
        let kick = session.start(&items).is_ok();
        self.browser_job = Some(session);
        self.show_browser_import(String::new());
        self.after_browser_import_change(String::new(), kick);
    }

    fn browser_import_shown(&self) -> bool {
        matches!(self.overlay, Some(Overlay::BrowserImport { .. }))
    }

    fn show_browser_import(&mut self, error: String) {
        let Some(session) = &self.browser_job else { return };
        let view = Box::new(session.view());
        self.set_overlay(Some(Overlay::BrowserImport { view, error }));
    }

    /// Bouton de l'écran (accepté seulement écran ouvert, coffre ouvert).
    pub(super) fn on_browser_import(&mut self, action: Action, items: Vec<Choice>) {
        if !self.browser_import_shown() {
            return;
        }
        let Some(session) = &mut self.browser_job else { return };
        let mut error = String::new();
        let mut kick = false;
        match action {
            Action::Start => match session.start(&items) {
                Ok(()) => kick = true,
                Err(e) => error = e,
            },
            Action::Cancel => session.request_cancel(),
            Action::Open => {
                if let Some((exe, url)) = session.open_command() {
                    // Exécutable détecté + page fixe du catalogue : aucun
                    // texte venu de l'interface n'atteint la ligne de commande.
                    if let Err(e) = std::process::Command::new(&exe).arg(url).spawn() {
                        session.set_error(format!("Impossible d'ouvrir le navigateur : {e}"));
                    }
                }
            }
            Action::Pick => {
                if session.wants_file() {
                    if let Some(path) = crate::file_dialog::pick_csv(&self.window) {
                        kick = self.browser_job.as_mut().is_some_and(|s| s.open_file(path));
                    }
                }
            }
            Action::Skip | Action::Next => session.next(),
            Action::Delete => session.ask_delete(),
            Action::DeleteConfirmed => {
                if session.delete_confirmed() {
                    self.toast("Fichier exporté écrasé puis supprimé");
                }
            }
            Action::Back => session.back(),
        }
        self.after_browser_import_change(error, kick);
    }

    /// Réaffiche l'écran, relance les pas, annonce la fin.
    fn after_browser_import_change(&mut self, error: String, kick: bool) {
        if kick {
            let _ = self.proxy.send_event(UserEvent::BrowserImportStep);
        }
        if self.browser_import_shown() {
            self.show_browser_import(error);
        }
    }

    /// Pas suivant (posté par lui-même tant qu'il en reste).
    pub(super) fn on_browser_import_step(&mut self) {
        let (Some(session), Some(vault)) = (&mut self.browser_job, &self.vault) else { return };
        let before = session.stage();
        let pw_before = session.view().guide.map(|g| g.stage);
        let more = session.step(&self.bookmarks, vault);
        let after = session.stage();
        let pw_after = session.view().guide.map(|g| g.stage);
        let summary = session.summary_text();
        if more {
            let _ = self.proxy.send_event(UserEvent::BrowserImportStep);
        }
        if after == Stage::Summary && before != Stage::Summary {
            self.toast(&summary);
        } else if pw_before == Some(PwStage::Running) && pw_after == Some(PwStage::Done) {
            if let Some(job) = self.browser_job.as_ref().and_then(|s| s.view().guide) {
                self.toast(&format!("Mots de passe ({}) : {} importés", job.browser, job.view.imported));
            }
        }
        if self.browser_import_shown() {
            self.show_browser_import(String::new());
        } else if !more {
            // Écran refermé pendant l'import : rien à résumer plus tard.
            self.browser_job = None;
        }
        self.push_state();
    }

    /// Fermeture de l'écran : favoris / historique arrêtés entre deux pas,
    /// lots de mots de passe aussi (ce qui est importé reste).
    pub(super) fn close_browser_import(&mut self) {
        if let Some(session) = &mut self.browser_job {
            if session.is_busy() {
                session.request_cancel();
                self.toast("Import interrompu : ce qui est déjà importé est conservé");
            }
        }
        self.browser_job = None;
        self.set_overlay(None);
    }

    // ── Glisser-déposer d'un fichier CSV sur la fenêtre ─────────────────

    /// Fichier glissé au-dessus de la fenêtre (`true`) ou parti (`false`).
    pub(super) fn on_file_drag(&mut self, over: bool) {
        if let (true, Some(session)) = (self.browser_import_shown(), &mut self.browser_job) {
            if session.dragging != over {
                session.dragging = over;
                self.show_browser_import(String::new());
            }
        }
    }

    /// Fichiers déposés : le premier `.csv` va au panneau qui en attend un.
    pub(super) fn on_file_drop(&mut self, paths: Vec<PathBuf>) {
        self.on_file_drag(false);
        let Some(path) = paths
            .into_iter()
            .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) && p.is_file())
        else {
            if self.browser_import_shown() || matches!(self.overlay, Some(Overlay::PasswordImport { .. })) {
                self.toast("Déposez un fichier .csv de mots de passe");
            }
            return;
        };
        if self.browser_import_shown() {
            let Some(session) = &mut self.browser_job else { return };
            if !session.wants_file() {
                return;
            }
            let kick = session.open_file(path);
            self.after_browser_import_change(String::new(), kick);
        } else if matches!(self.overlay, Some(Overlay::PasswordImport { stage: PwStage::Choose | PwStage::Done, .. }))
            && !self.pw_job.as_ref().is_some_and(Job::is_running)
        {
            self.open_password_file(path);
        }
    }
}
