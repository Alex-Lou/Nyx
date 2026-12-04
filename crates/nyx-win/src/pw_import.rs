//! Réglages › Importer › « Mots de passe (fichier CSV) » — logique pure
//! (testée partout avec de vrais coffres SQLCipher). Sert le panneau
//! historique (`app::pw_import`) et l'étape « Mots de passe » de l'import
//! guidé depuis un autre navigateur (`browser_import`).
//!
//! Chrome 127+ (comme Brave, Edge…) chiffre ses mots de passe avec une clé
//! liée à l'application : Nyx ne les lit pas directement, et ne lit le
//! magasin d'aucun autre navigateur. L'utilisateur les exporte (Chrome :
//! `chrome://password-manager/settings` › Exporter ; Firefox :
//! `about:logins` › ⋯ › Exporter), choisit le fichier dans le sélecteur
//! natif (`file_dialog`) ou le dépose sur la fenêtre, puis l'import se fait
//! par lots via `nyx_core::import::password_import` (même code qu'Android,
//! formats reconnus à l'en-tête) : un lot par événement de la boucle UI, ce
//! qui laisse la barre de progression se redessiner et le bouton Annuler
//! agir entre deux lots.
//!
//! Le fichier (mots de passe en clair) n'est jamais copié ; son contenu
//! est effacé après l'analyse. Le résumé propose de le supprimer après
//! confirmation : contenu écrasé (zéros, écrits sur le disque) puis fichier
//! supprimé ([`secure_delete`]).

use std::io::Read;
use std::path::{Path, PathBuf};

use nyx_core::import::password_import::{Outcome, PasswordImport, BATCH_SIZE, MAX_CSV_BYTES};
use nyx_core::import::passwords::{wipe_bytes, Login};
use serde::{Deserialize, Serialize};
use vault::{ImportOutcome, Vault};

/// Étape du panneau d'import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PwStage {
    /// Explications + « Choisir le fichier… ».
    Choose,
    /// Import en cours (barre de progression, Annuler).
    Running,
    /// Résumé + « Supprimer le fichier ».
    Done,
    /// « Supprimer définitivement ce fichier ? »
    ConfirmDelete,
}

/// Contenu affiché par le panneau (jamais un mot de passe ni un identifiant).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PwView {
    /// Nom du fichier choisi (sans le dossier).
    pub file: String,
    /// Format reconnu (« Firefox », « Bitwarden »…).
    pub format: String,
    pub done: usize,
    pub total: usize,
    /// Avancement 0..=1000.
    pub per_mille: u32,
    pub imported: usize,
    pub duplicates: usize,
    pub conflicts: usize,
    pub invalid: usize,
    /// Hôtes dont l'identifiant existait avec un autre mot de passe.
    pub conflict_hosts: Vec<String>,
    /// Hôtes en conflit non listés.
    pub conflict_more: usize,
    pub cancelling: bool,
    pub cancelled: bool,
    pub deleted: bool,
}

/// Bouton du panneau (`{"cmd":"pwImport","action":"…"}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PwAction {
    /// Ouvrir le sélecteur de fichier natif.
    Pick,
    /// Arrêter l'import entre deux lots.
    Cancel,
    /// Demander la suppression du fichier exporté (confirmation).
    Delete,
    /// Suppression confirmée.
    DeleteConfirmed,
    /// Retour au résumé (suppression refusée).
    Back,
}

fn outcome(o: ImportOutcome) -> Outcome {
    match o {
        ImportOutcome::Imported => Outcome::Imported,
        ImportOutcome::Duplicate => Outcome::Duplicate,
        ImportOutcome::Conflict => Outcome::Conflict,
    }
}

/// Un lot vers le coffre (une transaction).
fn vault_sink(vault: &Vault, chunk: &[Login]) -> anyhow::Result<Vec<Outcome>> {
    let items: Vec<(&str, &str, &str)> =
        chunk.iter().map(|l| (l.host.as_str(), l.username.as_str(), l.password.as_str())).collect();
    Ok(vault.import_passwords(&items)?.into_iter().map(outcome).collect())
}

/// Lit le fichier (10 Mo au plus) sans réallocation, pour que la seule
/// copie en mémoire soit effacée par `PasswordImport::from_bytes`.
fn read_capped(path: &Path) -> Result<Vec<u8>, String> {
    let too_large = || nyx_core::import::password_import::ImportError::TooLarge.to_string();
    let len = std::fs::metadata(path).map_err(|e| format!("Fichier illisible : {e}"))?.len();
    if len > MAX_CSV_BYTES as u64 {
        return Err(too_large());
    }
    let file = std::fs::File::open(path).map_err(|e| format!("Fichier illisible : {e}"))?;
    let mut bytes = Vec::with_capacity(len as usize + 1);
    if let Err(e) = file.take(MAX_CSV_BYTES as u64 + 1).read_to_end(&mut bytes) {
        wipe_bytes(&mut bytes);
        return Err(format!("Fichier illisible : {e}"));
    }
    if bytes.len() > MAX_CSV_BYTES {
        wipe_bytes(&mut bytes);
        return Err(too_large());
    }
    Ok(bytes)
}

