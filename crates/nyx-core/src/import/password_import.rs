//! Import par lots des mots de passe exportés d'un autre navigateur ou
//! gestionnaire (fichier CSV : Chrome, Brave, Edge, Opera, Vivaldi, Firefox,
//! Safari, Bitwarden, 1Password, KeePass — cf. `passwords`), commun à
//! Android (`nyx-ffi`) et Windows (`nyx-win`).
//!
//! Le CSV est lu UNE fois ([`PasswordImport::from_bytes`] : tampon effacé
//! aussitôt après l'analyse), puis inséré par lots ([`BATCH_SIZE`]) : chaque
//! lot est confié à un « puits » fourni par la coquille — en pratique
//! `vault::Vault::import_passwords`, une transaction par lot — qui rend un
//! [`Outcome`] par identifiant. Entre deux lots, la coquille affiche la
//! progression et peut annuler : ce qui est déjà inséré reste (un nouvel
//! import est idempotent).
//!
//! Dédoublonnage (décidé par le puits, compté ici) :
//! • même hôte + identifiant + mot de passe → déjà présent, ignoré ;
//! • même hôte + identifiant, mot de passe différent → l'existant est
//!   conservé, compté comme « conflit » (hôtes listés dans le résumé).

use std::collections::BTreeSet;

use super::passwords::{self, wipe_bytes, wipe_string, CsvFormat, Login};

/// Taille maximale du fichier accepté (un export de plusieurs milliers
/// d'identifiants pèse quelques centaines de Ko).
pub const MAX_CSV_BYTES: usize = 10 * 1024 * 1024;

/// Identifiants insérés par transaction.
pub const BATCH_SIZE: usize = 50;

/// Hôtes en conflit montrés dans le résumé (le compte, lui, est complet).
pub const CONFLICT_HOSTS_SHOWN: usize = 20;

/// Sort d'un identifiant confié au puits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Ajouté au coffre.
    Imported,
    /// Déjà présent à l'identique (hôte, identifiant, mot de passe).
    Duplicate,
    /// Même hôte et identifiant, autre mot de passe : l'existant est gardé.
    Conflict,
}

/// Compteurs affichés pendant et après l'import.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    /// Identifiants valides déjà traités (sur `total`).
    pub done: usize,
    /// Identifiants valides du fichier.
    pub total: usize,
    pub imported: usize,
    pub duplicates: usize,
    pub conflicts: usize,
    /// Lignes ignorées à la lecture (adresse non web, mot de passe vide…).
    pub invalid: usize,
}

impl Progress {
    /// Avancement en pour mille (0 → 1000), pour une barre déterminée.
    pub fn per_mille(&self) -> u32 {
        if self.total == 0 {
            return 1000;
        }
        ((self.done.min(self.total) as u64 * 1000) / self.total as u64) as u32
    }

    pub fn is_complete(&self) -> bool {
        self.done >= self.total
    }

    /// Objet JSON (`done`, `total`, `imported`, `duplicates`, `conflicts`,
    /// `invalid`, `finished`).
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "done": self.done,
            "total": self.total,
            "imported": self.imported,
            "duplicates": self.duplicates,
            "conflicts": self.conflicts,
            "invalid": self.invalid,
            "finished": self.is_complete(),
        })
    }
}

/// Fichier refusé avant tout import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportError {
    TooLarge,
    NotUtf8,
    /// Pas de colonnes adresse + mot de passe : pas un export de mots de passe.
    NotPasswordExport,
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "Fichier trop volumineux (10 Mo au plus)",
            Self::NotUtf8 => "Fichier illisible : ce n'est pas un export CSV de mots de passe (UTF-8)",
            Self::NotPasswordExport => {
                "Ce fichier n'est pas un export de mots de passe reconnu (colonnes adresse et mot de passe absentes)"
            }
        })
    }
}

impl std::error::Error for ImportError {}

/// Import en cours : identifiants analysés + avancement. Les identifiants
/// restants sont effacés à la destruction (annulation comprise).
#[derive(Debug)]
pub struct PasswordImport {
    logins: Vec<Login>,
    progress: Progress,
    conflict_hosts: BTreeSet<String>,
    format: CsvFormat,
}

