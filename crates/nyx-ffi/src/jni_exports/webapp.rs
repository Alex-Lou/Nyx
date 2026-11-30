//! Exports JNI de `io.nyx.browser.NyxCore` pour les applis web (PWA), le
//! code source et la Version ordinateur. Marshalling uniquement : toute
//! décision vit dans [`crate::webapp_api`].
//!
//! Conventions : JSON vide (`""`) = refus ; spans en `IntArray` plat.
#![allow(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jintArray, jstring, JNI_FALSE};
use jni::JNIEnv;

use super::{new_string, read_string, to_jboolean};
use crate::webapp_api;

fn guarded<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

/// `NyxCore.canInstallWebApp(url: String): Boolean`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_canInstallWebApp<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    url: JString<'l>,
) -> jboolean {
    guarded(JNI_FALSE, || {
        let url = read_string(&mut env, &url);
        to_jboolean(webapp_api::can_install(&url))
    })
}

/// `NyxCore.webAppFromManifest(manifest, manifestUrl, pageUrl, title, pageIcon): String`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_webAppFromManifest<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    manifest: JString<'l>,
    manifest_url: JString<'l>,
    page_url: JString<'l>,
    title: JString<'l>,
    page_icon: JString<'l>,
) -> jstring {
    let out = guarded(String::new(), || {
        let manifest = read_string(&mut env, &manifest);
        let manifest_url = read_string(&mut env, &manifest_url);
        let page_url = read_string(&mut env, &page_url);
        let title = read_string(&mut env, &title);
        let page_icon = read_string(&mut env, &page_icon);
        webapp_api::from_manifest_json(&manifest, &manifest_url, &page_url, &title, &page_icon)
    });
    new_string(&mut env, &out)
}

/// `NyxCore.webAppFromPage(pageUrl, title, pageIcon): String`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_webAppFromPage<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    page_url: JString<'l>,
    title: JString<'l>,
    page_icon: JString<'l>,
) -> jstring {
    let out = guarded(String::new(), || {
        let page_url = read_string(&mut env, &page_url);
        let title = read_string(&mut env, &title);
        let page_icon = read_string(&mut env, &page_icon);
        webapp_api::from_page_json(&page_url, &title, &page_icon)
    });
    new_string(&mut env, &out)
}

/// `NyxCore.webAppInScope(scope: String, url: String): Boolean`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_webAppInScope<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    scope: JString<'l>,
    url: JString<'l>,
) -> jboolean {
    guarded(JNI_FALSE, || {
        let scope = read_string(&mut env, &scope);
        let url = read_string(&mut env, &url);
        to_jboolean(webapp_api::in_scope(&scope, &url))
    })
}

/// `NyxCore.iconKind(bytes: ByteArray): String` — `""` si refusée.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_iconKind<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    bytes: JByteArray<'l>,
) -> jstring {
    let kind = guarded("", || {
        if bytes.is_null() {
            return "";
        }
        let v = env.convert_byte_array(&bytes).unwrap_or_default();
        webapp_api::icon_kind(&v)
    });
    new_string(&mut env, kind)
}

/// `NyxCore.desktopUserAgent(mobileUa: String): String`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_desktopUserAgent<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    ua: JString<'l>,
) -> jstring {
    let out = guarded(String::new(), || {
        let ua = read_string(&mut env, &ua);
        webapp_api::desktop_user_agent(&ua)
    });
    new_string(&mut env, &out)
}

/// `NyxCore.highlightHtml(source: String): IntArray` — `[début, fin, type]*`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_highlightHtml<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    source: JString<'l>,
) -> jintArray {
    let spans = guarded(Vec::new(), || {
        let source = read_string(&mut env, &source);
        webapp_api::highlight_html(&source)
    });
    let Ok(len) = i32::try_from(spans.len()) else { return std::ptr::null_mut() };
    match env.new_int_array(len) {
        Ok(arr) => {
            if env.set_int_array_region(&arr, 0, &spans).is_err() {
                return std::ptr::null_mut();
            }
            arr.into_raw()
        }
        Err(_) => std::ptr::null_mut(),
    }
}