/// Import en cours ou terminé (panneau ouvert).
#[derive(Debug)]
pub struct Job {
    path: PathBuf,
    import: PasswordImport,
    cancel: bool,
    deleted: bool,
}

impl Job {
    /// Lit et analyse le fichier choisi (contenu effacé ensuite).
    pub fn open(path: PathBuf) -> Result<Self, String> {
        let bytes = read_capped(&path)?;
        let import = PasswordImport::from_bytes(bytes).map_err(|e| e.to_string())?;
        Ok(Self { path, import, cancel: false, deleted: false })
    }

    /// Reste-t-il un lot à insérer (et pas d'annulation demandée) ?
    pub fn is_running(&self) -> bool {
        !self.cancel && !self.import.is_finished()
    }

    pub fn stage(&self) -> PwStage {
        if self.is_running() { PwStage::Running } else { PwStage::Done }
    }

    pub fn request_cancel(&mut self) {
        self.cancel = true;
    }

    /// Insère le lot suivant. Rend `true` s'il en reste un.
    pub fn step(&mut self, vault: &Vault) -> Result<bool, String> {
        if !self.is_running() {
            return Ok(false);
        }
        self.import
            .step(BATCH_SIZE, |chunk| vault_sink(vault, chunk))
            .map_err(|e| format!("Écriture dans le coffre impossible : {e:#}"))?;
        Ok(self.is_running())
    }

    pub fn view(&self) -> PwView {
        let p = self.import.progress();
        let hosts = self.import.conflict_hosts();
        PwView {
            file: self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            format: self.import.format().label().to_string(),
            done: p.done,
            total: p.total,
            per_mille: p.per_mille(),
            imported: p.imported,
            duplicates: p.duplicates,
            conflicts: p.conflicts,
            invalid: p.invalid,
            conflict_more: self.import.conflict_host_count().saturating_sub(hosts.len()),
            conflict_hosts: hosts,
            cancelling: self.cancel && !self.import.is_finished(),
            cancelled: self.cancel && !self.import.is_finished(),
            deleted: self.deleted,
        }
    }

    /// Résumé en une phrase (toast).
    pub fn summary(&self) -> String {
        nyx_core::import::password_import::summary_text(&self.import.progress())
    }

    /// Supprime le fichier exporté (après confirmation de l'utilisateur) :
    /// écrasé puis supprimé, cf. [`secure_delete`].
    pub fn delete_file(&mut self) -> Result<(), String> {
        if self.deleted {
            return Ok(());
        }
        secure_delete(&self.path).map_err(|e| format!("Suppression impossible : {e}"))?;
        self.deleted = true;
        Ok(())
    }
}

