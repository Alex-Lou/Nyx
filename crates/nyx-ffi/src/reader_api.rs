//! Mode lecture côté Android : exporté par `jni_exports::reader` sous
//! `io.nyx.browser.NyxReader`.
//!
//! La préparation (JSON de l'extracteur → article nettoyé) vit dans
//! `nyx_core::reader_prepare`, partagée avec la coquille Windows ; ce
//! module n'en garde que le format JSON du pont.

pub use nyx_core::reader_prepare::prepare;
