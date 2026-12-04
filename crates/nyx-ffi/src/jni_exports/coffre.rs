//! Exports JNI de `io.nyx.browser.NyxCoffre` (objet Kotlin, méthodes
//! `@JvmStatic external`) : adresses, sauvegarde du coffre, envoi
//! d'onglets. Marshalling uniquement — décisions dans
//! [`crate::vault_api`] (module `coffre`), `nyx-core`, `vault` et
//! `nyx-sync`.
//!
//! Sauvegarde : Argon2id (≈ 1 s) tourne HORS du verrou de session, pour ne
//! pas bloquer les autres appels au coffre ; Kotlin appelle
//! `backupExport` / `backupRestore` depuis un fil d'arrière-plan. Les
//! phrases de passe reçues sont tenues dans des [`vault::Passphrase`]
//! (effacées à la destruction).
#![allow(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jbyteArray, jint, jstring, JNI_FALSE};
use jni::JNIEnv;

use super::vault::session;
use super::{new_string, read_string, to_jboolean};
use crate::vault_api;

fn guarded<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

fn secret(env: &mut JNIEnv, s: &JString) -> vault::Passphrase {
    vault::Passphrase::new(read_string(env, s))
}

// ── Adresses ────────────────────────────────────────────────────────────

/// `NyxCoffre.addressesJson(): String?` — liste, `null` si coffre fermé.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_addressesJson<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>) -> jstring {
    match guarded(Err(String::new()), || session().addresses_json()) {
        Ok(json) => new_string(&mut env, &json),
        Err(_) => std::ptr::null_mut(),
    }
}

/// `NyxCoffre.addressSave(json: String): String` — `{"ok":true,"uuid"}`
/// ou `{"ok":false,"error"}`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_addressSave<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    json: JString<'l>,
) -> jstring {
    let json = read_string(&mut env, &json);
    let out = guarded(Err("erreur interne".to_string()), || session().address_save_json(&json));
    let out = match out {
        Ok(uuid) => serde_json::json!({ "ok": true, "uuid": uuid }),
        Err(e) => serde_json::json!({ "ok": false, "error": e }),
    };
    new_string(&mut env, &out.to_string())
}

/// `NyxCoffre.addressDelete(uuid: String): Boolean`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_addressDelete<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    uuid: JString<'l>,
) -> jboolean {
    let uuid = read_string(&mut env, &uuid);
    to_jboolean(guarded(false, || session().address_delete(&uuid).unwrap_or(false)))
}

/// `NyxCoffre.addressOfferEnabled(): Boolean`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_addressOfferEnabled<'l>(_env: JNIEnv<'l>, _c: JClass<'l>) -> jboolean {
    to_jboolean(guarded(false, || session().address_offer_enabled()))
}

/// `NyxCoffre.setAddressOfferEnabled(on: Boolean): Boolean`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_setAddressOfferEnabled<'l>(
    _env: JNIEnv<'l>,
    _c: JClass<'l>,
    on: jboolean,
) -> jboolean {
    to_jboolean(guarded(false, || session().set_address_offer_enabled(on != JNI_FALSE).is_ok()))
}

/// `NyxCoffre.addressBridge(): String` — pont JS à injecter (cadre principal).
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_addressBridge<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>) -> jstring {
    new_string(&mut env, nyx_core::address_autofill::BRIDGE_JS)
}

/// `NyxCoffre.addressSuggest(sourceOrigin, topUrl, message, isPrivate): String`
/// — `{"suggestions":[{uuid,label}]}` ou `""`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_addressSuggest<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    source_origin: JString<'l>,
    top_url: JString<'l>,
    message: JString<'l>,
    private: jboolean,
) -> jstring {
    let source = read_string(&mut env, &source_origin);
    let top = read_string(&mut env, &top_url);
    let message = read_string(&mut env, &message);
    let out = guarded(String::new(), || session().address_suggest(&source, &top, &message, private != JNI_FALSE));
    new_string(&mut env, &out)
}

/// `NyxCoffre.addressFill(topUrl, message, uuid): String` — script ou `""`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_addressFill<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    top_url: JString<'l>,
    message: JString<'l>,
    uuid: JString<'l>,
) -> jstring {
    let top = read_string(&mut env, &top_url);
    let message = read_string(&mut env, &message);
    let uuid = read_string(&mut env, &uuid);
    let out = guarded(String::new(), || session().address_fill(&top, &message, &uuid));
    new_string(&mut env, &out)
}

/// `NyxCoffre.addressOffer(sourceOrigin, topUrl, message, isPrivate): String`
/// — `{"question"}` ou `""`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_addressOffer<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    source_origin: JString<'l>,
    top_url: JString<'l>,
    message: JString<'l>,
    private: jboolean,
) -> jstring {
    let source = read_string(&mut env, &source_origin);
    let top = read_string(&mut env, &top_url);
    let message = secret(&mut env, &message);
    let out = guarded(String::new(), || session().address_offer(&source, &top, message.expose(), private != JNI_FALSE));
    new_string(&mut env, &out)
}