impl PasswordImport {
    /// Analyse le contenu brut du fichier, puis l'efface (succès ou échec).
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, ImportError> {
        if bytes.len() > MAX_CSV_BYTES {
            let mut bytes = bytes;
            wipe_bytes(&mut bytes);
            return Err(ImportError::TooLarge);
        }
        match String::from_utf8(bytes) {
            Ok(mut text) => {
                let parsed = Self::from_csv(&text);
                wipe_string(&mut text);
                parsed
            }
            Err(e) => {
                let mut bytes = e.into_bytes();
                wipe_bytes(&mut bytes);
                Err(ImportError::NotUtf8)
            }
        }
    }

    /// Analyse un CSV déjà en mémoire (l'appelant efface sa copie).
    pub fn from_csv(text: &str) -> Result<Self, ImportError> {
        if text.len() > MAX_CSV_BYTES {
            return Err(ImportError::TooLarge);
        }
        let parsed = passwords::parse(text);
        let (true, Some(format)) = (parsed.header_ok, parsed.format) else {
            return Err(ImportError::NotPasswordExport);
        };
        let progress = Progress { total: parsed.logins.len(), invalid: parsed.skipped, ..Progress::default() };
        let mut logins = parsed.logins;
        // Traités par la fin (`split_off`) : remis dans l'ordre du fichier.
        logins.reverse();
        Ok(Self { logins, progress, conflict_hosts: BTreeSet::new(), format })
    }

    pub fn progress(&self) -> Progress {
        self.progress
    }

    /// Format reconnu à l'en-tête.
    pub fn format(&self) -> CsvFormat {
        self.format
    }

    pub fn is_finished(&self) -> bool {
        self.logins.is_empty()
    }

    /// Traite le lot suivant (au plus `batch` identifiants) avec `sink`, qui
    /// rend un [`Outcome`] par identifiant, dans l'ordre. Une erreur du puits
    /// (transaction annulée) laisse le lot en attente et l'avancement intact.
    /// Rend `true` s'il reste des identifiants.
    pub fn step<E>(
        &mut self,
        batch: usize,
        sink: impl FnOnce(&[Login]) -> Result<Vec<Outcome>, E>,
    ) -> Result<bool, E> {
        let n = batch.max(1).min(self.logins.len());
        let start = self.logins.len() - n;
        let mut chunk = self.logins.split_off(start);
        chunk.reverse();
        let outcomes = match sink(&chunk) {
            Ok(o) => o,
            Err(e) => {
                chunk.reverse();
                self.logins.append(&mut chunk);
                return Err(e);
            }
        };
        for (login, outcome) in chunk.iter().zip(outcomes) {
            match outcome {
                Outcome::Imported => self.progress.imported += 1,
                Outcome::Duplicate => self.progress.duplicates += 1,
                Outcome::Conflict => {
                    self.progress.conflicts += 1;
                    self.conflict_hosts.insert(login.host.clone());
                }
            }
        }
        self.progress.done += chunk.len();
        Ok(!self.logins.is_empty())
    }

    /// Import complet, lot par lot. `on_progress` est appelé après chaque
    /// lot ; `false` annule (entre deux lots). Rend la progression finale.
    pub fn run<E>(
        &mut self,
        batch: usize,
        mut sink: impl FnMut(&[Login]) -> Result<Vec<Outcome>, E>,
        mut on_progress: impl FnMut(&Progress) -> bool,
    ) -> Result<Progress, E> {
        while !self.is_finished() {
            self.step(batch, &mut sink)?;
            if !on_progress(&self.progress) {
                break;
            }
        }
        Ok(self.progress)
    }

    /// Hôtes en conflit (ordre alphabétique, au plus [`CONFLICT_HOSTS_SHOWN`]).
    pub fn conflict_hosts(&self) -> Vec<String> {
        self.conflict_hosts.iter().take(CONFLICT_HOSTS_SHOWN).cloned().collect()
    }

    /// Nombre d'hôtes distincts en conflit.
    pub fn conflict_host_count(&self) -> usize {
        self.conflict_hosts.len()
    }

    /// Résumé JSON : progression + `conflictHosts` + `conflictHostCount` +
    /// `format` (identifiant) et `formatLabel` (libellé affiché).
    pub fn summary_json(&self) -> serde_json::Value {
        let mut v = self.progress.to_json();
        v["conflictHosts"] = serde_json::json!(self.conflict_hosts());
        v["conflictHostCount"] = serde_json::json!(self.conflict_host_count());
        v["format"] = serde_json::json!(self.format.id());
        v["formatLabel"] = serde_json::json!(self.format.label());
        v
    }
}

