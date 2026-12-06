//! NyxGuard côté application (thread UI) : site dangereux bloqué (barre du
//! chrome par-dessus la page), dialogues JS admis, téléchargements
//! retenus, « Autoriser ce site », pays bloqués. Les décisions sont prises
//! avant (`crate::guard`, `nyx_core::guard_api`) ; ici, seulement
//! l'affichage dans la barre du chrome et les listes locales.

use std::borrow::Cow;

use nyx_core::{guard_api, url};

use super::{blocked_tlds_path, guard_allowlist_path, App, PendingKind};
use crate::guard::{self, dialog_prompt, download_prompt, DialogKind};
use crate::ipc::PromptView;
use crate::tabs::TabId;

impl App {
    /// Navigation vers un site dangereux annulée (malveillance, hameçonnage,
    /// sosie — adresse réelle et caractères trompeurs entre crochets —, IP
    /// brute) : la page reste ; « Rester ici » (défaut) / « Continuer quand
    /// même » (cet hôte).
    pub(super) fn on_guard_malware(&mut self, tab: TabId, target: String, kind: &str) {
        if self.vault.is_none() || self.tabs.get(tab).is_none() {
            return;
        }
        let text = guard_api::alert_text(&target, kind);
        let view = PromptView {
            id: 0,
            text,
            yes: Cow::Borrowed("Continuer quand même"),
            no: Some(Cow::Borrowed("Rester ici")),
            input: None,
            login: false,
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
        // Anti-empreinte : coupé / rétabli sur ce site dans chaque onglet.
        for t in self.tabs.iter() {
            t.view.refresh_fp();
        }
        let _ = tab.view.reload();
        self.toast(&if allowed { format!("NyxGuard désactivé sur {host}") } else { format!("NyxGuard réactivé sur {host}") });
    }

    /// Téléchargement d'un exécutable / script retenu : « Télécharger quand
    /// même » / « Annuler » dans la barre. Onglet caché ou alerte illisible :
    /// annulé.
    pub(super) fn on_guard_download(&mut self, tab: TabId, alert: &str) {
        let Some(t) = self.tabs.get(tab) else { return };
        let Some(view) = download_prompt(alert) else {
            t.view.answer_download(false);
            return;
        };
        if self.vault.is_none() || self.tabs.active_id() != Some(tab) {
            t.view.answer_download(false);
            self.toast("Téléchargement annulé (onglet en arrière-plan)");
            return;
        }
        self.ask(view, PendingKind::Download { tab });
    }

    /// « Continuer quand même » / « Continuer en HTTP » depuis la page
    /// d'alerte pleine page.
    pub(super) fn guard_proceed(&mut self, tab: TabId, target: &str, http: bool) {
        let Some(t) = self.tabs.get(tab) else { return };
        if http {
            guard_api::https_allow(target);
        }
        t.view.proceed(target);
    }

    /// Réglages › Pays bloqués : case cochée / décochée, ou présélection.
    pub(super) fn set_blocked_tld(&mut self, tld: Option<(&str, bool)>) {
        let text = match tld {
            Some((tld, on)) => guard_api::set_blocked_tld(tld, on),
            None => {
                let text = guard_api::default_blocked_tlds();
                guard_api::set_blocked_tlds(&text);
                text
            }
        };
        if let Some(path) = blocked_tlds_path() {
            let saved = path.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
                && std::fs::write(&path, &text).is_ok();
            if !saved {
                self.toast("Pays bloqués non enregistrés");
            }
        }
    }
}
