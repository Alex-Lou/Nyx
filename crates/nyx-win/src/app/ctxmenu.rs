//! Menu du clic droit de Nyx (à la place de celui d'Edge). Modèle pur dans
//! `crate::ctxmenu` ; ici, l'affichage (chrome agrandi et découpé au
//! rectangle du menu, comme le menu ⋮) et l'exécution sur le thread UI.

use super::App;
use crate::ctxmenu::{self, CtxCmd, CtxView, EngineItem, Target};
use crate::tabs::TabId;
use crate::webview2;

/// Menu ouvert.
pub(super) struct Open {
    tab: TabId,
    target: Target,
    pub(super) view: CtxView,
}

impl App {
    /// Clic droit dans un onglet (`x`, `y` : pixels physiques relatifs à
    /// l'onglet). Onglet caché, panneau ouvert : rien (le menu d'Edge
    /// reste coupé).
    pub(super) fn on_context_menu(&mut self, tab: TabId, x: i32, y: i32, target: Target, engine: Vec<EngineItem>) {
        let visible = self.tabs.active_id() == Some(tab) && self.overlay.is_none() && !self.in_fullscreen();
        let Some(t) = self.tabs.get(tab).filter(|_| visible && self.vault.is_some()) else {
            if let Some(t) = self.tabs.get(tab) {
                t.view.answer_ctx(None);
            }
            return;
        };
        let items = ctxmenu::entries(&target, &engine, t.can_go_back, t.can_go_forward);
        let size = self.window_size();
        let scale = self.window.scale_factor().max(0.1);
        let top = self.content_bounds_top();
        let (px, py) = (f64::from(x) / scale, top + f64::from(y) / scale);
        let (px, py) = ctxmenu::place(px, py, ctxmenu::height(&items), size.width, size.height);
        self.next_ctx = self.next_ctx.wrapping_add(1).max(1);
        let view = CtxView { id: self.next_ctx, x: px, y: py, items };
        self.set_menu(false);
        self.ctx = Some(Open { tab, target, view });
        self.layout();
        // Le chrome prend le focus : un clic dans la page (perte du focus)
        // referme le menu.
        let _ = self.chrome.focus();
        self.push_state();
    }

    /// Haut de la zone des onglets (px CSS).
    fn content_bounds_top(&self) -> f64 {
        self.chrome_height().min(self.window_size().height)
    }

    /// Rectangle du menu ouvert (découpe du chrome).
    pub(super) fn ctx_rect(&self) -> Option<(f64, f64, f64, f64)> {
        self.ctx.as_ref().map(|c| ctxmenu::rect(&c.view, self.window_size().width))
    }

    /// Ferme le menu sans rien exécuter (Échap, clic à côté, onglet changé).
    pub(super) fn ctx_close(&mut self) {
        let Some(open) = self.ctx.take() else { return };
        if let Some(t) = self.tabs.get(open.tab) {
            t.view.answer_ctx(None);
        }
        self.layout();
        self.push_state();
    }

    /// Entrée choisie.
    pub(super) fn on_ctx_item(&mut self, id: u32, cmd: CtxCmd) {
        if self.ctx.as_ref().is_none_or(|c| c.view.id != id || !c.view.items.iter().any(|e| e.cmd == cmd && e.enabled)) {
            return self.ctx_close();
        }
        let Some(open) = self.ctx.take() else { return };
        self.layout();
        self.push_state();
        let Some(t) = self.tabs.get(open.tab) else { return };
        let _ = t.view.focus();
        // Commande du moteur (copier, coller, enregistrer l'image…).
        if let Some(name) = cmd.engine_name() {
            return t.view.answer_ctx(Some(name));
        }
        t.view.answer_ctx(None);
        match cmd {
            CtxCmd::Back => webview2::go_back(&t.view),
            CtxCmd::Forward => webview2::go_forward(&t.view),
            CtxCmd::Reload => {
                let _ = t.view.reload();
            }
            // Même chemin qu'un lien `target=_blank` : onglet privé si
            // l'onglet d'origine l'est, NyxGuard au chargement.
            CtxCmd::OpenLinkTab => self.ctx_open_tab(open.tab, &open.target.link),
            CtxCmd::Search => {
                let text = ctxmenu::search_text(&open.target.selection);
                if !text.is_empty() {
                    let url = self.settings.borrow().search_engine.search_url(&text);
                    self.ctx_open_tab(open.tab, &url);
                }
            }
            _ => {}
        }
    }

    fn ctx_open_tab(&mut self, from: TabId, url: &str) {
        if url.is_empty() {
            return;
        }
        let private = self.is_private(from);
        if self.open_tab_kind(url, true, private).is_err() {
            self.toast("Impossible d'ouvrir un onglet");
        }
    }
}
