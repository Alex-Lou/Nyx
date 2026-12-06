//! NyxGuard au niveau d'Android sous Windows (thread UI) : préférences
//! locales, listes (fil `nyx-adfilter`), section des Paramètres, bouclier
//! de la barre d'adresse et sa bulle, économie de données, et la vidéo :
//! plein écran HTML (chrome retiré, Échap), « Vidéo en incrustation ».
//! Modèles purs : `crate::bouclier`, `crate::media`, `crate::lists`.

use std::path::PathBuf;

use nyx_core::filter_lists::Level;
use nyx_core::guard_api;
use tao::window::Fullscreen;

use super::{guard_allowlist_path, App, UserEvent};
use crate::adblock::{self, Cmd};
use crate::bouclier::{self, BouclierOp, Prefs, Section, ShieldCmd, ShieldView};
use crate::tabs::TabId;
use crate::{guard, media, menu, nav, paths};

/// Événement NyxGuard posté à la boucle principale.
#[derive(Debug)]
pub enum Event {
    /// État des listes changé (fil des listes) : Paramètres ouverts mis à jour.
    ListsChanged,
    /// Compteur de la page changé (bouclier de la barre, au plus 2 fois/s).
    Counted { tab: TabId },
    /// Plein écran HTML entré / quitté par la page.
    Fullscreen { tab: TabId, on: bool },
    /// « Vidéo en incrustation » : résultat du script (JSON).
    Pip { tab: TabId, json: String },
    /// Relire l'état de l'incrustation (demande asynchrone).
    PipCheck { tab: TabId },
    /// Résultat de la relecture (JSON).
    PipChecked { tab: TabId, json: String },
}

/// État NyxGuard de l'app.
#[derive(Debug, Default)]
pub struct State {
    prefs: Prefs,
    /// Compteur total au dernier enregistrement.
    saved_total: u64,
    /// Onglet en plein écran HTML.
    fullscreen: Option<TabId>,
    /// Bulle du bouclier ouverte, et position du bouclier (px CSS).
    shield_open: bool,
    shield_left: f64,
}

fn prefs_path() -> Option<PathBuf> {
    paths::guard_prefs_path(std::env::var("LOCALAPPDATA").ok().as_deref()).map(PathBuf::from)
}

