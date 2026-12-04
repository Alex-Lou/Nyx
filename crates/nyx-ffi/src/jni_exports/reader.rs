//! Export JNI de `io.nyx.browser.NyxReader` (mode lecture). Marshalling
//! uniquement : toute décision vit dans [`crate::reader_api`].
#![allow(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;

use super::{new_string, read_string};
use crate::reader_api;

/// `NyxReader.prepare(extracted: String, pageUrl: String): String` —
/// JSON `{"found":false}` en cas de panique (jamais d'exception côté JVM).
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxReader_prepare<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    extracted: JString<'l>,
    page_url: JString<'l>,
) -> jstring {
    let out = catch_unwind(AssertUnwindSafe(|| {
        let extracted = read_string(&mut env, &extracted);
        let page_url = read_string(&mut env, &page_url);
        reader_api::prepare(&extracted, &page_url)
    }))
    .unwrap_or_else(|_| String::from("{\"found\":false}"));
    new_string(&mut env, &out)
}