/// Écrase le contenu du fichier par des zéros (même longueur, écrits sur
/// le disque : `sync_all`), puis le supprime — il ne passe pas par la
/// Corbeille. Sur un SSD ou un dossier synchronisé (OneDrive…), d'anciennes
/// copies peuvent subsister ailleurs : l'interface le dit, c'est un
/// effacement « au mieux ». Un lien symbolique n'est jamais suivi.
pub fn secure_delete(path: &Path) -> std::io::Result<()> {
    use std::io::Write;
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_file() {
        let mut file = std::fs::OpenOptions::new().write(true).open(path)?;
        let zeros = vec![0u8; 64 * 1024];
        let mut left = meta.len();
        while left > 0 {
            let n = left.min(zeros.len() as u64) as usize;
            file.write_all(&zeros[..n])?;
            left -= n as u64;
        }
        file.sync_all()?;
    }
    std::fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);

    impl Tmp {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("nyx_win_pwimport_{}_{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("dir");
            Self(dir)
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn chrome_csv(n: usize) -> String {
        let mut s = String::from("name,url,username,password,note\r\n");
        for i in 0..n {
            s.push_str(&format!("s{i},https://s{i}.example/login,u{i},\"p,{i}\",\r\n"));
        }
        s.push_str(",android://h@com.app/,u,p,\r\n");
        s
    }

    #[test]
    fn imports_by_batches_then_deletes_file() {
        let tmp = Tmp::new("batches");
        let csv = tmp.0.join("Chrome Passwords.csv");
        std::fs::write(&csv, chrome_csv(120)).expect("write");
        let vault = Vault::open(&tmp.0.join("v.db"), "pw").expect("vault");

        let mut job = Job::open(csv.clone()).expect("open");
        assert_eq!((job.stage(), job.view().total, job.view().invalid), (PwStage::Running, 120, 1));
        assert_eq!(job.step(&vault), Ok(true));
        assert_eq!((job.view().done, job.view().per_mille), (50, 416));
        while job.step(&vault).expect("step") {}
        let v = job.view();
        assert_eq!((job.stage(), v.imported, v.done, v.cancelled), (PwStage::Done, 120, 120, false));
        assert_eq!(vault.passwords_for("s7.example").expect("pw")[0].password, "p,7");
        assert_eq!(v.file, "Chrome Passwords.csv");
        assert_eq!(job.summary(), "120 importés, 1 ignoré");

        // Ré-import : idempotent.
        let mut again = Job::open(csv.clone()).expect("open");
        while again.step(&vault).expect("step") {}
        assert_eq!((again.view().imported, again.view().duplicates), (0, 120));

        job.delete_file().expect("delete");
        assert!(!csv.exists() && job.view().deleted);
        assert_eq!(job.delete_file(), Ok(()));
    }

    #[test]
    fn cancel_between_batches_and_conflicts() {
        let tmp = Tmp::new("cancel");
        let csv = tmp.0.join("Brave Passwords.csv");
        std::fs::write(&csv, format!("\u{feff}{}", chrome_csv(80))).expect("write");
        let vault = Vault::open(&tmp.0.join("v.db"), "pw").expect("vault");
        vault.add_password(&vault::Password::new("s0.example", "u0", "other")).expect("add");

        let mut job = Job::open(csv).expect("open");
        assert_eq!(job.step(&vault), Ok(true));
        job.request_cancel();
        assert!(job.view().cancelling);
        assert_eq!(job.step(&vault), Ok(false));
        let v = job.view();
        assert_eq!((job.stage(), v.done, v.imported, v.conflicts, v.cancelled), (PwStage::Done, 50, 49, 1, true));
        assert_eq!(v.conflict_hosts, vec!["s0.example".to_string()]);
        assert_eq!(vault.passwords_for("s0.example").expect("pw")[0].password, "other", "existant conservé");
    }

    #[test]
    fn rejects_bad_or_missing_files() {
        let tmp = Tmp::new("bad");
        let other = tmp.0.join("bookmarks.csv");
        std::fs::write(&other, "title,link\nx,https://a\n").expect("write");
        assert!(Job::open(other).unwrap_err().contains("pas un export de mots de passe"));
        assert!(Job::open(tmp.0.join("absent.csv")).unwrap_err().starts_with("Fichier illisible"));
        let big = tmp.0.join("big.csv");
        std::fs::write(&big, vec![b'a'; MAX_CSV_BYTES + 1]).expect("write");
        assert!(Job::open(big).unwrap_err().contains("10 Mo"));
    }

    #[test]
    fn firefox_csv_and_secure_delete() {
        let tmp = Tmp::new("firefox");
        let csv = tmp.0.join("logins.csv");
        std::fs::write(
            &csv,
            "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\",\"timeCreated\",\"timeLastUsed\",\"timePasswordChanged\"\r\n\
             \"https://www.mozilla.org\",\"alice\",\"m0z\",,\"https://www.mozilla.org\",\"{1}\",\"1\",\"1\",\"1\"\r\n",
        )
        .expect("write");
        let vault = Vault::open(&tmp.0.join("v.db"), "pw").expect("vault");
        let mut job = Job::open(csv.clone()).expect("open");
        assert_eq!(job.view().format, "Firefox");
        while job.step(&vault).expect("step") {}
        assert_eq!(job.view().imported, 1);
        // Écrasement puis suppression ; un fichier absent est une erreur claire.
        let probe = tmp.0.join("probe.csv");
        std::fs::write(&probe, "secret").expect("write");
        secure_delete(&probe).expect("secure delete");
        assert!(!probe.exists());
        assert!(secure_delete(&probe).is_err());
        job.delete_file().expect("delete");
        assert!(!csv.exists());
    }

    #[test]
    fn actions_and_view_serialize() {
        let a: PwAction = serde_json::from_str("\"deleteConfirmed\"").expect("action");
        assert_eq!(a, PwAction::DeleteConfirmed);
        assert!(serde_json::from_str::<PwAction>("\"rm\"").is_err());
        let v = serde_json::to_value(PwView::default()).expect("view");
        assert!(v.get("perMille").is_some() && v.get("conflictHosts").is_some());
        assert_eq!(serde_json::to_value(PwStage::ConfirmDelete).expect("stage"), "confirmDelete");
    }
}
