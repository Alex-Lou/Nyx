//! Exports JNI NyxGuard de `io.nyx.browser.NyxCore` (listes téléchargées,
//! popups, navigations, cosmétique, scriptlets, « Autoriser ce site »).
//! Marshalling uniquement : décisions dans [`crate::guard_api`].
#![allow(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use jni::objects::{JClass, JIntArray, JObjectArray, JString};
use jni::sys::{jboolean, jint, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;

use super::{new_string, read_byte_arrays, read_string, to_jboolean};
use crate::guard_api;

fn guarded<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

fn read_ints(env: &mut JNIEnv, array: &JIntArray) -> Vec<i32> {
    if array.is_null() {
        return Vec::new();
    }
    let len = env.get_array_length(array).unwrap_or(0).clamp(0, 256);
    let mut buf = vec![0; len as usize];
    if env.get_int_array_region(array, 0, &mut buf).is_err() {
        return Vec::new();
    }
    buf
}

/// `NyxCore.guardBuild(lists: Array<ByteArray>, kinds: IntArray, cachePath: String): String`
/// — bloquant (construction du moteur), JSON de statistiques. `kinds[i]` :
/// 0 pubs, 1 malveillance, 2 hameçonnage.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardBuild<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    lists: JObjectArray<'l>,
    kinds: JIntArray<'l>,
    cache_path: JString<'l>,
) -> jstring {
    let json = guarded(r#"{"ok":false,"error":"panique"}"#.to_string(), || {
        let lists = read_byte_arrays(&mut env, &lists);
        let kinds: Vec<_> = read_ints(&mut env, &kinds).into_iter().map(guard_api::list_kind).collect();
        let path = read_string(&mut env, &cache_path);
        guard_api::build_kinds(&lists, &kinds, &path)
    });
    new_string(&mut env, &json)
}

/// `NyxCore.guardLoadCache(path: String): Boolean`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardLoadCache<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    path: JString<'l>,
) -> jboolean {
    guarded(JNI_FALSE, || {
        let path = read_string(&mut env, &path);
        to_jboolean(guard_api::load_cache(&path))
    })
}

/// `NyxCore.guardSetAllowlist(hosts: String)` — un hôte par ligne.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardSetAllowlist<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    hosts: JString<'l>,
) {
    guarded((), || {
        let hosts = read_string(&mut env, &hosts);
        guard_api::set_allowlist(&hosts);
    });
}

/// `NyxCore.guardSiteHost(url: String): String`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardSiteHost<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    url: JString<'l>,
) -> jstring {
    let host = guarded(String::new(), || {
        let url = read_string(&mut env, &url);
        guard_api::site_host(&url)
    });
    new_string(&mut env, &host)
}

/// `NyxCore.guardIsAllowlisted(pageUrl: String): Boolean`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardIsAllowlisted<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    url: JString<'l>,
) -> jboolean {
    guarded(JNI_FALSE, || {
        let url = read_string(&mut env, &url);
        to_jboolean(guard_api::allowlisted(&url))
    })
}

/// `NyxCore.blockResponse(url, sourceUrl, resourceType, topUrl): String?` —
/// `null` = laisser passer, `""` = bloquer, `data:…` = réponse neutre.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_blockResponse<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    url: JString<'l>,
    source_url: JString<'l>,
    resource_type: JString<'l>,
    top_url: JString<'l>,
) -> jstring {
    let decision = guarded(None, || {
        let url = read_string(&mut env, &url);
        let source = read_string(&mut env, &source_url);
        let rtype = read_string(&mut env, &resource_type);
        let top = read_string(&mut env, &top_url);
        guard_api::block_response(&url, &source, &rtype, &top)
    });
    match decision {
        Some(d) => new_string(&mut env, &d),
        None => std::ptr::null_mut(),
    }
}

/// `NyxCore.guardWorkerResponse(url, referer, accept, secFetchDest): String?` —
/// requête d'un service worker ; même convention que `blockResponse`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardWorkerResponse<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    url: JString<'l>,
    referer: JString<'l>,
    accept: JString<'l>,
    dest: JString<'l>,
) -> jstring {
    let decision = guarded(None, || {
        let url = read_string(&mut env, &url);
        let referer = read_string(&mut env, &referer);
        let accept = read_string(&mut env, &accept);
        let dest = read_string(&mut env, &dest);
        guard_api::worker_response(&url, &referer, &accept, &dest)
    });
    match decision {
        Some(d) => new_string(&mut env, &d),
        None => std::ptr::null_mut(),
    }
}

/// `NyxCore.guardTabUnder(url, from, anchor, popup): Boolean` — `true` = annuler.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardTabUnder<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    url: JString<'l>,
    from: JString<'l>,
    anchor: JString<'l>,
    popup: JString<'l>,
) -> jboolean {
    guarded(JNI_FALSE, || {
        let url = read_string(&mut env, &url);
        let from = read_string(&mut env, &from);
        let anchor = read_string(&mut env, &anchor);
        let popup = read_string(&mut env, &popup);
        to_jboolean(guard_api::tab_under(&url, &from, &anchor, &popup))
    })
}