/// `NyxCoffre.addressSaveSubmitted(topUrl, message): Boolean`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_addressSaveSubmitted<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    top_url: JString<'l>,
    message: JString<'l>,
) -> jboolean {
    let top = read_string(&mut env, &top_url);
    let message = secret(&mut env, &message);
    to_jboolean(guarded(false, || session().address_save_submitted(&top, message.expose()).unwrap_or(false)))
}

// ── Sauvegarde du coffre ────────────────────────────────────────────────

/// `NyxCoffre.backupFileName(): String` — `nyx-sauvegarde-AAAA-MM-JJ.nyxbak`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_backupFileName<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>) -> jstring {
    let name = guarded(String::from("nyx-sauvegarde.nyxbak"), vault::backup::file_name_today);
    new_string(&mut env, &name)
}

/// `NyxCoffre.backupCheck(passphrase, confirm): String` — `""` = valide.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_backupCheck<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    passphrase: JString<'l>,
    confirm: JString<'l>,
) -> jstring {
    let p = secret(&mut env, &passphrase);
    let c = secret(&mut env, &confirm);
    let out = guarded(String::from("Erreur interne"), || vault_api::backup_check(p.expose(), c.expose()));
    new_string(&mut env, &out)
}

/// `NyxCoffre.backupExport(passphrase, confirm, includeHistory): ByteArray?`
/// — bloquant (≈ 1 s), `null` en cas d'échec (contrôler d'abord avec
/// `backupCheck`).
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_backupExport<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    passphrase: JString<'l>,
    confirm: JString<'l>,
    history: jboolean,
) -> jbyteArray {
    let p = secret(&mut env, &passphrase);
    let c = secret(&mut env, &confirm);
    let bytes = guarded(None, || {
        // Lecture sous le verrou, chiffrement hors verrou.
        let prepared = session().backup_prepare(history != JNI_FALSE).ok()?;
        vault_api::backup_seal(prepared, p.expose(), c.expose()).ok()
    });
    match bytes {
        Some(b) => env.byte_array_from_slice(&b).map(|a| a.into_raw()).unwrap_or(std::ptr::null_mut()),
        None => std::ptr::null_mut(),
    }
}

/// `NyxCoffre.backupRestore(data: ByteArray, passphrase): String` —
/// bloquant (≈ 1 s). `{ok, message, applied}`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_backupRestore<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    data: JByteArray<'l>,
    passphrase: JString<'l>,
) -> jstring {
    let p = secret(&mut env, &passphrase);
    let file = if data.is_null() { Vec::new() } else { env.convert_byte_array(&data).unwrap_or_default() };
    let out = guarded(vault_api::restore_json(Err(vault::backup::BackupError::Corrupt)), || {
        // Déchiffrement hors verrou, fusion sous le verrou.
        let opened = match vault_api::backup_open(&file, p.expose()) {
            Ok(o) => o,
            Err(e) => return serde_json::json!({ "ok": false, "message": e, "applied": 0 }).to_string(),
        };
        let s = session();
        let json = s.backup_apply(opened);
        // Réglages restaurés : barre d'adresse et bloqueur suivent.
        crate::set_app_settings(s.app_settings());
        json
    });
    new_string(&mut env, &out)
}

// ── Envoyer à un appareil ───────────────────────────────────────────────

/// `NyxCoffre.tabSend(deviceId, url, title): String` — `""` = en attente
/// (livré à la prochaine synchronisation), sinon message.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_tabSend<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    device_id: JString<'l>,
    url: JString<'l>,
    title: JString<'l>,
) -> jstring {
    let device = read_string(&mut env, &device_id);
    let url = read_string(&mut env, &url);
    let title = read_string(&mut env, &title);
    let out = guarded(String::from("Envoi impossible"), || session().tab_send(&device, &url, &title));
    new_string(&mut env, &out)
}

/// `NyxCoffre.tabInboxUnseenJson(): String` — `[{id, from, url, title, sentMs}]`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_tabInboxUnseenJson<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>) -> jstring {
    let out = guarded(String::from("[]"), || session().tab_inbox_unseen_json());
    new_string(&mut env, &out)
}

/// `NyxCoffre.tabInboxJson(): String`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_tabInboxJson<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>) -> jstring {
    let out = guarded(String::from("[]"), || session().tab_inbox_json());
    new_string(&mut env, &out)
}

/// `NyxCoffre.tabInboxTake(id): String` — URL à ouvrir, `""` si inconnu.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_tabInboxTake<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    id: JString<'l>,
) -> jstring {
    let id = read_string(&mut env, &id);
    let out = guarded(String::new(), || session().tab_inbox_take(&id));
    new_string(&mut env, &out)
}

/// `NyxCoffre.tabOutboxCount(): Int`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCoffre_tabOutboxCount<'l>(_env: JNIEnv<'l>, _c: JClass<'l>) -> jint {
    guarded(0, || session().tab_outbox_count() as jint)
}
