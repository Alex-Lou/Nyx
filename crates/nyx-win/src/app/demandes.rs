//! Demandes des sites posées par Nyx (jamais par Edge) : autorisations,
//! identifiant, application externe, notifications. Textes purs dans
//! `crate::demandes` ; ici, la question sous la barre et la réponse rendue
//! à l'onglet (thread UI).

use std::borrow::Cow;

use super::{App, PendingKind};
use crate::demandes::{self, Ask};
use crate::ipc::PromptView;
use crate::secret::Secret;
use crate::tabs::TabId;

impl App {
    /// Autorisation demandée par un site (`kind` :
    /// `COREWEBVIEW2_PERMISSION_KIND`). Réponse de la session déjà donnée
    /// pour cette origine : rendue aussitôt. Onglet caché, coffre fermé,
    /// panneau ouvert : refusée (le site pourra redemander).
    pub(super) fn on_site_permission(&mut self, tab: TabId, uri: &str, kind: i32) {
        let Some(t) = self.tabs.get(tab) else { return };
        let Some(ask) = demandes::ask_of(kind) else {
            t.view.answer_permission(false);
            return;
        };
        // Mémoire de la session, jamais pour un onglet privé.
        let key = if self.is_private(tab) { None } else { demandes::memory_key(uri) };
        if let Some(&allow) = key.as_ref().and_then(|k| self.site_perms.get(&(k.clone(), ask))) {
            t.view.answer_permission(allow);
            return;
        }
        let visible = self.vault.is_some() && self.tabs.active_id() == Some(tab) && self.overlay.is_none();
        if !visible {
            t.view.answer_permission(false);
            return;
        }
        let view = PromptView {
            id: 0,
            text: demandes::permission_text(ask, uri),
            yes: Cow::Borrowed(demandes::ALLOW),
            no: Some(Cow::Borrowed(demandes::DENY)),
            input: None,
            login: false,
        };
        // Demande précédente du même onglet : déjà refusée par l'onglet
        // (une seule retenue à la fois), sa question est simplement remplacée.
        self.forget_site_prompt(tab, false);
        self.ask(view, PendingKind::Permission { tab, key, ask });
    }

    /// Réponse à la question d'autorisation (retenue pour la session).
    pub(super) fn answer_site_permission(&mut self, tab: TabId, key: Option<String>, ask: Ask, allow: bool) {
        if let Some(key) = key {
            self.site_perms.insert((key, ask), allow);
        }
        if let Some(t) = self.tabs.get(tab) {
            t.view.answer_permission(allow);
        }
    }

    /// Identifiant et mot de passe demandés par un site : deux champs sous
    /// la barre. Onglet caché ou panneau ouvert : annulé.
    pub(super) fn on_site_login(&mut self, tab: TabId, uri: &str) {
        let Some(t) = self.tabs.get(tab) else { return };
        let visible = self.vault.is_some() && self.tabs.active_id() == Some(tab) && self.overlay.is_none();
        if !visible {
            t.view.answer_login(None);
            return;
        }
        let view = PromptView {
            id: 0,
            text: demandes::login_text(uri),
            yes: Cow::Borrowed(demandes::SIGN_IN),
            no: Some(Cow::Borrowed("Annuler")),
            input: Some(String::new()),
            login: true,
        };
        self.forget_site_prompt(tab, true);
        self.ask(view, PendingKind::Login { tab });
    }

    /// Question d'une demande précédente de cet onglet retirée sans
    /// réponse : l'onglet a déjà clos cette demande en recevant la
    /// nouvelle ; y répondre toucherait la nouvelle.
    fn forget_site_prompt(&mut self, tab: TabId, login: bool) {
        let same = self.prompt.as_ref().is_some_and(|p| match p.kind {
            PendingKind::Permission { tab: t, .. } => !login && t == tab,
            PendingKind::Login { tab: t } => login && t == tab,
            _ => false,
        });
        if same {
            self.prompt = None;
        }
    }

    /// Réponse à la question d'identifiant (`yes` faux : annulé).
    pub(super) fn answer_site_login(&mut self, tab: TabId, yes: bool, user: Option<String>, pass: Secret) {
        let Some(t) = self.tabs.get(tab) else { return };
        if !yes {
            return t.view.answer_login(None);
        }
        let user: String = user.unwrap_or_default().chars().take(demandes::MAX_LOGIN).collect();
        let pass: String = pass.expose().chars().take(demandes::MAX_LOGIN).collect();
        t.view.answer_login(Some((&user, &pass)));
    }

    /// Petite info d'un site : notification (tout onglet), application
    /// externe refusée (onglet affiché seulement).
    pub(super) fn on_site_notice(&self, tab: TabId, title: &str, text: &str) {
        // Notification (titre) : quel que soit l'onglet ; le reste : onglet affiché.
        if self.vault.is_none() || (title.is_empty() && self.tabs.active_id() != Some(tab)) {
            return;
        }
        let view = crate::messages::ToastView { title, text, details: "" };
        let _ = self.chrome.evaluate_script(&crate::messages::toast_script(&view));
    }
}
