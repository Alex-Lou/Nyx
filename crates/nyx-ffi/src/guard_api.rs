//! NyxGuard côté Android — les décisions vivent dans
//! [`nyx_core::guard_api`] (partagées avec Windows, testées là-bas) ; ce
//! module les réexporte sous leur nom historique pour `jni_exports` et
//! l'oracle du banc (`examples/guard_oracle.rs`).

pub use nyx_core::guard_api::*;
