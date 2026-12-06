//! Paramètres en catégories (thread UI) : page assemblée depuis les
//! sections des autres modules, résumés des catégories, recherche
//! (réglages + identifiants du coffre), page « Mots de passe », choix de
//! l'animation d'ouverture, téléchargements. Rendus purs : `crate::pages`,
//! `crate::reglages`, `nyx_core::reglages`.

use std::collections::BTreeMap;

use nyx_core::reglages::{self as index, Login};
use vault::Vault;

use super::App;
use crate::pages::{self, Parts};
use crate::protocol::Asset;
use crate::reglages::{self as ui, ReglagesOp};
use crate::tabs::TabId;
use crate::{ipc, update};

impl App {
    /// Page des Paramètres (coffre ouvert).
    pub(super) fn settings_page(&self, v: &Vault) -> String {
        let settings = self.settings.borrow();
        // Importer depuis un autre navigateur : pastilles des navigateurs détectés.
        let browsers = nyx_core::import::browsers::detect(&crate::browser_import::env_roots());
        let (restore, remote) = self.onglets_rows();
        let updates = self.updates_html();
        let update_card = update::top_card(&self.updater, nyx_update::enabled());
        let version = super::update::current_version();
        let coffre = self.coffre_section();
        let raccourcis = self.contenu_settings_html();
        let nyxguard = self.bouclier_settings_html();
        let datasaver = self.datasaver_settings_html();
        let journal = self.journal_settings_section();
        let logins = v.list_logins().map(|l| l.len()).unwrap_or(0);
        let has_master = v.has_master_password();
        let splash = ui::saved_splash();

        let linked = self.devices.devices.iter().filter(|d| !d.this_device && !d.revoked).count();
        let summaries = BTreeMap::from([
            ("maj", update::summary(&self.updater, nyx_update::enabled(), self.update_auto(), &version)),
            (
                "apparence",
                format!(
                    "Ouverture : {} · {}",
                    splash.label(),
                    if settings.dark_websites { "sites assombris" } else { "sites tels quels" }
                ),
            ),
            (
                "navigation",
                format!(
                    "{} · {}",
                    engine_label(settings.search_engine.id()),
                    if self.onglets.prefs.restore { "onglets rouverts au démarrage" } else { "démarrage sur l'accueil" }
                ),
            ),
            ("confidentialite", self.guard_summary(settings.adblock_enabled)),
            (
                "coffre",
                format!(
                    "{} · {}",
                    if has_master { "Mot de passe principal actif" } else { "Protégé par la session Windows" },
                    plural(logins, "identifiant")
                ),
            ),
            (
                "appareils",
                match linked {
                    0 => "Aucun appareil lié".to_owned(),
                    1 => "1 appareil lié".to_owned(),
                    n => format!("{n} appareils liés"),
                },
            ),
            ("telechargements", "Programmes et fichiers déguisés vérifiés".to_owned()),
            (
                "aide",
                super::diagnostic::journal_until()
                    .map_or_else(|| "Journal : mode normal".to_owned(), |t| format!("Journal détaillé jusqu'au {t}")),
            ),
            ("apropos", format!("Nyx {version} · une lumière plus douce")),
        ]);
        let parts = Parts {
            browsers: &browsers,
            has_master,
            devices: Some(&self.devices),
            update_card: &update_card,
            updates: &updates,
            update_pending: update::pending(&self.updater),
            version: &version,
            coffre: &coffre,
            restore: &restore,
            remote: &remote,
            raccourcis: &raccourcis,
            nyxguard: &nyxguard,
            datasaver: &datasaver,
            journal: &journal,
            logins,
            splash,
            summaries,
        };
        pages::settings_html(&settings, &parts)
    }

    /// Page « Mots de passe » (sites et noms, jamais les secrets).
    pub(super) fn passwords_page(&self) -> Asset {
        match &self.vault {
            Some(v) => Asset::page(pages::passwords::page_html(&v.list_logins().unwrap_or_default())),
            None => Asset::not_found(),
        }
    }

    /// Actions `nyx://reglages/…` de la page `tab` (émetteur interne,
    /// revalidé par `nav`).
    pub(super) fn on_reglages_op(&mut self, tab: TabId, op: ReglagesOp) {
        match op {
            ReglagesOp::Chercher { n, q } => {
                // Coffre ouvert : identifiants SANS mot de passe (`list_logins`).
                let logins: Option<Vec<Login>> = self.vault.as_ref().map(|v| {
                    v.list_logins()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|l| Login { id: l.id, domain: l.domain, username: l.username })
                        .collect()
                });
                let results = index::search(&q, index::WINDOWS, logins.as_deref());
                if let Some(t) = self.tabs.get(tab) {
                    crate::crash::crumb("reglages:results");
                    let _ = t.view.evaluate_script(&ui::results_script(n, &ipc::js_literal(&results)));
                }
            }
            ReglagesOp::Splash(choice) => {
                let saved = ui::splash_file().is_some_and(|p| ui::write_splash(&p, choice).is_ok());
                self.toast(&if saved {
                    format!("Animation d'ouverture : {}", choice.label())
                } else {
                    "Choix non enregistré (dossier de Nyx inaccessible)".to_owned()
                });
            }
            ReglagesOp::MotsDePasse(id) => {
                if let Some(t) = self.tabs.get(tab) {
                    t.view.load(&ui::passwords_url(id));
                }
            }
            ReglagesOp::Telechargements => {
                // Page des téléchargements de Nyx, dans l'onglet des Paramètres.
                if let Some(t) = self.tabs.get(tab) {
                    t.view.load(crate::telechargements::PAGE);
                }
            }
        }
    }
}

fn engine_label(id: &str) -> &'static str {
    match id {
        "brave" => "Brave Search",
        "ecosia" => "Ecosia",
        _ => "DuckDuckGo",
    }
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n > 1 { "s" } else { "" })
}
