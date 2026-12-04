//! NyxGuard côté application (thread UI) : site malveillant bloqué,
//! dialogues JS admis, « Autoriser ce site ». Les décisions sont prises
//! avant (`crate::guard`, `nyx_core::guard_api`) ; ici, seulement l'affichage
//! dans la barre du chrome et la liste locale des sites autorisés.

use std::borrow::Cow;

use nyx_core::{guard_api, url};

use super::{guard_allowlist_path, App, PendingKind};
use crate::guard::{self, dialog_prompt, DialogKind};
use crate::ipc::PromptView;
use crate::tabs::TabId;

impl App {
    /// Navigation vers un site malveillant annulée : la page reste ;
    /// « Rester ici » (défaut) / « Continuer quand même » (cet hôte).
    pub(super) fn on_guard_malware(&mut self, tab: TabId, target: String) {
        if self.vault.is_none() || self.tabs.get(tab).is_none() {
            return;
        }
        let host = url::host_of(&target).map(|h| h.into_owned()).unwrap_or_default();
        let text = format!(
            "Site dangereux bloqué : la page voulait vous emmener sur {host}, connu pour diffuser des logiciels malveillants ou des arnaques. Vous êtes resté sur votre page."
        );
        let view = PromptView {
            id: 0,
            text,
            yes: Cow::Borrowed("Continuer quand même"),
            no: Some(Cow::Borrowed("Rester ici")),
            input: None,
        };
        self.ask(view, PendingKind::Malware { tab, url: target });
    }

    /// Dialogue JS admis par NyxGuard. Montré dans la barre si l'onglet est
    /// affiché et qu'aucun autre dialogue n'attend (il passe devant une
    /// autre question) ; sinon tu (réponse par défaut, comme un dialogue
    /// refusé).
    pub(super) fn on_guard_dialog(&mut self, tab: TabId, kind: DialogKind, frame: &str, message: String, default: String) {
        let Some(t) = self.tabs.get(tab) else { return };
        let visible = self.tabs.active_id() == Some(tab) && self.overlay.is_none();
        let busy = self.prompt.as_ref().is_some_and(|p| matches!(p.kind, PendingKind::Dialog { .. }));
        if !visible || busy {
            t.view.answer_dialog(kind.muted_accepts(), None);
            return;
        }
        let origin = url::origin_of(frame).unwrap_or_default();
        self.ask(dialog_prompt(kind, &origin, &message, &default), PendingKind::Dialog { tab });
    }

    /// « Autoriser ce site » / « Réactiver NyxGuard » : liste locale mise à
    /// jour, puis rechargement de la page.
    pub(super) fn toggle_guard_allow(&mut self, id: TabId) {
        let Some(tab) = self.tabs.get(id) else { return };
        let Some((text, host, allowed)) = guard::toggle_allow(&self.guard_allow, &tab.url) else { return };
        if let Some(path) = guard_allowlist_path() {
            let saved = path.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
                && std::fs::write(&path, &text).is_ok();
            if !saved {
                self.toast("Liste des sites autorisés non enregistrée");
            }
        }
        guard_api::set_allowlist(&text);
        self.guard_allow = text;
        let _ = tab.view.reload();
        self.toast(&if allowed { format!("NyxGuard désactivé sur {host}") } else { format!("NyxGuard réactivé sur {host}") });
    }
}
