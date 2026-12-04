//! Exports JNI du pack « sûreté & défense » de `io.nyx.browser.NyxCore` :
//! pays bloqués et dark web, sosies, HTTPS d'abord, alertes de
//! téléchargement, anti-empreinte. Marshalling uniquement : décisions dans
//! [`crate::guard_api`] (`nyx_core::guard_api`).
#![allow(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jstring, JNI_TRUE};
use jni::JNIEnv;

use super::{new_string, read_string};
use crate::guard_api;

fn guarded<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

/// Export `String f(String…)` : chaque argument lu en `String`, `""` en
/// cas de panique.
macro_rules! jstr {
    ($(#[$doc:meta])* $name:ident ( $($arg:ident),* ) => $body:expr) => {
        $(#[$doc])*
        #[no_mangle]
        pub extern "system" fn $name<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, $($arg: JString<'l>),*) -> jstring {
            let out: String = guarded(String::new(), || {
                $(let $arg = read_string(&mut env, &$arg);)*
                $body
            });
            new_string(&mut env, &out)
        }
    };
}

jstr!(
    /// `NyxCore.guardHardBlock(url): String` — `"tld"`, `"darkweb"` ou `""`.
    Java_io_nyx_browser_NyxCore_guardHardBlock(url) => guard_api::hard_block(&url).to_owned()
);
jstr!(
    /// `NyxCore.guardAlertJson(url, kind): String` — détails de l'alerte.
    Java_io_nyx_browser_NyxCore_guardAlertJson(url, kind) => guard_api::alert_json(&url, &kind)
);
jstr!(
    /// `NyxCore.guardAlertText(url, kind): String` — message par-dessus la page.
    Java_io_nyx_browser_NyxCore_guardAlertText(url, kind) => guard_api::alert_text(&url, &kind)
);
jstr!(
    /// `NyxCore.guardInterstitialQuery(url, kind): String` — paramètres de `blocked.html`.
    Java_io_nyx_browser_NyxCore_guardInterstitialQuery(url, kind) => guard_api::interstitial_query(&url, &kind)
);
jstr!(
    /// `NyxCore.guardHttpsUpgrade(url): String` — `https://…` à tenter, ou `""`.
    Java_io_nyx_browser_NyxCore_guardHttpsUpgrade(url) => guard_api::https_upgrade(&url)
);
jstr!(
    /// `NyxCore.guardHttpsAllow(url): String` — « Continuer en HTTP » (session) ; rend `""`.
    Java_io_nyx_browser_NyxCore_guardHttpsAllow(url) => {
        guard_api::https_allow(&url);
        String::new()
    }
);
jstr!(
    /// `NyxCore.guardDownloadAlert(name, mime, url, page, typed): String` —
    /// `"block"`, alerte JSON, ou `""`.
    Java_io_nyx_browser_NyxCore_guardDownloadAlert(name, mime, url, page, typed) =>
        guard_api::download_alert(&name, &mime, &url, &page, &typed)
);
jstr!(
    /// `NyxCore.guardFpScript(): String` — script anti-empreinte prêt à injecter.
    Java_io_nyx_browser_NyxCore_guardFpScript() => guard_api::fp_script()
);
jstr!(
    /// `NyxCore.guardSetBlockedTlds(text): String` — remplace les pays bloqués ; rend `""`.
    Java_io_nyx_browser_NyxCore_guardSetBlockedTlds(text) => {
        guard_api::set_blocked_tlds(&text);
        String::new()
    }
);
jstr!(
    /// `NyxCore.guardDefaultBlockedTlds(): String` — présélection.
    Java_io_nyx_browser_NyxCore_guardDefaultBlockedTlds() => guard_api::default_blocked_tlds()
);
jstr!(
    /// `NyxCore.guardCountries(): String` — régions → pays → domaines (JSON).
    Java_io_nyx_browser_NyxCore_guardCountries() => guard_api::countries_json()
);
jstr!(
    /// `NyxCore.guardListCatalog(): String` — listes téléchargées (JSON),
    /// catalogue partagé avec Windows (`nyx_core::filter_lists`).
    Java_io_nyx_browser_NyxCore_guardListCatalog() => nyx_core::filter_lists::catalog_json()
);

/// `NyxCore.guardSetBlockedTld(tld, on): String` — liste à enregistrer.
#[no_mangle]
pub extern "system" fn Java_io_nyx_browser_NyxCore_guardSetBlockedTld<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    tld: JString<'l>,
    on: jboolean,
) -> jstring {
    let out = guarded(String::new(), || {
        let tld = read_string(&mut env, &tld);
        guard_api::set_blocked_tld(&tld, on == JNI_TRUE)
    });
    new_string(&mut env, &out)
}
