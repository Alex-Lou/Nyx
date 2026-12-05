//! Exports JNI de `io.nyx.browser.NyxCore` pour la recherche des
//! Paramètres. Marshalling uniquement : toute la logique vit dans
//! `nyx_core::reglages`.
#![allow(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;

use super::{new_string, read_string};

/// `NyxCore.settingsSearch(query: String, logins: String): String` —
/// `logins` : `[{id, domain, username}]` du coffre ouvert (sans mot de
/// passe), `""` si le coffre est verrouillé. Rend le JSON de
/// `reglages::Results` (`""` en cas de panique).
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_settingsSearch<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    query: JString<'l>,
    logins: JString<'l>,
) -> jstring {
    let query = read_string(&mut env, &query);
    let logins = read_string(&mut env, &logins);
    let out = catch_unwind(AssertUnwindSafe(|| {
        let vault = (!logins.is_empty()).then_some(logins.as_str());
        nyx_core::reglages::search_json(&query, nyx_core::reglages::ANDROID, vault)
    }))
    .unwrap_or_default();
    new_string(&mut env, &out)
}
