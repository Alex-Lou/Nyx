//! Exports JNI de `io.nyx.browser.NyxImport` (import des mots de passe
//! exportés de Chrome ou Brave). Marshalling uniquement : toute décision vit
//! dans [`crate::import_api`]. L'import en cours est tenu dans un `Mutex`
//! global ; ordre des verrous : import PUIS session du coffre.
//!
//! Le contenu du fichier arrive en `ByteArray` : la copie Rust est effacée
//! après l'analyse, Kotlin efface la sienne (`fill(0)`) après l'appel.
#![allow(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, MutexGuard};

use jni::objects::{JByteArray, JClass};
use jni::sys::jstring;
use jni::JNIEnv;

use super::new_string;
use super::vault::session;
use crate::import_api::Importer;

static IMPORT: Mutex<Importer> = Mutex::new(Importer::new());

fn importer() -> MutexGuard<'static, Importer> {
    IMPORT.lock().unwrap_or_else(|p| p.into_inner())
}

const FAILED: &str = r#"{"error":"Import impossible"}"#;

fn guarded(f: impl FnOnce() -> String) -> String {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| FAILED.to_string())
}

/// `NyxImport.begin(csv: ByteArray): String` — progression initiale ou `{error}`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxImport_begin<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    csv: JByteArray<'l>,
) -> jstring {
    let bytes = if csv.is_null() { Vec::new() } else { env.convert_byte_array(&csv).unwrap_or_default() };
    let json = guarded(|| importer().begin(bytes));
    new_string(&mut env, &json)
}

/// `NyxImport.step(): String` — lot suivant (une transaction), progression ou `{error}`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxImport_step<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>) -> jstring {
    let json = guarded(|| {
        let mut imp = importer();
        let s = session();
        imp.step(&s)
    });
    new_string(&mut env, &json)
}

/// `NyxImport.summary(): String` — progression + `conflictHosts`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxImport_summary<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>) -> jstring {
    let json = guarded(|| importer().summary());
    new_string(&mut env, &json)
}

/// `NyxImport.cancel()` — abandonne / clôt l'import (restes effacés).
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxImport_cancel<'l>(_env: JNIEnv<'l>, _c: JClass<'l>) {
    let _ = catch_unwind(|| importer().cancel());
}
