//! Menu ⋮ et outils de page en lecture seule : code source (instantané du
//! DOM), console (tampon DevTools), zoom. Le modèle du menu est pur
//! (`crate::menu`) ; ici, seulement l'exécution sur le thread UI.

use super::{App, UserEvent};
use crate::console::{self, Filter, Log};
use crate::menu::{self, MenuCmd, MenuView};
use crate::protocol::{self, Asset, Dynamic};
use crate::tabs::TabId;
use crate::{chrome, nav, source, webview2};

use super::Responder;

impl App {
    /// Menu ouvert tel qu'affiché (`None` : fermé).
    pub(super) fn menu_view(&self) -> Option<MenuView> {
        if !self.menu_open {
            return None;
        }
        let tab = self.tabs.active();
        let url = tab.map_or("", |t| t.url.as_str());
        let guard = tab.map(|t| t.view.guard_state()).unwrap_or_default();
        let mut view = menu::view(url, tab.map_or(1.0, |t| t.view.zoom_level()), self.updater.menu_label(), guard);
        view.items.extend(self.contenu_menu_entries(url));
        // « Aide et diagnostic » sous « Paramètres » (journal de diagnostic).
        view.footer.insert(1, menu::help_entry());
        // Vidéo : « Vidéo en incrustation » (`app::bouclier`).
        view.items.extend(menu::media_entries(url));
        // Groupe « Onglets » en tête (privé, rouvrir, vue des onglets).
        Some(menu::with_tab_entries(view, !self.onglets.closed.is_empty()))
    }

    /// Ouvre / ferme le menu. Jamais par-dessus un panneau ni coffre fermé.
    pub(super) fn set_menu(&mut self, open: bool) {
        let open = open && self.vault.is_some() && self.overlay.is_none();
        if open != self.menu_open {
            self.menu_open = open;
            self.layout();
        }
        self.push_state();
    }

    /// Découpe du chrome : barre (+ question) et rectangle du menu (ou de
    /// la liste des suggestions), plus celui d'une bulle de Nyx, en pixels
    /// physiques ; aucune découpe quand rien n'est ouvert.
    pub(super) fn apply_menu_region(&self) {
        let size = self.window_size();
        let mut extra: Vec<(f64, f64, f64, f64)> = Vec::with_capacity(2);
        // Animation d'ouverture (`app::splash`) ou bulle modale
        // (`app::messages`) : toute la fenêtre.
        if self.splash_active() || self.bubble_full() {
            extra.push((0.0, 0.0, size.width, size.height));
        } else {
            match self.menu_view() {
                Some(view) => extra.push(menu::rect(&view, size.width, chrome::HEIGHT)),
                // Menu du clic droit (`app::ctxmenu`).
                None if self.ctx.is_some() => extra.extend(self.ctx_rect()),
                // Bulle du bouclier NyxGuard (`app::bouclier`).
                None if self.shield_open() => extra.extend(self.shield_rect(size.width)),
                None if self.overlay.is_none() => extra.extend(self.onglets.dropdown.rect(size.width, chrome::HEIGHT)),
                None => {}
            }
            // Petite info en bulle (`app::messages`).
            extra.extend(self.bubble_rect());
        }
        let rects = (!extra.is_empty()).then(|| {
            let scale = self.window.scale_factor();
            let px = |(x, y, w, h): (f64, f64, f64, f64)| {
                let (x0, y0) = ((x * scale).floor() as i32, (y * scale).floor() as i32);
                let (x1, y1) = (((x + w) * scale).ceil() as i32, ((y + h) * scale).ceil() as i32);
                (x0, y0, x1 - x0, y1 - y0)
            };
            std::iter::once((0.0, 0.0, size.width, self.chrome_height())).chain(extra).map(px).collect::<Vec<_>>()
        });
        webview2::set_chrome_region(&self.chrome, rects.as_deref());
    }

