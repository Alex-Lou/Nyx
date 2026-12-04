//! Panneau « Importer des mots de passe (fichier CSV) » : sélecteur natif
//! ou fichier déposé sur la fenêtre, un lot par `UserEvent::PwImportStep` (la boucle UI
//! redessine la barre et traite « Annuler » entre deux lots), résumé, puis
//! suppression du fichier exporté après confirmation. Logique dans
//! `crate::pw_import` (pure, testée).

use crate::ipc::Overlay;
use crate::pw_import::{Job, PwAction, PwStage, PwView};

use super::{App, UserEvent};

impl App {
    /// `nyx://import/passwords` (Réglages) : panneau d'explication, ou
    /// l'import poursuivi panneau fermé (progression / résumé).
    pub(super) fn open_password_import(&mut self) {
        self.show_password_import(None, String::new());
    }

    fn password_import_stage(&self) -> Option<PwStage> {
        match &self.overlay {
            Some(Overlay::PasswordImport { stage, .. }) => Some(*stage),
            _ => None,
        }
    }

    /// Réaffiche le panneau (`stage` : sinon celle de l'import en cours).
    fn show_password_import(&mut self, stage: Option<PwStage>, error: String) {
        let (stage, view) = match &self.pw_job {
            Some(job) => (stage.unwrap_or_else(|| job.stage()), job.view()),
            None => (stage.unwrap_or(PwStage::Choose), PwView::default()),
        };
        self.set_overlay(Some(Overlay::PasswordImport { stage, view, error }));
    }

    /// Fichier choisi (sélecteur) ou déposé sur la fenêtre : import lancé.
    pub(super) fn open_password_file(&mut self, path: std::path::PathBuf) {
        match Job::open(path) {
            Ok(job) => {
                self.pw_job = Some(job);
                self.show_password_import(None, String::new());
                let _ = self.proxy.send_event(UserEvent::PwImportStep);
            }
            Err(e) => {
                self.pw_job = None;
                self.show_password_import(Some(PwStage::Choose), e);
            }
        }
    }

    /// Bouton du panneau (accepté seulement panneau ouvert, coffre ouvert).
    pub(super) fn on_password_import(&mut self, action: PwAction) {
        let Some(stage) = self.password_import_stage() else { return };
        match action {
            PwAction::Pick => {
                if stage != PwStage::Choose && stage != PwStage::Done {
                    return;
                }
                let Some(path) = crate::file_dialog::pick_csv(&self.window) else { return };
                self.open_password_file(path);
            }
            PwAction::Cancel => {
                if let Some(job) = &mut self.pw_job {
                    job.request_cancel();
                }
                self.show_password_import(None, String::new());
            }
            PwAction::Delete => {
                if stage == PwStage::Done && self.pw_job.as_ref().is_some_and(|j| !j.view().deleted) {
                    self.show_password_import(Some(PwStage::ConfirmDelete), String::new());
                }
            }
            PwAction::DeleteConfirmed => {
                if stage != PwStage::ConfirmDelete {
                    return;
                }
                let Some(job) = &mut self.pw_job else { return };
                match job.delete_file() {
                    Ok(()) => {
                        self.show_password_import(Some(PwStage::Done), String::new());
                        self.toast("Fichier exporté supprimé");
                    }
                    Err(e) => self.show_password_import(Some(PwStage::Done), e),
                }
            }
            PwAction::Back => {
                if stage == PwStage::ConfirmDelete {
                    self.show_password_import(Some(PwStage::Done), String::new());
                }
            }
        }
    }

    /// Lot suivant (posté par lui-même tant qu'il reste des identifiants).
    pub(super) fn on_password_import_step(&mut self) {
        let (Some(job), Some(vault)) = (&mut self.pw_job, &self.vault) else { return };
        let more = job.step(vault);
        let finished = matches!(more, Ok(false));
        if finished {
            self.toast(&format!("Mots de passe : {}", self.pw_job.as_ref().map(Job::summary).unwrap_or_default()));
        }
        // Panneau fermé entre-temps : l'import continue, sans affichage.
        let shown = self.password_import_stage().is_some();
        match more {
            Ok(true) => {
                if shown {
                    self.show_password_import(None, String::new());
                }
                let _ = self.proxy.send_event(UserEvent::PwImportStep);
            }
            Ok(false) => {
                if shown {
                    self.show_password_import(Some(PwStage::Done), String::new());
                }
            }
            Err(e) => {
                if let Some(job) = &mut self.pw_job {
                    job.request_cancel();
                }
                if shown {
                    self.show_password_import(Some(PwStage::Done), e);
                } else {
                    self.toast(&e);
                }
            }
        }
    }

    /// Fermeture du panneau : un import en cours continue en arrière-plan
    /// (lots suivants) ; sinon l'état est oublié.
    pub(super) fn close_password_import(&mut self) {
        if !self.pw_job.as_ref().is_some_and(Job::is_running) {
            self.pw_job = None;
        }
        self.set_overlay(None);
    }
}