impl App {
    /// Démarrage : préférences locales relues (niveau lu aussi par le fil
    /// des listes), compteur total, économie de données ; fil des listes
    /// relié à la boucle.
    pub(super) fn init_bouclier(&mut self) {
        let prefs = prefs_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Prefs::parse(&t)).unwrap_or_default();
        guard::set_total(prefs.total);
        guard::set_datasaver(prefs.datasaver);
        self.bouclier.prefs = prefs;
        self.bouclier.saved_total = prefs.total;
        let proxy = self.proxy.clone();
        adblock::set_notifier(move || {
            let _ = proxy.send_event(UserEvent::Guard(Event::ListsChanged));
        });
    }

    /// Préférences écrites (compteur total : au plus tous les
    /// [`bouclier::TOTAL_SAVE_STEP`], sauf `force`).
    pub(super) fn save_bouclier(&mut self, force: bool) {
        let total = guard::total();
        if !force && total < self.bouclier.saved_total.saturating_add(bouclier::TOTAL_SAVE_STEP) {
            return;
        }
        self.bouclier.prefs.total = total;
        let Some(path) = prefs_path() else { return };
        let saved = path.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
            && std::fs::write(&path, self.bouclier.prefs.to_text()).is_ok();
        if saved {
            self.bouclier.saved_total = total;
        }
    }

    pub(super) fn on_bouclier_event(&mut self, event: Event) {
        match event {
            Event::ListsChanged => {
                let js = bouclier::status_script(&adblock::status());
                for tab in self.tabs.iter() {
                    if nav::to_policy_url(&tab.url).starts_with("nyx://settings") {
                        let _ = tab.view.evaluate_script(&js);
                    }
                }
            }
            Event::Counted { tab } => {
                if self.tabs.active_id() == Some(tab) {
                    self.push_state();
                }
            }
            Event::Fullscreen { tab, on } => {
                self.bouclier.fullscreen = match (on, self.bouclier.fullscreen) {
                    (true, _) => Some(tab),
                    (false, Some(t)) if t == tab => None,
                    (false, other) => other,
                };
                if on {
                    self.set_menu(false);
                    self.bouclier.shield_open = false;
                }
                self.layout();
                self.push_state();
            }
            Event::Pip { tab, json } => match media::after_request(&media::word(&json)) {
                Some(text) => self.toast_if_active(tab, text),
                None => {
                    let proxy = self.proxy.clone();
                    let _ = std::thread::Builder::new().name("nyx-pip".into()).spawn(move || {
                        std::thread::sleep(media::CHECK_AFTER);
                        let _ = proxy.send_event(UserEvent::Guard(Event::PipCheck { tab }));
                    });
                }
            },
            Event::PipCheck { tab } => {
                let Some(t) = self.tabs.get(tab) else { return };
                let proxy = self.proxy.clone();
                let _ = t.view.evaluate_script_with_callback(media::CHECK, move |json| {
                    let _ = proxy.send_event(UserEvent::Guard(Event::PipChecked { tab, json }));
                });
            }
            Event::PipChecked { tab, json } => self.toast_if_active(tab, media::after_check(&media::word(&json))),
        }
    }

    fn toast_if_active(&self, tab: TabId, text: &str) {
        if self.tabs.active_id() == Some(tab) {
            self.toast(text);
        }
    }

    // ── Paramètres ──────────────────────────────────────────────────────

    /// Section « NyxGuard » des Paramètres (onglet `tab` : compteur de sa page).
    pub(super) fn bouclier_settings_html(&self) -> String {
        let status = adblock::status();
        let https = guard_api::https_exceptions();
        let page_blocked = self.tabs.active().map_or(0, |t| t.view.guard_page_blocked());
        let mut prefs = self.bouclier.prefs;
        prefs.total = guard::total();
        bouclier::section_html(&Section { prefs, status: &status, page_blocked, allow: &self.guard_allow, https: &https })
    }

    /// « Économie de données » (Paramètres › Navigation).
    pub(super) fn datasaver_settings_html(&self) -> String {
        bouclier::datasaver_row(self.bouclier.prefs.datasaver)
    }

    /// Résumé de la catégorie « Confidentialité et sécurité ».
    pub(super) fn guard_summary(&self, enabled: bool) -> String {
        if !enabled {
            return "NyxGuard coupé".to_owned();
        }
        let level = match self.bouclier.prefs.level {
            Level::Strict => "Strict",
            _ => "Standard",
        };
        format!("NyxGuard : {level} · {} bloquées", bouclier::number_fr(guard::total()))
    }

    pub(super) fn on_bouclier_action(&mut self, op: BouclierOp) {
        match op {
            BouclierOp::Level(level) => {
                if level != self.bouclier.prefs.level {
                    self.bouclier.prefs.level = level;
                    self.save_bouclier(true);
                    adblock::command(Cmd::Level(level));
                    self.toast(match level {
                        Level::Strict => "NyxGuard strict : désagréments bloqués aussi",
                        Level::Standard => "NyxGuard standard",
                    });
                }
            }
            BouclierOp::UpdateLists => {
                adblock::command(Cmd::UpdateNow);
                self.toast("Mise à jour des listes…");
            }
            BouclierOp::AllowRemove(host) => {
                let text = bouclier::remove_site(&self.guard_allow, &host);
                self.set_guard_allowlist(text);
                self.reload_pages(&["nyx://settings"]);
                self.toast(&format!("NyxGuard réactivé sur {host}"));
            }
            BouclierOp::AllowClear => {
                self.set_guard_allowlist(String::new());
                self.reload_pages(&["nyx://settings"]);
                self.toast("NyxGuard réactivé partout");
            }
            BouclierOp::HttpsForget(host) => {
                guard_api::https_forget(&host);
                self.reload_pages(&["nyx://settings"]);
            }
            BouclierOp::DataSaver(on) => {
                self.bouclier.prefs.datasaver = on;
                guard::set_datasaver(on);
                self.save_bouclier(true);
                for tab in self.tabs.iter() {
                    tab.view.refresh_datasaver();
                }
            }
        }
    }

    /// Liste « Autoriser ce site » remplacée : fichier local, moteur,
    /// anti-empreinte de chaque onglet.
    fn set_guard_allowlist(&mut self, text: String) {
        if let Some(path) = guard_allowlist_path() {
            let saved = path.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
                && std::fs::write(&path, &text).is_ok();
            if !saved {
                self.toast("Liste des sites autorisés non enregistrée");
            }
        }
        guard_api::set_allowlist(&text);
        self.guard_allow = text;
        for t in self.tabs.iter() {
            t.view.refresh_fp();
        }
        self.push_state();
    }

    // ── Bouclier de la barre d'adresse ──────────────────────────────────

    /// Bouclier de l'onglet actif (`None` : page interne, aucun onglet,
    /// plein écran).
    pub(super) fn shield_view(&self) -> Option<ShieldView> {
        let tab = self.tabs.active()?;
        if !menu::can_inspect(&tab.url) || self.vault.is_none() {
            return None;
        }
        let g = tab.view.guard_state();
        let host = nyx_core::url::host_of(&tab.url).map(|h| h.trim_start_matches("www.").to_owned()).unwrap_or_default();
        Some(ShieldView { blocked: g.blocked, allowed: g.allowed, host, open: self.bouclier.shield_open })
    }

    /// Bulle ouverte (chrome étendu, découpé comme pour le menu ⋮).
    pub(super) fn shield_open(&self) -> bool {
        self.bouclier.shield_open
    }

    /// Rectangle de la bulle (fenêtre de largeur `width`, sous la barre).
    pub(super) fn shield_rect(&self, width: f64) -> Option<(f64, f64, f64, f64)> {
        self.bouclier.shield_open.then(|| bouclier::pop_rect(self.bouclier.shield_left, width, crate::chrome::HEIGHT))
    }

    pub(super) fn set_shield(&mut self, open: bool, left: u32) {
        let open = open && self.overlay.is_none() && self.shield_view().is_some();
        if open {
            self.set_menu(false);
            self.bouclier.shield_left = f64::from(left);
        }
        if open != self.bouclier.shield_open {
            self.bouclier.shield_open = open;
            self.layout();
        }
        self.push_state();
    }

    pub(super) fn on_shield_action(&mut self, action: ShieldCmd) {
        self.set_shield(false, 0);
        let Some(tab) = self.tabs.active() else { return };
        let (id, url) = (tab.id, tab.url.clone());
        if !menu::can_inspect(&url) {
            return;
        }
        match action {
            ShieldCmd::AllowSite => self.toggle_guard_allow(id),
            ShieldCmd::Report => {
                let g = tab.view.guard_state();
                let status = adblock::status();
                let lists = if status.updated_at == 0 { String::new() } else { bouclier::date_fr(status.updated_at) };
                let note = bouclier::report_url(&url, g.blocked, self.bouclier.prefs.level, g.allowed, &lists);
                if self.open_tab(&note, true).is_err() {
                    self.toast("Impossible d'ouvrir un onglet");
                }
            }
            ShieldCmd::Settings => {
                tab.view.load(bouclier::SETTINGS_ANCHOR);
                let _ = tab.view.focus();
            }
        }
    }

    // ── Vidéo : incrustation, plein écran ───────────────────────────────

    /// ⋮ › « Vidéo en incrustation » (action explicite de l'utilisateur).
    pub(super) fn on_pip(&mut self) {
        let Some(tab) = self.tabs.active() else { return };
        if !menu::can_inspect(&tab.url) {
            return;
        }
        let (id, proxy) = (tab.id, self.proxy.clone());
        let sent = tab.view.evaluate_script_with_callback(media::SCRIPT, move |json| {
            let _ = proxy.send_event(UserEvent::Guard(Event::Pip { tab: id, json }));
        });
        if sent.is_err() {
            self.toast("Incrustation impossible");
        }
    }

    /// L'onglet actif est en plein écran HTML : chrome retiré.
    pub(super) fn in_fullscreen(&self) -> bool {
        self.bouclier.fullscreen.is_some() && self.bouclier.fullscreen == self.tabs.active_id() && self.overlay.is_none()
    }

    /// Fenêtre en plein écran tant que l'onglet actif l'est (idempotent).
    pub(super) fn apply_fullscreen(&self) {
        let want = self.in_fullscreen();
        if want != self.window.fullscreen().is_some() {
            self.window.set_fullscreen(want.then_some(Fullscreen::Borderless(None)));
        }
    }

    /// Échap : sortie du plein écran de la vidéo (WebView2 peut l'avoir
    /// déjà fait ; sans effet sinon).
    pub(super) fn on_escape(&mut self) {
        // Toujours : bulle de Nyx (rapport, petite info) fermée, jamais coincée.
        let _ = self.chrome.evaluate_script("window.nyxMessages&&window.nyxMessages.closeAll()");
        if let (Some(id), true) = (self.bouclier.fullscreen, self.in_fullscreen()) {
            if let Some(t) = self.tabs.get(id) {
                let _ = t.view.evaluate_script(media::EXIT_FULLSCREEN);
            }
        }
    }

    /// Raccourci clavier : bulle du bouclier fermée ; un raccourci autre
    /// qu'Échap (changer d'onglet, en ouvrir un…) quitte d'abord le plein
    /// écran de la vidéo (la page le signale, le chrome revient).
    pub(super) fn bouclier_shortcut(&mut self, shortcut: crate::keys::Shortcut) {
        self.set_shield(false, 0);
        if shortcut != crate::keys::Shortcut::Escape {
            self.on_escape();
        }
    }

    /// Onglet fermé : plus de plein écran pour lui (chrome rétabli).
    pub(super) fn bouclier_forget(&mut self, id: TabId) {
        if self.bouclier.fullscreen == Some(id) {
            self.bouclier.fullscreen = None;
            self.layout();
        }
    }
}

/// Préférences enregistrées à la fermeture de Nyx (compteur total).
impl Drop for App {
    fn drop(&mut self) {
        self.save_bouclier(true);
    }
}