/// `NyxCore.guardDialogAllowed(kind, frameUrl, topUrl, shown): Boolean`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardDialogAllowed<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    kind: JString<'l>,
    frame_url: JString<'l>,
    top_url: JString<'l>,
    shown: jint,
) -> jboolean {
    guarded(JNI_TRUE, || {
        let kind = read_string(&mut env, &kind);
        let frame = read_string(&mut env, &frame_url);
        let top = read_string(&mut env, &top_url);
        to_jboolean(guard_api::dialog_allowed(&kind, &frame, &top, u32::try_from(shown).unwrap_or(0)))
    })
}

/// `NyxCore.guardWebSocketBlocked(url, frameUrl, topUrl): Boolean` — `true` = fermer.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardWebSocketBlocked<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    url: JString<'l>,
    frame_url: JString<'l>,
    top_url: JString<'l>,
) -> jboolean {
    guarded(JNI_FALSE, || {
        let url = read_string(&mut env, &url);
        let frame = read_string(&mut env, &frame_url);
        let top = read_string(&mut env, &top_url);
        to_jboolean(guard_api::websocket_blocked(&url, &frame, &top))
    })
}

/// `NyxCore.resourceTypeFull(url, accept, secFetchDest): String`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_resourceTypeFull<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    url: JString<'l>,
    accept: JString<'l>,
    dest: JString<'l>,
) -> jstring {
    let rtype = guarded("other", || {
        let url = read_string(&mut env, &url);
        let accept = read_string(&mut env, &accept);
        let dest = read_string(&mut env, &dest);
        crate::resource_type_full(&url, &accept, &dest)
    });
    new_string(&mut env, rtype)
}

/// `NyxCore.guardPopupAllowed(url, opener, anchor): Boolean` — `true` = ouvrir en onglet.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardPopupAllowed<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    url: JString<'l>,
    opener: JString<'l>,
    anchor: JString<'l>,
) -> jboolean {
    guarded(JNI_FALSE, || {
        let url = read_string(&mut env, &url);
        let opener = read_string(&mut env, &opener);
        let anchor = read_string(&mut env, &anchor);
        to_jboolean(guard_api::popup_allowed(&url, &opener, &anchor))
    })
}

/// `NyxCore.guardCheckPopup(url, opener): Boolean` — `true` = refuser.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardCheckPopup<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    url: JString<'l>,
    opener: JString<'l>,
) -> jboolean {
    guarded(JNI_FALSE, || {
        let url = read_string(&mut env, &url);
        let opener = read_string(&mut env, &opener);
        to_jboolean(guard_api::check_popup(&url, &opener))
    })
}

/// `NyxCore.guardCheckNavigation(url, from, gesture): String` — `""`,
/// `"ads"` ou `"malware"`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardCheckNavigation<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    url: JString<'l>,
    from: JString<'l>,
    gesture: jboolean,
) -> jstring {
    let verdict = guarded("", || {
        let url = read_string(&mut env, &url);
        let from = read_string(&mut env, &from);
        guard_api::check_navigation(&url, &from, gesture != JNI_FALSE)
    });
    new_string(&mut env, verdict)
}

/// `NyxCore.guardCheckTyped(url): String` — `""` ou `"malware"`.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardCheckTyped<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    url: JString<'l>,
) -> jstring {
    let verdict = guarded("", || {
        let url = read_string(&mut env, &url);
        guard_api::check_typed(&url)
    });
    new_string(&mut env, verdict)
}

/// `NyxCore.guardCosmetic(frameUrl, topUrl): String` — paquet JSON.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardCosmetic<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    frame_url: JString<'l>,
    top_url: JString<'l>,
) -> jstring {
    let json = guarded(r#"{"t":"init","off":true}"#.to_string(), || {
        let frame = read_string(&mut env, &frame_url);
        let top = read_string(&mut env, &top_url);
        guard_api::cosmetic_json(&frame, &top)
    });
    new_string(&mut env, &json)
}

/// `NyxCore.guardScriptlets(url): String` — script d'amorçage (`""` si aucun).
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardScriptlets<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    url: JString<'l>,
) -> jstring {
    let js = guarded(String::new(), || {
        let url = read_string(&mut env, &url);
        guard_api::scriptlet_script(&url)
    });
    new_string(&mut env, &js)
}

/// `NyxCore.guardGenericCss(frameUrl, topUrl, message): String`
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardGenericCss<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    frame_url: JString<'l>,
    top_url: JString<'l>,
    message: JString<'l>,
) -> jstring {
    let css = guarded(String::new(), || {
        let frame = read_string(&mut env, &frame_url);
        let top = read_string(&mut env, &top_url);
        let message = read_string(&mut env, &message);
        guard_api::generic_css(&frame, &top, &message)
    });
    new_string(&mut env, &css)
}