/// Résumé en une phrase (toast, journal) : « 12 importés, 3 déjà présents… ».
pub fn summary_text(p: &Progress) -> String {
    let mut parts = vec![format!("{} importé{}", p.imported, plural(p.imported))];
    if p.duplicates > 0 {
        parts.push(format!("{} déjà présent{}", p.duplicates, plural(p.duplicates)));
    }
    if p.conflicts > 0 {
        parts.push(format!("{} conflit{} (existant conservé)", p.conflicts, plural(p.conflicts)));
    }
    if p.invalid > 0 {
        parts.push(format!("{} ignoré{}", p.invalid, plural(p.invalid)));
    }
    parts.join(", ")
}

fn plural(n: usize) -> &'static str {
    if n > 1 { "s" } else { "" }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// Puits en mémoire, même règle que `vault::Vault::import_passwords`.
    #[derive(Default)]
    struct Mem {
        rows: HashMap<(String, String), Vec<String>>,
        batches: Vec<usize>,
        fail_next: bool,
    }

    impl Mem {
        fn sink(&mut self, chunk: &[Login]) -> Result<Vec<Outcome>, &'static str> {
            if std::mem::take(&mut self.fail_next) {
                return Err("disque plein");
            }
            self.batches.push(chunk.len());
            Ok(chunk
                .iter()
                .map(|l| {
                    let pws = self.rows.entry((l.host.clone(), l.username.clone())).or_default();
                    if pws.contains(&l.password) {
                        Outcome::Duplicate
                    } else if !pws.is_empty() {
                        Outcome::Conflict
                    } else {
                        pws.push(l.password.clone());
                        Outcome::Imported
                    }
                })
                .collect())
        }
    }

    fn import(csv: &str) -> PasswordImport {
        PasswordImport::from_bytes(csv.as_bytes().to_vec()).expect("csv")
    }

    fn run_all(imp: &mut PasswordImport, mem: &mut Mem) -> Progress {
        imp.run(BATCH_SIZE, |c| mem.sink(c), |_| true).expect("run")
    }

    /// Export de Chrome (bureau et Android) : BOM absent, LF, `note`.
    const CHROME: &str = "name,url,username,password,note\n\
        github.com,https://github.com/session,alice,gh-pw,\n\
        accounts.google.com,https://accounts.google.com/signin,alice@gmail.com,\"g,pw\",\"note\nsur deux lignes\"\n\
        ,android://hash@com.example.app/,alice,app-pw,\n";

    /// Export de Brave : BOM, CRLF, colonnes dans un autre ordre, sans `note`.
    const BRAVE: &str = "\u{feff}url,name,password,username\r\n\
        https://github.com/login,github.com,gh-pw,alice\r\n\
        https://www.example.org/,example,\"q\"\"uote\",bob\r\n\
        https://nopw.example/,x,,carol\r\n";

    #[test]
    fn chrome_export() {
        let mut imp = import(CHROME);
        assert_eq!(imp.progress(), Progress { total: 2, invalid: 1, ..Progress::default() });
        let p = run_all(&mut imp, &mut Mem::default());
        assert_eq!((p.done, p.imported, p.duplicates, p.conflicts, p.invalid), (2, 2, 0, 0, 1));
        assert!(imp.is_finished() && p.is_complete());
    }

    #[test]
    fn brave_export_then_chrome_dedupes() {
        let mut mem = Mem::default();
        let p = run_all(&mut import(BRAVE), &mut mem);
        assert_eq!((p.imported, p.invalid), (2, 1));
        assert!(mem.rows[&("www.example.org".into(), "bob".into())].contains(&"q\"uote".to_string()));
        // github.com/alice déjà présent avec le même mot de passe.
        let p = run_all(&mut import(CHROME), &mut mem);
        assert_eq!((p.imported, p.duplicates, p.conflicts), (1, 1, 0));
    }

    #[test]
    fn reimport_is_idempotent_and_conflicts_listed() {
        let mut mem = Mem::default();
        run_all(&mut import(CHROME), &mut mem);
        let p = run_all(&mut import(CHROME), &mut mem);
        assert_eq!((p.imported, p.duplicates), (0, 2));

        let changed = "name,url,username,password\nx,https://github.com/,alice,NEW\nx,https://b.org/,z,1\nx,https://b.org/,z,2\n";
        let mut imp = import(changed);
        let p = run_all(&mut imp, &mut mem);
        assert_eq!((p.imported, p.duplicates, p.conflicts), (1, 0, 2));
        assert_eq!(imp.conflict_hosts(), vec!["b.org".to_string(), "github.com".to_string()]);
        assert_eq!(imp.conflict_host_count(), 2);
        // L'existant est conservé.
        assert_eq!(mem.rows[&("github.com".into(), "alice".into())], vec!["gh-pw".to_string()]);
        let s = imp.summary_json();
        assert_eq!(s["conflicts"], 2);
        assert_eq!(s["conflictHosts"][1], "github.com");
        assert_eq!(summary_text(&p), "1 importé, 2 conflits (existant conservé)");
    }

    #[test]
    fn batches_and_progress() {
        let mut csv = String::from("name,url,username,password,note\n");
        for i in 0..120 {
            csv.push_str(&format!("s{i},https://s{i}.example/,u{i},p{i},\n"));
        }
        let mut imp = import(&csv);
        let mut mem = Mem::default();
        let mut seen = Vec::new();
        let p = imp
            .run(BATCH_SIZE, |c| mem.sink(c), |p| {
                seen.push((p.done, p.per_mille()));
                true
            })
            .expect("run");
        assert_eq!(mem.batches, vec![50, 50, 20]);
        assert_eq!(seen, vec![(50, 416), (100, 833), (120, 1000)]);
        assert_eq!(p.imported, 120);
        // Ordre du fichier conservé.
        assert!(mem.rows.contains_key(&("s0.example".into(), "u0".into())));
    }

    #[test]
    fn cancel_between_batches_and_sink_error() {
        let mut csv = String::from("url,username,password\n");
        for i in 0..75 {
            csv.push_str(&format!("https://h{i}.example/,u,p\n"));
        }
        let mut imp = import(&csv);
        let mut mem = Mem::default();
        let p = imp.run(BATCH_SIZE, |c| mem.sink(c), |_| false).expect("run");
        assert_eq!((p.done, p.imported), (50, 50));
        assert!(!imp.is_finished());

        mem.fail_next = true;
        assert_eq!(imp.step(BATCH_SIZE, |c| mem.sink(c)), Err("disque plein"));
        assert_eq!(imp.progress().done, 50, "lot rejoué intact");
        assert_eq!(imp.step(BATCH_SIZE, |c| mem.sink(c)), Ok(false));
        assert_eq!(imp.progress().imported, 75);
    }

    #[test]
    fn rejects_bad_files() {
        assert_eq!(PasswordImport::from_bytes(vec![0xff, 0xfe, 0x00]).unwrap_err(), ImportError::NotUtf8);
        assert_eq!(
            PasswordImport::from_bytes(b"title,link\na,b\n".to_vec()).unwrap_err(),
            ImportError::NotPasswordExport
        );
        assert_eq!(PasswordImport::from_bytes(Vec::new()).unwrap_err(), ImportError::NotPasswordExport);
        assert_eq!(
            PasswordImport::from_bytes(vec![b'a'; MAX_CSV_BYTES + 1]).unwrap_err(),
            ImportError::TooLarge
        );
        assert!(ImportError::TooLarge.to_string().contains("10 Mo"));
    }

    /// Le même identifiant exporté de Firefox puis de Bitwarden : dédoublonné
    /// d'un format à l'autre (même hôte, même identifiant, même mot de passe).
    #[test]
    fn cross_format_dedup_and_format_in_summary() {
        let mut mem = Mem::default();
        let ff = "url,username,password,httpRealm,formActionOrigin,guid,timeCreated,timeLastUsed,timePasswordChanged\r\n\
            https://github.com,alice,gh-pw,,https://github.com,{a},1,1,1\r\n";
        let mut imp = import(ff);
        assert_eq!(imp.format(), CsvFormat::Firefox);
        assert_eq!(run_all(&mut imp, &mut mem).imported, 1);
        assert_eq!(imp.summary_json()["format"], "firefox");
        let bw = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
            ,,login,GitHub,,,0,https://github.com/login,alice,gh-pw,\n,,login,GitLab,,,0,https://gitlab.com,alice,gl,\n";
        let mut imp = import(bw);
        let p = run_all(&mut imp, &mut mem);
        assert_eq!((p.imported, p.duplicates), (1, 1));
        assert_eq!(imp.summary_json()["formatLabel"], "Bitwarden");
    }

    #[test]
    fn empty_export_is_complete() {
        let imp = import("name,url,username,password,note\n");
        assert!(imp.is_finished());
        assert_eq!(imp.progress().per_mille(), 1000);
        assert_eq!(imp.progress().to_json()["finished"], true);
    }
}
