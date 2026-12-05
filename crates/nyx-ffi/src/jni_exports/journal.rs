//! Exports JNI de `io.nyx.browser.NyxLog` (journal de diagnostic).
//! Marshalling uniquement : décisions dans [`crate::journal_api`].
#![allow(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jint, jlong, jstring, JNI_TRUE};
use jni::JNIEnv;

use super::{new_string, read_string};
use crate::journal_api;
use nyx_core::journal;

/// `NyxLog.nativeLine(level, area, message, unixMs, offsetMin, home): String`
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_io_nyx_browser_NyxLog_nativeLine<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    level: jint,
    area: JString<'l>,
    message: JString<'l>,
    unix_ms: jlong,
    offset_min: jint,
    home: JString<'l>,
) -> jstring {
    let out = catch_unwind(AssertUnwindSafe(|| {
        let area = read_string(&mut env, &area);
        let message = read_string(&mut env, &message);
        let home = read_string(&mut env, &home);
        journal_api::line(level, &area, &message, unix_ms, offset_min, &home)
    }))
    .unwrap_or_default();
    new_string(&mut env, &out)
}

/// `NyxLog.nativeRedactUrl(url, private): String` — `schéma://hôte` ou masqué.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxLog_nativeRedactUrl<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    url: JString<'l>,
    private: jboolean,
) -> jstring {
    let out = catch_unwind(AssertUnwindSafe(|| {
        let url = read_string(&mut env, &url);
        journal::redact_url(&url, private == JNI_TRUE)
    }))
    .unwrap_or_else(|_| journal::MASKED_URL.to_owned());
    new_string(&mut env, &out)
}

/// `NyxLog.nativeHostOnly(url, private): String` — hôte seul ou masqué.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxLog_nativeHostOnly<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    url: JString<'l>,
    private: jboolean,
) -> jstring {
    let out = catch_unwind(AssertUnwindSafe(|| {
        let url = read_string(&mut env, &url);
        journal::host_only(&url, private == JNI_TRUE)
    }))
    .unwrap_or_else(|_| journal::MASKED_URL.to_owned());
    new_string(&mut env, &out)
}

/// `NyxLog.nativeFilter(lines, level, area, query): String`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxLog_nativeFilter<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    lines: JString<'l>,
    level: JString<'l>,
    area: JString<'l>,
    query: JString<'l>,
) -> jstring {
    let out = catch_unwind(AssertUnwindSafe(|| {
        let lines = read_string(&mut env, &lines);
        let level = read_string(&mut env, &level);
        let area = read_string(&mut env, &area);
        let query = read_string(&mut env, &query);
        journal_api::filter(&lines, &level, &area, &query)
    }))
    .unwrap_or_default();
    new_string(&mut env, &out)
}

/// `NyxLog.nativeTraceLines(trace: ByteArray, max: Int): String`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxLog_nativeTraceLines<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    trace: JByteArray<'l>,
    max: jint,
) -> jstring {
    let out = catch_unwind(AssertUnwindSafe(|| {
        let bytes = if trace.is_null() { Vec::new() } else { env.convert_byte_array(&trace).unwrap_or_default() };
        journal_api::trace(&bytes, max)
    }))
    .unwrap_or_default();
    new_string(&mut env, &out)
}

/// `NyxLog.nativeExport(version, whenText, lines): String`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxLog_nativeExport<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    version: JString<'l>,
    when: JString<'l>,
    lines: JString<'l>,
) -> jstring {
    let out = catch_unwind(AssertUnwindSafe(|| {
        let version = read_string(&mut env, &version);
        let when = read_string(&mut env, &when);
        let lines = read_string(&mut env, &lines);
        journal_api::export(&version, &when, &lines)
    }))
    .unwrap_or_default();
    new_string(&mut env, &out)
}
