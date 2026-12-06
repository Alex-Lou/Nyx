//! Adresses, sauvegarde du coffre et « Envoyer à un appareil » côté
//! fenêtre Windows. Décisions : `nyx_core::address_autofill`,
//! `vault::backup`, `nyx_sync::SyncEngine::send_tab` ; textes et actions :
//! `crate::coffre` (pur, testé). Ici : questions sous la barre, panneau de
//! phrase de passe (chrome, origine `nyxui`), sélecteurs de fichier, et
//! Argon2id sur un thread dédié (l'interface ne gèle jamais).

use std::borrow::Cow;

use nyx_core::address_autofill::{self as policy, AddressValues, FieldDesc, Message};
use vault::backup;
use vault::Address;

use super::{App, PendingKind, UserEvent};
use crate::coffre::{self as ui, CoffreOp};
use crate::ipc::{BackupMode, Overlay, PromptView};
use crate::nav;
use crate::secret::Secret;
use crate::sync_service::Cmd;
use crate::tabs::TabId;
use crate::{adblock, store};

/// État propre à ces fonctions (une sauvegarde à la fois).
#[derive(Default)]
pub(super) struct State {
    /// Export demandé : inclure l'historique.
    export_history: bool,
    /// Fichier à restaurer, lu, en attente de sa phrase de passe.
    restore_file: Option<Vec<u8>>,
    /// Argon2id en cours sur un thread.
    busy: bool,
}

/// Résultat d'un calcul lent (thread dédié).
pub enum CoffreEvent {
    /// Sauvegarde chiffrée, à enregistrer.
    Sealed(Result<Vec<u8>, String>),
    /// Sauvegarde déchiffrée, à fusionner.
    Opened(Result<backup::Opened, String>),
}

impl std::fmt::Debug for CoffreEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Sealed(_) => "CoffreEvent::Sealed",
            Self::Opened(_) => "CoffreEvent::Opened",
        })
    }
}

/// Question en attente sous la barre.
pub(super) enum Ask {
    /// « Remplir avec : … ? » — adresses proposées une à une.
    Fill { tab: TabId, url: String, fields: Vec<FieldDesc>, choices: Vec<(String, String)>, index: usize },
    /// « Enregistrer cette adresse ? ».
    SaveAddress(AddressValues),
    /// « Envoyer « titre » à … ? » — appareils proposés un à un.
    Send { url: String, title: String, peers: Vec<(String, String)>, index: usize },
    /// « Onglet reçu de … » (Ouvrir / Ignorer).
    Received { id: String },
}

fn values_of(a: &Address) -> AddressValues {
    AddressValues {
        name: a.name.clone(),
        street: a.street.clone(),
        postal_code: a.postal_code.clone(),
        city: a.city.clone(),
        country: a.country.clone(),
        phone: a.phone.clone(),
        email: a.email.clone(),
    }
}

impl App {
    // ── Réglages : actions `nyx://coffre/…` ─────────────────────────────

    /// Section des réglages (adresses + sauvegarde), rendue avec le coffre.
    pub(super) fn coffre_section(&self) -> String {
        let Some(vault) = &self.vault else { return String::new() };
        let offer = vault.setting(policy::OFFER_SAVE_SETTING).ok().flatten().as_deref() != Some("0");
        ui::section_html(&vault.list_addresses().unwrap_or_default(), offer)
    }

    pub(super) fn on_coffre_action(&mut self, op: CoffreOp) {
        let Some(vault) = &self.vault else { return };
        match op {
            CoffreOp::SaveAddress(a) => {
                let text = match vault.save_address(&a) {
                    Ok(_) => "Adresse enregistrée".to_string(),
                    Err(e) => format!("Enregistrement impossible : {e:#}"),
                };
                self.toast(&text);
                self.reload_pages(&["nyx://settings"]);
            }
            CoffreOp::DeleteAddress(uuid) => {
                if vault.delete_address(&uuid).unwrap_or(false) {
                    self.toast("Adresse supprimée");
                }
                self.reload_pages(&["nyx://settings"]);
            }
            CoffreOp::OfferSave(on) => {
                let _ = vault.set_setting(policy::OFFER_SAVE_SETTING, if on { "1" } else { "0" });
            }
            CoffreOp::Export { history } => {
                if self.coffre.busy {
                    return self.toast("Sauvegarde en cours, patientez");
                }
                self.coffre.export_history = history;
                self.set_overlay(Some(Overlay::Backup { mode: BackupMode::Export, error: String::new() }));
            }
            CoffreOp::Restore => {
                if self.coffre.busy {
                    return self.toast("Sauvegarde en cours, patientez");
                }
                let Some(path) = crate::file_dialog::pick_backup(&self.window) else { return };
                match read_bounded(&path) {
                    Ok(bytes) => {
                        self.coffre.restore_file = Some(bytes);
                        self.set_overlay(Some(Overlay::Backup { mode: BackupMode::Restore, error: String::new() }));
                    }
                    Err(e) => self.toast(&e),
                }
            }
        }
    }

