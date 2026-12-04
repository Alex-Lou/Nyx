//! « Adresses », « Sauvegarde du coffre », « Envoyer à un appareil » côté
//! Android — helpers Rust **purs** (testés sur l'hôte), appelés par
//! `jni_exports::coffre` (`io.nyx.browser.NyxCoffre`). Les décisions
//! viennent de `nyx_core::address_autofill`, `vault::backup` et
//! `nyx_sync::SyncEngine::send_tab` ; ici on ne fait que les brancher sur
//! le coffre de la session et produire du JSON pour Kotlin.
//!
//! Messages du pont d'adresses : n'importe quelle page peut poster
//! n'importe quoi. Chaque message est revalidé contre l'origine de
//! l'émetteur (fournie par la WebView) ET l'URL principale de l'onglet ;
//! le remplissage n'a lieu qu'après un appui (Kotlin appelle
//! [`Session::address_fill`] depuis le choix de l'utilisateur).

use nyx_core::address_autofill::{self as policy, AddressValues, Message};
use nyx_sync::{Profile, SyncEngine};
use serde_json::json;
use vault::backup::{self, BackupError};
use vault::Address;

use super::{Session, APP_ASSETS_HOST};

fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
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

fn internal(url: &str) -> bool {
    nyx_core::url::host_of(url).is_some_and(|h| h.eq_ignore_ascii_case(APP_ASSETS_HOST))
}

impl Session {
    // ── Adresses : écran « Adresses » ───────────────────────────────────

    /// `[{uuid, label, name, street, postal_code, city, country, phone, email}]`.
    pub fn addresses_json(&self) -> Result<String, String> {
        let list = self.vault()?.list_addresses().map_err(err)?;
        serde_json::to_string(&list).map_err(err)
    }

    /// Ajoute (`uuid` vide) ou modifie une adresse décrite en JSON (mêmes
    /// clés que [`Self::addresses_json`]) ; rend son uuid.
    pub fn address_save_json(&self, json: &str) -> Result<String, String> {
        if json.len() > 16 * 1024 {
            return Err("adresse trop longue".into());
        }
        let a: Address = serde_json::from_str(json).map_err(|_| "adresse illisible".to_string())?;
        self.vault()?.save_address(&a).map_err(err)
    }

    pub fn address_delete(&self, uuid: &str) -> Result<bool, String> {
        self.vault()?.delete_address(uuid).map_err(err)
    }

    /// Proposer d'enregistrer les adresses saisies (réglage, actif par défaut).
    pub fn address_offer_enabled(&self) -> bool {
        self.vault().ok().and_then(|v| v.setting(policy::OFFER_SAVE_SETTING).ok().flatten()).as_deref() != Some("0")
    }

    pub fn set_address_offer_enabled(&self, on: bool) -> Result<(), String> {
        self.set_setting(policy::OFFER_SAVE_SETTING, if on { "1" } else { "0" })
    }

    // ── Adresses : remplissage ──────────────────────────────────────────

    /// Message du pont accepté : contexte permis, page non interne.
    fn address_message(&self, source_origin: &str, top_url: &str, raw: &str, private: bool) -> Option<Message> {
        if !self.is_open() || internal(top_url) || !policy::allowed(top_url, source_origin, private) {
            return None;
        }
        policy::parse_message(raw)
    }

    /// Focus dans un formulaire : `{"suggestions":[{uuid, label}]}` si
    /// c'est un formulaire d'adresse et qu'il y a des adresses, sinon `""`.
    pub fn address_suggest(&self, source_origin: &str, top_url: &str, raw: &str, private: bool) -> String {
        let Some(Message::Focus { fields }) = self.address_message(source_origin, top_url, raw, private) else {
            return String::new();
        };
        if !policy::detect(&fields).is_address_form {
            return String::new();
        }
        let list = self.vault().ok().and_then(|v| v.list_addresses().ok()).unwrap_or_default();
        if list.is_empty() {
            return String::new();
        }
        let rows: Vec<_> = list
            .iter()
            .take(8)
            .map(|a| json!({ "uuid": a.uuid, "label": policy::suggestion_label(&a.label, &a.street, &a.city) }))
            .collect();
        json!({ "suggestions": rows }).to_string()
    }

    /// Choix de l'utilisateur : script de remplissage de l'adresse `uuid`
    /// dans le formulaire décrit par `raw` (`""` : rien à faire).
    pub fn address_fill(&self, top_url: &str, raw: &str, uuid: &str) -> String {
        if internal(top_url) {
            return String::new();
        }
        let Some(Message::Focus { fields }) = policy::parse_message(raw) else { return String::new() };
        let Some(a) = self.vault().ok().and_then(|v| v.address(uuid).ok().flatten()) else { return String::new() };
        let items = policy::fill_items(&fields, &values_of(&a));
        policy::fill_script(top_url, &items).unwrap_or_default()
    }

