//! Recherche dans la page : barre de Nyx sous la barre d'outils, à la
//! place de celle d'Edge (Ctrl+F, F3). La recherche elle-même est celle du
//! moteur (API `Find`, `webview2`), sa barre est coupée
//! (`SuppressDefaultFindDialog`).

use super::App;
use crate::ipc::FindView;
use crate::tabs::TabId;
use crate::webview2;

/// Barre ouverte.
pub(super) struct Open {
    tab: TabId,
    view: FindView,
}

impl App {
    /// Barre de recherche ouverte (pour l'état du chrome).
    pub(super) fn find_view(&self) -> Option<FindView> {
        self.find.as_ref().filter(|_| self.overlay.is_none()).map(|f| f.view.clone())
    }

    /// Ctrl+F : barre ouverte (ou champ refocalisé) pour l'onglet affiché.
    pub(super) fn open_find(&mut self) {
        let Some(tab) = self.tabs.active() else { return };
        if !webview2::find_supported(&tab.view) {
            return self.toast("Recherche dans la page indisponible : le moteur web de Windows (WebView2) est trop ancien");
        }
        let id = tab.id;
        self.next_find = self.next_find.wrapping_add(1).max(1);
        let view = match self.find.take() {
            Some(open) if open.tab == id => FindView { id: self.next_find, ..open.view },
            other => {
                if let Some(old) = other.and_then(|o| self.tabs.get(o.tab)) {
                    webview2::find_stop(&old.view);
                }
                FindView { id: self.next_find, active: 0, count: 0, searched: false }
            }
        };
        self.find = Some(Open { tab: id, view });
        self.layout();
        let _ = self.chrome.focus();
        self.push_state();
    }

    /// Texte saisi dans la barre.
    pub(super) fn on_find_text(&mut self, text: &str) {
        let Some(open) = self.find.as_mut() else { return };
        let Some(t) = self.tabs.get(open.tab) else { return };
        let text: String = text.chars().take(500).collect();
        if text.trim().is_empty() {
            webview2::find_stop(&t.view);
            open.view = FindView { searched: false, active: 0, count: 0, ..open.view.clone() };
        } else {
            webview2::find_start(&t.view, &text);
            open.view.searched = true;
        }
        self.push_state();
    }

    /// Entrée / Maj+Entrée, ↓ / ↑, F3 / Maj+F3.
    pub(super) fn on_find_step(&mut self, forward: bool) {
        match self.find.as_ref() {
            Some(open) if open.view.searched => {
                if let Some(t) = self.tabs.get(open.tab) {
                    webview2::find_step(&t.view, forward);
                }
            }
            Some(_) => {}
            // F3 sans barre : elle s'ouvre.
            None => self.open_find(),
        }
    }

    /// Résultats rendus par le moteur.
    pub(super) fn on_find_count(&mut self, tab: TabId, active: i32, count: i32) {
        let Some(open) = self.find.as_mut().filter(|f| f.tab == tab) else { return };
        open.view.active = active;
        open.view.count = count;
        self.push_state();
    }

    /// Onglet `tab` fermé : sa barre de recherche aussi.
    pub(super) fn close_find_for(&mut self, tab: TabId) {
        if self.find.as_ref().is_some_and(|f| f.tab == tab) {
            self.close_find();
        }
    }

    /// Barre fermée : surlignage retiré, la page reprend le focus.
    pub(super) fn close_find(&mut self) {
        let Some(open) = self.find.take() else { return };
        if let Some(t) = self.tabs.get(open.tab) {
            webview2::find_stop(&t.view);
            let _ = t.view.focus();
        }
        self.layout();
        self.push_state();
    }
}