    /// Phrase de passe saisie dans le chrome (panneau ouvert seulement).
    pub(super) fn on_backup_passphrase(&mut self, passphrase: Secret, confirm: Secret) {
        let Some(Overlay::Backup { mode, .. }) = &self.overlay else { return };
        let mode = *mode;
        if self.vault.is_none() || self.coffre.busy {
            return;
        }
        let pass = passphrase.to_passphrase();
        let proxy = self.proxy.clone();
        match mode {
            BackupMode::Export => {
                if let Err(e) = backup::check_passphrase(pass.expose(), confirm.expose()) {
                    return self.overlay_backup_error(&e.to_string());
                }
                let conf = confirm.to_passphrase();
                let prepared = match self.vault.as_ref().map(|v| backup::prepare(v, self.coffre.export_history)) {
                    Some(Ok(p)) => p,
                    Some(Err(e)) => return self.overlay_backup_error(&e.to_string()),
                    None => return,
                };
                self.start_slow("Chiffrement de la sauvegarde…", move || {
                    let r = backup::seal_prepared(prepared, pass.expose(), conf.expose()).map_err(|e| e.to_string());
                    let _ = proxy.send_event(UserEvent::Coffre(CoffreEvent::Sealed(r)));
                });
            }
            BackupMode::Restore => {
                let Some(file) = self.coffre.restore_file.take() else { return self.set_overlay(None) };
                self.start_slow("Déchiffrement de la sauvegarde…", move || {
                    let r = backup::open(&file, pass.expose()).map_err(|e| e.to_string());
                    let _ = proxy.send_event(UserEvent::Coffre(CoffreEvent::Opened(r)));
                });
            }
        }
    }

    fn overlay_backup_error(&mut self, message: &str) {
        if let Some(o) = &mut self.overlay {
            o.set_error(message);
        }
        self.last_state = None;
        self.push_state();
    }

    /// Ferme le panneau et lance `work` (Argon2id) sur un thread.
    fn start_slow(&mut self, notice: &str, work: impl FnOnce() + Send + 'static) {
        self.coffre.busy = true;
        self.set_overlay(None);
        self.toast(notice);
        if std::thread::Builder::new().name("nyx-sauvegarde".into()).spawn(work).is_err() {
            self.coffre.busy = false;
            self.toast_error("La sauvegarde n'a pas pu démarrer. Réessaie dans un instant.", "fil « nyx-sauvegarde » non créé");
        }
    }

    pub(super) fn on_coffre_event(&mut self, event: CoffreEvent) {
        self.coffre.busy = false;
        match event {
            CoffreEvent::Sealed(Err(e)) | CoffreEvent::Opened(Err(e)) => self.toast(&e),
            CoffreEvent::Sealed(Ok(bytes)) => {
                let name = backup::file_name_today();
                let Some(path) = crate::file_dialog::save_backup(&self.window, &name) else { return };
                match std::fs::write(&path, &bytes) {
                    Ok(()) => self.toast(&format!("Sauvegarde enregistrée : {}", path.display())),
                    Err(e) => self.toast_error(
                        "La sauvegarde n'a pas pu être enregistrée ici. Choisis un autre dossier.",
                        &format!("écriture de {} : {e}", path.display()),
                    ),
                }
            }
            CoffreEvent::Opened(Ok(opened)) => {
                let Some(vault) = &self.vault else { return };
                let text = match backup::apply(vault, opened) {
                    Ok(r) => {
                        // Données fusionnées : favoris et réglages relus.
                        store::load_settings(&self.settings, vault, adblock::guard());
                        store::load_bookmarks(&self.bookmarks, vault);
                        r.message()
                    }
                    Err(e) => e.to_string(),
                };
                self.reload_pages(&["nyx://settings", "nyx://bookmarks", "nyx://history"]);
                self.last_state = None;
                self.push_state();
                self.ask(
                    PromptView { id: 0, text, yes: Cow::Borrowed("OK"), no: None, input: None, login: false },
                    PendingKind::Coffre(Ask::Received { id: String::new() }),
                );
            }
        }
    }

