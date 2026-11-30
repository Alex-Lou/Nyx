//! Exports JNI de `io.nyx.browser.NyxUpdate` (mises à jour intégrées).
//! Marshalling uniquement : toute décision vit dans [`crate::update_api`],
//! elle-même déléguée à `nyx-update`.
#![allow(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jlong, jstring, JNI_FALSE};
use jni::JNIEnv;

use super::{new_string, read_string, to_jboolean};
use crate::update_api;

fn guarded<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

/// `NyxUpdate.enabled(): Boolean`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxUpdate_enabled<'l>(_env: JNIEnv<'l>, _class: JClass<'l>) -> jboolean {
    guarded(JNI_FALSE, || to_jboolean(update_api::enabled()))
}

/// `NyxUpdate.verify(manifest: ByteArray, sig: String, currentVersion: String): String`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxUpdate_verify<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    manifest: JByteArray<'l>,
    sig: JString<'l>,
    current: JString<'l>,
) -> jstring {
    let out = guarded(r#"{"ok":false,"error":"vérification impossible"}"#.to_string(), || {
        // Taille vérifiée AVANT la copie : un tableau énorme n'est jamais copié.
        let len = if manifest.is_null() { 0 } else { env.get_array_length(&manifest).unwrap_or(0) };
        if usize::try_from(len).map_or(true, |n| n > nyx_update::MAX_MANIFEST_BYTES) {
            return update_api::too_large();
        }
        let bytes = if len == 0 { Vec::new() } else { env.convert_byte_array(&manifest).unwrap_or_default() };
        let sig = read_string(&mut env, &sig);
        let current = read_string(&mut env, &current);
        update_api::verify_json(&bytes, &sig, &current)
    });
    new_string(&mut env, &out)
}

/// `NyxUpdate.verifyFile(path: String, sha256: String, size: Long): Boolean`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxUpdate_verifyFile<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    path: JString<'l>,
    sha256: JString<'l>,
    size: jlong,
) -> jboolean {
    guarded(JNI_FALSE, || {
        let path = read_string(&mut env, &path);
        let sha256 = read_string(&mut env, &sha256);
        to_jboolean(update_api::verify_file(&path, &sha256, size))
    })
}