    pub(super) fn on_menu_item(&mut self, item: MenuCmd) {
        if self.vault.is_none() || self.overlay.is_some() {
            return;
        }
        if !item.keeps_open() {
            self.set_menu(false);
        }
        if item == MenuCmd::Update {
            return self.on_update_menu();
        }
        // Onglets (`app::onglets`) : sans rapport avec la page affichée.
        match item {
            MenuCmd::NewPrivateTab => return self.new_private_tab(),
            MenuCmd::ReopenClosed => return self.reopen_closed(0),
            MenuCmd::TabGrid => return self.toggle_grid(),
            // Contenu (`app::contenu`).
            MenuCmd::Reader | MenuCmd::AddHome | MenuCmd::DarkSite => return self.on_contenu_menu(item),
            // Journal de diagnostic (`app::diagnostic`).
            MenuCmd::Diagnostic => return self.open_diagnostic(),
            // Vidéo (`app::bouclier`).
            MenuCmd::Pip => return self.on_pip(),
            _ => {}
        }
        let Some(tab) = self.tabs.active() else { return };
        let (id, inspect) = (tab.id, menu::can_inspect(&tab.url));
        match item {
            MenuCmd::ViewSource if inspect => {
                let proxy = self.proxy.clone();
                let sent = tab.view.evaluate_script_with_callback(source::SNAPSHOT_JS, move |json| {
                    let _ = proxy.send_event(UserEvent::Snapshot { tab: id, json });
                });
                if sent.is_err() {
                    self.toast("Code source indisponible");
                }
            }
            MenuCmd::Console if inspect => self.open_viewer(&console::url(id, Filter::All)),
            MenuCmd::ZoomOut | MenuCmd::ZoomReset | MenuCmd::ZoomIn => {
                if let Some(factor) = menu::zoom_after(item, tab.view.zoom_level()) {
                    tab.view.set_zoom(factor);
                }
                self.push_state();
            }
            MenuCmd::Settings => {
                tab.view.load(nav::SETTINGS_URL);
                let _ = tab.view.focus();
            }
            MenuCmd::AllowSite if inspect => self.toggle_guard_allow(id),
            MenuCmd::SendTab if inspect => self.send_tab_menu(id),
            MenuCmd::ViewSource
            | MenuCmd::Console
            | MenuCmd::AllowSite
            | MenuCmd::Update
            | MenuCmd::SendTab
            | MenuCmd::NewPrivateTab
            | MenuCmd::ReopenClosed
            | MenuCmd::TabGrid
            | MenuCmd::Reader
            | MenuCmd::AddHome
            | MenuCmd::DarkSite
            | MenuCmd::Diagnostic
            | MenuCmd::Pip => {}
        }
    }

    /// Ctrl+±/0, Ctrl+molette : zoom de l'onglet affiché par Nyx (celui du
    /// moteur, et sa bulle « 110 % », est coupé) ; petite info de Nyx.
    pub(super) fn zoom_active(&mut self, cmd: MenuCmd) {
        let Some(tab) = self.tabs.active() else { return };
        let Some(factor) = menu::zoom_after(cmd, tab.view.zoom_level()) else { return };
        if (factor - tab.view.zoom_level()).abs() < f64::EPSILON {
            return;
        }
        tab.view.set_zoom(factor);
        self.toast(&format!("Zoom : {} %", menu::zoom_percent(factor)));
        self.push_state();
    }

    /// Instantané reçu : gardé en mémoire, affiché dans un nouvel onglet.
    pub(super) fn on_snapshot(&mut self, tab: TabId, json: &str) {
        let Some(url) = self.tabs.get(tab).map(|t| t.url.clone()) else { return };
        let time = chrono::Local::now().format("%H:%M:%S").to_string();
        match source::parse_snapshot(json, tab, &url, &time) {
            Some(snap) => {
                self.snapshots.put(snap);
                self.open_viewer(&nav::source_url(tab));
            }
            None => self.toast("Code source indisponible"),
        }
    }

    fn open_viewer(&mut self, url: &str) {
        if self.open_tab(url, true).is_err() {
            self.toast("Impossible d'ouvrir un onglet");
        }
    }

    /// « Effacer » : vide le tampon de Nyx (jamais la page), réaffiche.
    pub(super) fn clear_console(&mut self, from: TabId, target: TabId, filter: Filter) {
        if let Some(log) = self.consoles.get_mut(&target) {
            log.clear();
        }
        if let Some(t) = self.tabs.get(from) {
            t.view.load(&console::url(target, filter));
        }
    }

    /// Pages des visualiseurs (lecture seule, CSP propres).
    pub(super) fn serve_viewer(&self, page: Dynamic, responder: Responder) {
        let empty = Log::default();
        let asset = match (&self.vault, page) {
            (_, Dynamic::Reader(token)) => return self.serve_reader(&token, responder),
            // Téléchargements de Nyx (`app::telechargements`).
            (Some(_), Dynamic::Downloads) => return self.serve_downloads(responder),
            (None, _) | (_, Dynamic::Page(_)) => Asset::not_found(),
            (Some(_), Dynamic::Passwords) => self.passwords_page(),
            (Some(_), Dynamic::Source(tab)) => {
                Asset::page_with_csp(source::page_html(self.snapshots.get(tab)), source::SOURCE_CSP)
            }
            (Some(_), Dynamic::Console(tab, filter)) => {
                let target = self.tabs.get(tab);
                let url = target.map(|t| nav::display_url(&t.url)).unwrap_or_default();
                let log = target.map(|_| self.consoles.get(&tab).unwrap_or(&empty));
                Asset::page_with_csp(console::page_html(tab, &url, log, filter), console::CONSOLE_CSP)
            }
        };
        responder.0.respond(protocol::to_response(asset));
    }
}