    // ── Adresses dans les pages ─────────────────────────────────────────

    /// Message du pont d'adresses d'un onglet (émetteur = URL fournie par
    /// WebView2). Contexte revalidé : page de l'onglet, https, non interne,
    /// hors navigation privée.
    pub(super) fn on_address_message(&mut self, tab: TabId, source: String, msg: Message) {
        let Some(vault) = &self.vault else { return };
        let Some(url) = self.tabs.get(tab).map(|t| t.url.clone()) else { return };
        let private = self.settings.borrow().private_mode;
        if nav::is_internal(&url) || nav::is_internal(&source) || !policy::allowed(&url, &source, private) {
            return;
        }
        match msg {
            Message::Focus { fields } => {
                if self.prompt.is_some() || !policy::detect(&fields).is_address_form {
                    return;
                }
                let choices: Vec<(String, String)> = vault
                    .list_addresses()
                    .unwrap_or_default()
                    .iter()
                    .take(8)
                    .map(|a| (a.uuid.clone(), policy::suggestion_label(&a.label, &a.street, &a.city)))
                    .collect();
                if choices.is_empty() {
                    return;
                }
                self.ask_fill(Ask::Fill { tab, url, fields, choices, index: 0 });
            }
            Message::Submit { fields } => {
                if vault.setting(policy::OFFER_SAVE_SETTING).ok().flatten().as_deref() == Some("0") {
                    return;
                }
                let Some(v) = policy::from_submission(&fields) else { return };
                let candidate =
                    Address { name: v.name.clone(), street: v.street.clone(), postal_code: v.postal_code.clone(), city: v.city.clone(), ..Address::default() }
                        .normalized();
                if vault.list_addresses().unwrap_or_default().iter().any(|a| a.same_place(&candidate)) {
                    return;
                }
                self.ask(PromptView::yes_no(0, policy::save_question(&v)), PendingKind::Coffre(Ask::SaveAddress(v)));
            }
        }
    }

    fn ask_fill(&mut self, ask: Ask) {
        let Ask::Fill { choices, index, .. } = &ask else { return };
        let Some((_, label)) = choices.get(*index) else { return };
        let view = PromptView {
            id: 0,
            text: ui::fill_question(label),
            yes: Cow::Borrowed("Remplir"),
            no: Some(Cow::Borrowed(ui::next_label(index + 1 < choices.len(), "Autre adresse"))),
            input: None,
            login: false,
        };
        self.ask(view, PendingKind::Coffre(ask));
    }

    // ── Envoyer à un appareil ───────────────────────────────────────────

    /// Menu ⋮ « Envoyer à… » : appareils liés actifs proposés un à un.
    pub(super) fn send_tab_menu(&mut self, tab: TabId) {
        let (Some(vault), Some(t)) = (&self.vault, self.tabs.get(tab)) else { return };
        let me = vault.device_id().to_string();
        let peers: Vec<(String, String)> = nyx_sync::Profile::load(vault)
            .ok()
            .flatten()
            .map(|p| p.active().filter(|d| d.device_id != me).map(|d| (d.device_id.clone(), d.name.clone())).collect())
            .unwrap_or_default();
        if peers.is_empty() {
            return self.toast("Aucun appareil lié : associez-en un dans Paramètres › Appareils liés");
        }
        let ask = Ask::Send { url: t.url.clone(), title: t.title.clone(), peers, index: 0 };
        self.ask_send(ask);
    }

    fn ask_send(&mut self, ask: Ask) {
        let Ask::Send { title, peers, index, .. } = &ask else { return };
        let Some((_, name)) = peers.get(*index) else { return };
        let view = PromptView {
            id: 0,
            text: ui::send_question(title, name),
            yes: Cow::Borrowed("Envoyer"),
            no: Some(Cow::Borrowed(ui::next_label(index + 1 < peers.len(), "Autre appareil"))),
            input: None,
            login: false,
        };
        self.ask(view, PendingKind::Coffre(ask));
    }

