//! Journal de diagnostic côté application : actions `nyx://journal/…`
//! (mode détaillé, effacer, enregistrer l'export), menu ⋮ › « Aide et
//! diagnostic », section des Paramètres, environnement WebView2 et arrêt.
//! Pages et textes : `crate::diagnostic` (pur) ; écriture : `crate::journal`.

use std::time::Duration;

use nyx_core::journal::{self as policy, Verbosity};
use wry::WebView;

use super::App;
use crate::diagnostic::{self, JournalOp};
use crate::journal::{self, area};
use crate::tabs::TabId;
use crate::webview2;

/// Dernier champ d'`App` : sa destruction (fermeture de Nyx, coffre déjà
/// refermé) est notée, puis le journal est vidé sur le disque.
#[derive(Debug, Default)]
pub(super) struct Session;

impl Drop for Session {
    fn drop(&mut self) {
        journal::info(area::DEMARRAGE, "Fermeture de Nyx");
        if let Some(j) = journal::get() {
            j.flush(Duration::from_secs(1));
        }
    }
}

/// WebView du chrome créée : environnement et version du runtime.
pub(super) fn on_chrome_ready(chrome: &WebView) {
    match webview2::runtime_version(chrome) {
        Some(version) => journal::info(area::WEBVIEW, format!("Environnement WebView2 prêt, runtime {version}")),
        None => journal::avert(area::WEBVIEW, "Environnement WebView2 prêt, version du runtime illisible"),
    }
}

/// Fin du mode détaillé, lisible (« 05/12 à 14:03 ») ; `None` : mode normal.
pub(super) fn journal_until() -> Option<String> {
    let now = chrono::Local::now();
    journal::get().map(|j| j.verbosity().effective(now.timestamp())).and_then(|v| match v {
        Verbosity::Detailed { until } => chrono::DateTime::from_timestamp(until, 0)
            .map(|t| t.with_timezone(&chrono::Local).format("%d/%m à %H:%M").to_string()),
        Verbosity::Normal => None,
    })
}

impl App {
    /// Menu ⋮ › « Aide et diagnostic » : page du journal, nouvel onglet.
    pub(super) fn open_diagnostic(&mut self) {
        if self.open_tab(diagnostic::VIEW_URL, true).is_err() {
            self.toast("Impossible d'ouvrir un onglet");
        }
    }

    /// Section « Journal de diagnostic » des Paramètres.
    pub(super) fn journal_settings_section(&self) -> String {
        diagnostic::settings_section(journal_until().as_deref())
    }

    /// Actions des pages du journal et des Paramètres (émetteur interne).
    pub(super) fn on_journal_op(&mut self, tab: TabId, op: JournalOp) {
        let Some(j) = journal::get() else {
            return self.toast("Journal de diagnostic indisponible");
        };
        match op {
            JournalOp::Detailed(on) => {
                j.set_detailed(on);
                self.toast(if on { "Journal détaillé pendant 24 h" } else { "Journal en mode normal" });
            }
            JournalOp::Clear => {
                j.clear();
                self.toast("Journal effacé");
                // Depuis la page du journal : réaffichée (vide).
                if let Some(t) = self.tabs.get(tab).filter(|t| t.url.starts_with(diagnostic::VIEW_URL)) {
                    t.view.load(diagnostic::VIEW_URL);
                }
            }
            JournalOp::Save => self.save_journal(),
        }
    }

    /// « Enregistrer… » de l'aperçu : exactement le texte montré.
    fn save_journal(&self) {
        let Some(text) = diagnostic::last_export() else {
            return self.toast("Ouvrez d'abord l'aperçu de l'export");
        };
        let now = chrono::Local::now();
        let name = policy::export_file_name(now.timestamp_millis(), now.offset().local_minus_utc() / 60);
        let Some(path) = crate::file_dialog::save_text(&self.window, &name) else { return };
        match std::fs::write(&path, text.as_bytes()) {
            Ok(()) => {
                journal::info(area::JOURNAL, format!("Journal exporté ({} octets)", text.len()));
                self.toast("Journal exporté");
            }
            Err(err) => {
                journal::erreur(area::JOURNAL, format!("Export impossible : {err}"));
                self.toast("Impossible d'enregistrer le journal");
            }
        }
    }
}