    /// Formulaire envoyé : `{"question"}` s'il faut proposer d'enregistrer
    /// l'adresse (réglage actif, adresse nouvelle), sinon `""`.
    pub fn address_offer(&self, source_origin: &str, top_url: &str, raw: &str, private: bool) -> String {
        if !self.address_offer_enabled() {
            return String::new();
        }
        let Some(Message::Submit { fields }) = self.address_message(source_origin, top_url, raw, private) else {
            return String::new();
        };
        let Some(v) = policy::from_submission(&fields) else { return String::new() };
        if self.known_address(&v) {
            return String::new();
        }
        json!({ "question": policy::save_question(&v) }).to_string()
    }

    fn known_address(&self, v: &AddressValues) -> bool {
        let candidate = Address {
            name: v.name.clone(),
            street: v.street.clone(),
            postal_code: v.postal_code.clone(),
            city: v.city.clone(),
            ..Address::default()
        }
        .normalized();
        let list = self.vault().ok().and_then(|vault| vault.list_addresses().ok()).unwrap_or_default();
        list.iter().any(|a| a.same_place(&candidate))
    }

    /// « Oui » : revalide le message (même hôte que la page) et enregistre
    /// l'adresse (étiquette = ville). `true` = enregistrée ou déjà connue.
    pub fn address_save_submitted(&self, top_url: &str, raw: &str) -> Result<bool, String> {
        let Some(origin) = nyx_core::url::origin_of(top_url) else { return Err("page refusée".into()) };
        let Some(Message::Submit { fields }) = self.address_message(&origin, top_url, raw, false) else {
            return Err("message refusé".into());
        };
        let v = policy::from_submission(&fields).ok_or("pas une adresse")?;
        if self.known_address(&v) {
            return Ok(true);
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
        self.vault()?.save_address(&a).map(|_| true).map_err(err)
    }

    // ── Sauvegarde du coffre ────────────────────────────────────────────

    /// Étape rapide (sous le verrou de session) : lecture du coffre.
    pub fn backup_prepare(&self, history: bool) -> Result<backup::Prepared, String> {
        backup::prepare(self.vault()?, history).map_err(|e| e.to_string())
    }

    /// Étape rapide de la restauration : fusion d'une sauvegarde déjà
    /// déchiffrée (voir [`backup_open`]) ; réglages réappliqués ensuite par
    /// l'appelant. Rend `{ok, message, applied}`.
    pub fn backup_apply(&self, opened: backup::Opened) -> String {
        let r = self.vault().map_err(BackupError::Failed).and_then(|v| backup::apply(v, opened));
        restore_json(r)
    }

    // ── Envoyer à un appareil ───────────────────────────────────────────

    /// Met l'onglet en attente pour `device_id` (appareil appairé actif,
    /// vérifié par `nyx-sync`). `""` = en attente, sinon message.
    pub fn tab_send(&self, device_id: &str, url: &str, title: &str) -> String {
        let r = (|| -> Result<(), String> {
            let vault = self.vault()?;
            if Profile::load(vault).ok().flatten().is_none() {
                return Err("Aucun appareil lié".into());
            }
            let engine = SyncEngine::open(vault).map_err(|e| nyx_sync::user_message(&e))?;
            engine.send_tab(device_id, url, title).map(|_| ()).map_err(|e| nyx_sync::user_message(&e))
        })();
        r.err().unwrap_or_default()
    }

    fn received_rows(list: Vec<vault::ReceivedTab>) -> String {
        let rows: Vec<_> = list
            .into_iter()
            .map(|t| json!({ "id": t.id, "from": t.from_name, "url": t.url, "title": t.title, "sentMs": t.sent_ms }))
            .collect();
        serde_json::Value::Array(rows).to_string()
    }

    /// Onglets reçus pas encore signalés (marqués signalés).
    pub fn tab_inbox_unseen_json(&self) -> String {
        let list = self.vault().ok().and_then(|v| v.tab_inbox_take_unseen().ok()).unwrap_or_default();
        Self::received_rows(list)
    }

    /// Tous les onglets reçus en attente d'ouverture.
    pub fn tab_inbox_json(&self) -> String {
        let list = self.vault().ok().and_then(|v| v.tab_inbox().ok()).unwrap_or_default();
        Self::received_rows(list)
    }

    /// Retire un onglet reçu et rend son URL (`""` si inconnu). L'appelant
    /// l'ouvre comme un lien externe (contrôles NyxGuard compris).
    pub fn tab_inbox_take(&self, id: &str) -> String {
        self.vault()
            .ok()
            .and_then(|v| v.tab_inbox_take(id).ok().flatten())
            .filter(|t| vault::tab_queue::valid_tab_url(&t.url))
            .map(|t| t.url)
            .unwrap_or_default()
    }

    pub fn tab_outbox_count(&self) -> usize {
        self.vault().ok().and_then(|v| v.tab_outbox_len().ok()).unwrap_or(0)
    }
}

/// Étape lente de la restauration (Argon2id), HORS verrou de session.
pub fn backup_open(file: &[u8], passphrase: &str) -> Result<backup::Opened, String> {
    backup::open(file, passphrase).map_err(|e| e.to_string())
}

/// Étape lente de l'export (Argon2id), HORS verrou de session.
pub fn backup_seal(prepared: backup::Prepared, passphrase: &str, confirm: &str) -> Result<Vec<u8>, String> {
    backup::seal_prepared(prepared, passphrase, confirm).map_err(|e| e.to_string())
}

/// `""` si la phrase de passe d'export convient, sinon le message.
pub fn backup_check(passphrase: &str, confirm: &str) -> String {
    backup::check_passphrase(passphrase, confirm).err().map(|e| e.to_string()).unwrap_or_default()
}

/// Bilan de restauration en JSON pour Kotlin.
pub fn restore_json(r: Result<backup::RestoreReport, BackupError>) -> String {
    match r {
        Ok(r) => json!({ "ok": true, "message": r.message(), "applied": r.applied() }).to_string(),
        Err(e) => json!({ "ok": false, "message": e.to_string(), "applied": 0 }).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{open_session, TempDir};
    use super::*;

    const PAGE: &str = "https://shop.example/checkout";
    const ORIGIN: &str = "https://shop.example";

    fn focus() -> String {
        json!({"nyx":"address","kind":"focus","fields":[
            {"ac":"address-line1","name":"a1","id":"","label":"","type":"text"},
            {"ac":"postal-code","name":"zip","id":"","label":"","type":"text"},
            {"ac":"address-level2","name":"city","id":"","label":"","type":"text"}
        ]})
        .to_string()
    }

    fn submit() -> String {
        json!({"nyx":"address","kind":"submit","fields":[
            {"name":"address","type":"text","value":"3 rue Neuve"},
            {"name":"zip","type":"text","value":"69001"},
            {"name":"city","type":"text","value":"Lyon"}
        ]})
        .to_string()
    }

    #[test]
    fn crud_json() {
        let tmp = TempDir::new("coffre_crud");
        let s = open_session(&tmp);
        assert_eq!(s.addresses_json().unwrap(), "[]");
        let uuid = s.address_save_json(r#"{"label":"Maison","street":"12 rue des Lilas","city":"Paris"}"#).unwrap();
        let list: serde_json::Value = serde_json::from_str(&s.addresses_json().unwrap()).unwrap();
        assert_eq!(list[0]["uuid"], uuid.as_str());
        assert_eq!(list[0]["postal_code"], "");
        assert!(s.address_save_json("pas du json").is_err());
        assert!(s.address_save_json(r#"{"label":"vide"}"#).is_err());
        assert!(s.address_delete(&uuid).unwrap());
        assert_eq!(s.addresses_json().unwrap(), "[]");
    }

    #[test]
    fn suggestion_puis_remplissage_seulement_sur_choix() {
        let tmp = TempDir::new("coffre_fill");
        let s = open_session(&tmp);
        assert_eq!(s.address_suggest(ORIGIN, PAGE, &focus(), false), "", "aucune adresse");
        let uuid = s
            .address_save_json(r#"{"label":"Maison","street":"12 rue des Lilas","postal_code":"75011","city":"Paris"}"#)
            .unwrap();
        let sug: serde_json::Value = serde_json::from_str(&s.address_suggest(ORIGIN, PAGE, &focus(), false)).unwrap();
        assert_eq!(sug["suggestions"][0]["label"], "Maison — 12 rue des Lilas");
        // Contextes refusés.
        assert_eq!(s.address_suggest("https://evil.example", PAGE, &focus(), false), "");
        assert_eq!(s.address_suggest(ORIGIN, PAGE, &focus(), true), "", "privé");
        assert_eq!(s.address_suggest("http://shop.example", "http://shop.example/", &focus(), false), "");
        let login = json!({"nyx":"address","kind":"focus","fields":[{"name":"email","type":"email"}]}).to_string();
        assert_eq!(s.address_suggest(ORIGIN, PAGE, &login, false), "", "pas un formulaire d'adresse");
        // Remplissage.
        let js = s.address_fill(PAGE, &focus(), &uuid);
        assert!(js.contains("\"https://shop.example\"") && js.contains("75011") && js.contains("Paris"), "{js}");
        assert_eq!(s.address_fill(PAGE, &focus(), "inconnu"), "");
        assert_eq!(s.address_fill("https://appassets.androidplatform.net/x", &focus(), &uuid), "");
    }

    #[test]
    fn proposition_d_enregistrement_et_reglage() {
        let tmp = TempDir::new("coffre_offer");
        let s = open_session(&tmp);
        let offer: serde_json::Value = serde_json::from_str(&s.address_offer(ORIGIN, PAGE, &submit(), false)).unwrap();
        assert_eq!(offer["question"], "Enregistrer cette adresse ? 3 rue Neuve, 69001 Lyon");
        assert_eq!(s.address_offer(ORIGIN, PAGE, &submit(), true), "", "privé");
        assert!(s.address_save_submitted(PAGE, &submit()).unwrap());
        let list: serde_json::Value = serde_json::from_str(&s.addresses_json().unwrap()).unwrap();
        assert_eq!(list[0]["label"], "Lyon");
        assert_eq!(s.address_offer(ORIGIN, PAGE, &submit(), false), "", "déjà connue");
        assert!(s.address_save_submitted(PAGE, &submit()).unwrap(), "pas de doublon");
        assert_eq!(list.as_array().unwrap().len(), 1);
        assert!(s.address_save_submitted("http://shop.example/", &submit()).is_err());
        // Réglage coupé.
        assert!(s.address_offer_enabled());
        s.set_address_offer_enabled(false).unwrap();
        assert!(!s.address_offer_enabled());
        let other = submit().replace("3 rue Neuve", "5 rue Autre");
        assert_eq!(s.address_offer(ORIGIN, PAGE, &other, false), "");
    }

    #[test]
    fn sauvegarde_en_deux_temps() {
        let (ta, tb) = (TempDir::new("coffre_bak_a"), TempDir::new("coffre_bak_b"));
        let (a, b) = (open_session(&ta), open_session(&tb));
        a.address_save_json(r#"{"label":"Maison","city":"Paris"}"#).unwrap();
        assert!(!backup_check("court", "court").is_empty());
        assert_eq!(backup_check("une phrase assez longue", "une phrase assez longue"), "");
        let p = a.backup_prepare(true).unwrap();
        let file = backup_seal(p, "une phrase assez longue", "une phrase assez longue").unwrap();
        assert!(backup_open(&file, "mauvaise phrase !!").is_err());
        let json: serde_json::Value =
            serde_json::from_str(&b.backup_apply(backup_open(&file, "une phrase assez longue").unwrap())).unwrap();
        assert_eq!(json["ok"], true);
        assert!(json["message"].as_str().unwrap().contains("1 adresse(s)"));
        let bad: serde_json::Value = serde_json::from_str(&restore_json(Err(BackupError::NotABackup))).unwrap();
        assert_eq!(bad["ok"], false);
    }

    #[test]
    fn envoi_sans_appareil_lie_refuse_et_reception() {
        let tmp = TempDir::new("coffre_tabs");
        let s = open_session(&tmp);
        assert_eq!(s.tab_send("0123456789abcdef0123456789abcdef", "https://a.org", "A"), "Aucun appareil lié");
        assert_eq!(s.tab_outbox_count(), 0);
        let v = s.vault().unwrap();
        let now = vault::tab_queue::now_ms();
        let items = [vault::QueuedTab { id: "t1".into(), url: "https://a.org/".into(), title: "A".into(), created_ms: now }];
        v.tab_inbox_add("dev", "Bureau", &items).unwrap();
        let unseen: serde_json::Value = serde_json::from_str(&s.tab_inbox_unseen_json()).unwrap();
        assert_eq!(unseen[0]["from"], "Bureau");
        assert_eq!(s.tab_inbox_unseen_json(), "[]");
        assert_eq!(serde_json::from_str::<serde_json::Value>(&s.tab_inbox_json()).unwrap().as_array().unwrap().len(), 1);
        assert_eq!(s.tab_inbox_take("t1"), "https://a.org/");
        assert_eq!(s.tab_inbox_take("t1"), "");
    }
}