    fn send_tab_to(&mut self, url: &str, title: &str, device: &str, name: &str) {
        let Some(vault) = &self.vault else { return };
        let result = nyx_sync::SyncEngine::open(vault).and_then(|e| e.send_tab(device, url, title));
        match result {
            Ok(_) => {
                self.toast(&format!("Envoi à {name} : l'onglet part à la prochaine synchronisation"));
                // Tout de suite si l'appareil est joignable.
                self.send_sync(Cmd::SyncNow);
            }
            Err(e) => self.toast(&format!("Envoi impossible : {}", nyx_sync::user_message(&e))),
        }
    }

    /// Après une synchronisation : signale les onglets reçus (un à la fois,
    /// jamais ouverts sans « Ouvrir »).
    pub(super) fn check_received_tabs(&mut self) {
        let Some(vault) = &self.vault else { return };
        let fresh = vault.tab_inbox_take_unseen().unwrap_or_default();
        if fresh.is_empty() || self.prompt.is_some() {
            return;
        }
        self.show_next_received();
    }

    fn show_next_received(&mut self) {
        let Some(vault) = &self.vault else { return };
        let Some(r) = vault.tab_inbox().unwrap_or_default().into_iter().next() else { return };
        let view = PromptView {
            id: 0,
            text: ui::received_text(&r.from_name, &r.title, &r.url),
            yes: Cow::Borrowed("Ouvrir"),
            no: Some(Cow::Borrowed("Ignorer")),
            input: None,
            login: false,
        };
        self.ask(view, PendingKind::Coffre(Ask::Received { id: r.id }));
    }

    // ── Réponses ────────────────────────────────────────────────────────

    pub(super) fn on_coffre_answer(&mut self, ask: Ask, yes: bool) {
        match ask {
            Ask::Fill { tab, url, fields, choices, index } => {
                if !yes {
                    if index + 1 < choices.len() {
                        self.ask_fill(Ask::Fill { tab, url, fields, choices, index: index + 1 });
                    }
                    return;
                }
                let (Some(vault), Some(t)) = (&self.vault, self.tabs.get(tab)) else { return };
                // L'onglet a changé de page entre-temps : rien.
                if t.url != url {
                    return;
                }
                let Some(a) = choices.get(index).and_then(|(uuid, _)| vault.address(uuid).ok().flatten()) else { return };
                let items = policy::fill_items(&fields, &values_of(&a));
                if let Some(js) = policy::fill_script(&url, &items) {
                    let _ = t.view.evaluate_script(&js);
                }
            }
            Ask::SaveAddress(v) => {
                let Some(vault) = &self.vault else { return };
                if !yes {
                    return;
                }
                let a = Address {
                    label: v.city.clone(),
                    name: v.name,
                    street: v.street,
                    postal_code: v.postal_code,
                    city: v.city,
                    country: v.country,
                    phone: v.phone,
                    email: v.email,
                    ..Address::default()
                };
                let text = if vault.save_address(&a).is_ok() { "Adresse enregistrée" } else { "Enregistrement impossible" };
                self.toast(text);
            }
            Ask::Send { url, title, peers, index } => {
                if yes {
                    if let Some((id, name)) = peers.get(index) {
                        self.send_tab_to(&url, &title, id, name);
                    }
                } else if index + 1 < peers.len() {
                    self.ask_send(Ask::Send { url, title, peers, index: index + 1 });
                }
            }
            Ask::Received { id } => {
                if id.is_empty() {
                    return; // simple « OK » (bilan de restauration)
                }
                let Some(vault) = &self.vault else { return };
                let taken = vault.tab_inbox_take(&id).ok().flatten();
                if yes {
                    // Ouvert comme un lien : navigation revalidée par NyxGuard.
                    if let Some(t) = taken.filter(|t| vault::tab_queue::valid_tab_url(&t.url)) {
                        if self.open_tab(&t.url, true).is_err() {
                            self.toast("Impossible d'ouvrir un onglet");
                        }
                    }
                }
                self.show_next_received();
            }
        }
    }
}

/// Lit une sauvegarde (taille bornée).
fn read_bounded(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let len = std::fs::metadata(path).map_err(|e| format!("Lecture impossible : {e}"))?.len();
    if len > backup::MAX_FILE_BYTES as u64 {
        return Err("Fichier trop volumineux pour une sauvegarde Nyx".into());
    }
    std::fs::read(path).map_err(|e| format!("Lecture impossible : {e}"))
}
