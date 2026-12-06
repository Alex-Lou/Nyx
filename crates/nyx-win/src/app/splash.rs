//! Animation d'ouverture au démarrage (Windows).
//!
//! Prudence WebView2 (plantage 0x80000003 de la v0.15) : AUCUNE nouvelle
//! WebView ni aucun nouveau gestionnaire COM. La scène est jouée DANS le
//! chrome existant (`chrome/ouverture.js` + `assets/splash/splash.js`),
//! agrandi à toute la fenêtre et passé devant les onglets exactement comme
//! pour le menu ⋮ (`set_bounds` + région, cf. `app::tools`). Tout se fait
//! depuis la boucle d'événements, jamais depuis un gestionnaire WebView2.
//!
//! Déroulé : `Playing` (le chrome joue la scène, 1,8 s) → `Ending` (fondu
//! de 0,3 s demandé au chrome, quand la scène est finie ou dès que le
//! premier onglet est prêt) → `Off` (chrome rendu à sa hauteur) sur
//! `splashDone`, ou au plus tard après `splash::HARD_LIMIT_MS`.

use std::time::Duration;

use nyx_core::splash::{self as choices, Choice};

use super::{App, UserEvent};

/// Phase de l'animation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Phase {
    #[default]
    Off,
    Playing(Choice),
    /// Fondu de sortie demandé au chrome.
    Ending,
}

/// Valeur `splash` de l'état du chrome : identifiant pendant la scène,
/// `"fin"` pour le fondu, rien ensuite.
pub(super) fn chrome_value(phase: Phase) -> Option<&'static str> {
    match phase {
        Phase::Off => None,
        Phase::Playing(c) => Some(c.id()),
        Phase::Ending => Some("fin"),
    }
}

impl App {
    /// Démarrage à froid (une fois par processus) : scène choisie, sauf
    /// « Aucune ». Une minuterie garantit la fin, quoi que fasse la page.
    pub(super) fn splash_start(&mut self) {
        let choice = crate::reglages::saved_splash();
        if !choice.plays() {
            return;
        }
        crate::crash::crumb("splash:start");
        self.splash = Phase::Playing(choice);
        let proxy = self.proxy.clone();
        let _ = std::thread::Builder::new().name("nyx-splash".into()).spawn(move || {
            std::thread::sleep(Duration::from_millis(choices::HARD_LIMIT_MS));
            let _ = proxy.send_event(UserEvent::SplashTimeout);
        });
    }

    /// Animation à l'écran (chrome agrandi, devant les onglets).
    pub(super) fn splash_active(&self) -> bool {
        self.splash != Phase::Off
    }

    /// Une page de l'onglet actif a fini de charger : l'application est
    /// prête, le fondu commence tout de suite.
    pub(super) fn splash_page_ready(&mut self, tab: crate::tabs::TabId) {
        if matches!(self.splash, Phase::Playing(_)) && self.tabs.active_id() == Some(tab) {
            crate::crash::crumb("splash:ready");
            self.splash = Phase::Ending;
            self.push_state();
        }
    }

    /// Fin : fondu terminé (`splashDone` du chrome) ou minuterie.
    pub(super) fn splash_end(&mut self) {
        if self.splash == Phase::Off {
            return;
        }
        crate::crash::crumb("splash:end");
        self.splash = Phase::Off;
        self.layout();
        self.push_state();
    }

    /// Onglet créé pendant l'animation (ou sous une bulle de Nyx) : il passe
    /// devant le chrome (fenêtre enfant plus récente) ; la région du chrome
    /// le remet devant.
    pub(super) fn splash_keep_on_top(&self) {
        if self.splash_active() || self.bubble_active() {
            crate::crash::crumb("splash:keep_on_top");
            self.apply_menu_region();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_values() {
        assert_eq!(chrome_value(Phase::Off), None);
        assert_eq!(chrome_value(Phase::Playing(Choice::Maree)), Some("maree"));
        assert_eq!(chrome_value(Phase::Ending), Some("fin"));
    }
}
