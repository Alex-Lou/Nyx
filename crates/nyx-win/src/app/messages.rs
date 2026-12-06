//! Messages de Nyx (Windows) : bulles du chrome au lieu des boîtes de
//! Windows. Textes et scripts purs dans `crate::messages` ; ici, seulement
//! l'exécution sur le thread UI.
//!
//! • plantage du lancement précédent : bulle montrée une fois, dès que le
//!   chrome est prêt ET le coffre ouvert (onglets restaurés en sommeil :
//!   « Rouvrir mes onglets ») ;
//! • panique rattrapée : « Nyx a évité une fermeture », détails repliés ;
//! • petites infos avec un détail technique replié ([`App::toast_error`]).
//!
//! La zone d'une bulle est annoncée par le chrome (`bubble`) : le chrome
//! est alors agrandi à la fenêtre, découpé à cette zone et passé devant
//! les onglets, exactement comme pour le menu ⋮ (`app::tools`).

use super::App;
use crate::messages::{self, Bubble, CrashView, ToastView};

impl App {
    /// Zone annoncée par le chrome (`None` : plus aucune bulle).
    pub(super) fn on_bubble(&mut self, full: bool, x: u32, y: u32, w: u32, h: u32) {
        let size = self.window_size();
        let bubble = Bubble::from_msg(full, x, y, w, h, size.width, size.height);
        if bubble != self.bubble {
            self.bubble = bubble;
            self.layout();
        }
    }

    /// Une bulle est à l'écran (chrome agrandi, devant les onglets).
    pub(super) fn bubble_active(&self) -> bool {
        self.bubble.is_some()
    }

    /// Rectangle de la bulle (fenêtre entière pour une bulle modale).
    pub(super) fn bubble_rect(&self) -> Option<(f64, f64, f64, f64)> {
        let size = self.window_size();
        self.bubble.map(|b| b.rect(size.width, size.height))
    }

    /// Bulle modale : la région du chrome couvre toute la fenêtre.
    pub(super) fn bubble_full(&self) -> bool {
        self.bubble == Some(Bubble::Full)
    }

    /// Rapport du lancement précédent : bulle montrée une fois, quand le
    /// chrome est prêt et le coffre ouvert (onglets restaurés).
    pub(super) fn show_pending_crash(&mut self) {
        if !self.chrome_ready || self.vault.is_none() {
            return;
        }
        let Some(report) = crate::crash::take_unread_report() else { return };
        let sleeping = self.crash_tab.is_some_and(|id| self.tabs.asleep(id).is_some());
        let view = CrashView { report: messages::readable_report(&report), sleeping };
        crate::crash::crumb("messages:crash");
        let _ = self.chrome.evaluate_script(&messages::crash_script(&view));
    }

    /// « Rouvrir mes onglets » : l'onglet actif d'avant le plantage est
    /// réveillé et montré (les autres restent en sommeil jusqu'au clic).
    pub(super) fn on_crash_reopen(&mut self) {
        if let Some(id) = self.crash_tab.take() {
            if self.tabs.contains(id) {
                self.select(id);
            }
        }
    }

    /// Panique rattrapée : « Nyx a évité une fermeture », détails repliés.
    pub(super) fn notice_recovered(&self, what: &str) {
        let details = messages::recovered_details(&crate::diagnostic::version(), what, &crate::crash::trail());
        let _ = self.chrome.evaluate_script(&messages::recovered_script(&details));
    }

    /// Petite info avec un détail technique replié (« Détails pour les techs »).
    pub(super) fn toast_error(&self, text: &str, details: &str) {
        let view = ToastView { title: "", text, details };
        let _ = self.chrome.evaluate_script(&messages::toast_script(&view));
    }
}
