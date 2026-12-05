//! Import des mots de passe exportés d'un autre navigateur ou gestionnaire
//! (CSV : Chromium, Firefox, Safari, Bitwarden, 1Password, KeePass) côté Android —
//! helpers Rust **purs** (testés sur l'hôte), appelés par
//! `jni_exports::import` (objet Kotlin `io.nyx.browser.NyxImport`).
//!
//! Déroulé (Kotlin, fil d'arrière-plan) : `begin(octets)` analyse le fichier
//! une fois (copie Rust effacée aussitôt, Kotlin efface la sienne), puis
//! `step()` insère le lot suivant (une transaction) et rend la progression,
//! jusqu'à `finished` ; `cancel()` abandonne entre deux lots (ce qui est
//! inséré reste, un nouvel import est idempotent) ; `summary()` donne le
//! résumé final avec les hôtes en conflit.
//!
//! Un seul import à la fois : [`Importer`] est tenu dans un `Mutex` global
//! par la couche JNI. Réponses en JSON ; `{"error": "…"}` en cas d'échec.

use nyx_core::import::password_import::{Outcome, PasswordImport, BATCH_SIZE};
use nyx_core::import::passwords::Login;
use vault::{ImportOutcome, Vault};

use crate::vault_api::Session;

/// Import en cours (au plus un).
#[derive(Default)]
pub struct Importer {
    current: Option<PasswordImport>,
}

fn error(message: &str) -> String {
    serde_json::json!({ "error": message }).to_string()
}

fn outcome(o: ImportOutcome) -> Outcome {
    match o {
        ImportOutcome::Imported => Outcome::Imported,
        ImportOutcome::Duplicate => Outcome::Duplicate,
        ImportOutcome::Conflict => Outcome::Conflict,
    }
}

/// Un lot vers le coffre (une transaction).
pub fn vault_sink(vault: &Vault, chunk: &[Login]) -> anyhow::Result<Vec<Outcome>> {
    let items: Vec<(&str, &str, &str)> =
        chunk.iter().map(|l| (l.host.as_str(), l.username.as_str(), l.password.as_str())).collect();
    Ok(vault.import_passwords(&items)?.into_iter().map(outcome).collect())
}

impl Importer {
    pub const fn new() -> Self {
        Self { current: None }
    }

    /// Analyse le fichier (`bytes` est consommé puis effacé). Remplace un
    /// import précédent resté ouvert. Rend la progression initiale.
    pub fn begin(&mut self, bytes: Vec<u8>) -> String {
        self.current = None;
        match PasswordImport::from_bytes(bytes) {
            Ok(import) => {
                // + format reconnu (« Format reconnu : Firefox »).
                let mut json = import.progress().to_json();
                json["formatLabel"] = serde_json::json!(import.format().label());
                let json = json.to_string();
                self.current = Some(import);
                json
            }
            Err(e) => error(&e.to_string()),
        }
    }

    /// Insère le lot suivant dans le coffre ouvert de `session`.
    pub fn step(&mut self, session: &Session) -> String {
        let Some(import) = self.current.as_mut() else { return error("Aucun import en cours") };
        let Some(vault) = session.open_vault() else { return error("Coffre verrouillé") };
        match import.step(BATCH_SIZE, |chunk| vault_sink(vault, chunk)) {
            Ok(_) => import.progress().to_json().to_string(),
            Err(e) => error(&format!("Écriture dans le coffre impossible : {e:#}")),
        }
    }

    /// Résumé (progression + hôtes en conflit). L'import reste ouvert
    /// jusqu'à [`Self::cancel`].
    pub fn summary(&self) -> String {
        match &self.current {
            Some(import) => import.summary_json().to_string(),
            None => error("Aucun import en cours"),
        }
    }

    /// Abandonne / clôt l'import : identifiants restants effacés.
    pub fn cancel(&mut self) {
        self.current = None;
    }

    pub fn is_active(&self) -> bool {
        self.current.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn json(s: &str) -> Value {
        serde_json::from_str(s).expect("json")
    }

    #[test]
    fn full_flow_with_dedupe() {
        let dir = std::env::temp_dir().join(format!("nyx_ffi_import_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let mut session = Session::new();
        let mut imp = Importer::new();

        let mut csv = String::from("\u{feff}name,url,username,password,note\r\n");
        for i in 0..60 {
            csv.push_str(&format!("s{i},https://s{i}.example/login,u{i},p{i},\r\n"));
        }
        csv.push_str(",android://x@com.app/,u,p,\r\n");

        let start = json(&imp.begin(csv.clone().into_bytes()));
        assert_eq!((start["total"].as_u64(), start["invalid"].as_u64()), (Some(60), Some(1)));
        assert_eq!(json(&imp.step(&session))["error"], "Coffre verrouillé");

        session.install(Vault::open(&dir.join("v.db"), "pw").expect("vault"));
        let first = json(&imp.step(&session));
        assert_eq!((first["done"].as_u64(), first["finished"].as_bool()), (Some(50), Some(false)));
        let last = json(&imp.step(&session));
        assert_eq!((last["imported"].as_u64(), last["finished"].as_bool()), (Some(60), Some(true)));
        assert_eq!(json(&imp.summary())["conflictHostCount"], 0);
        imp.cancel();
        assert!(!imp.is_active());
        assert!(json(&imp.summary())["error"].is_string());

        // Ré-import du même fichier + un mot de passe changé.
        csv.push_str("x,https://s0.example/,u0,changed,\r\n");
        imp.begin(csv.into_bytes());
        let mut p = json(&imp.step(&session));
        while p["finished"] == false {
            p = json(&imp.step(&session));
        }
        assert_eq!((p["imported"].as_u64(), p["duplicates"].as_u64(), p["conflicts"].as_u64()), (Some(0), Some(60), Some(1)));
        assert_eq!(json(&imp.summary())["conflictHosts"][0], "s0.example");

        session.close();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_files_and_no_import() {
        let mut imp = Importer::new();
        assert!(json(&imp.begin(b"a,b\n1,2\n".to_vec()))["error"].as_str().unwrap_or("").contains("pas un export"));
        let ff = b"url,username,password,httpRealm,formActionOrigin,guid,timeCreated,timeLastUsed,timePasswordChanged\n";
        assert_eq!(json(&imp.begin(ff.to_vec()))["formatLabel"], "Firefox");
        imp.cancel();
        assert!(!imp.is_active());
        assert_eq!(json(&imp.step(&Session::new()))["error"], "Aucun import en cours");
    }
}
