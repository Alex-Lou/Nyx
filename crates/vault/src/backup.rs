//! Sauvegarde chiffrée du coffre (« Sauvegarde du coffre »), fichier
//! `nyx-sauvegarde-AAAA-MM-JJ.nyxbak`.
//!
//! Contenu : mots de passe, favoris, adresses, réglages synchronisables
//! (jamais les réglages `local.*`), et l'historique si demandé — exactement
//! les enregistrements de la synchronisation ([`Record`] : uuid, HLC,
//! pierres tombales). La restauration les applique avec la MÊME règle que
//! la synchronisation ([`crate::sync::apply`], « dernier écrivain gagne ») :
//! une donnée plus récente du coffre n'est jamais écrasée par une copie
//! plus ancienne de la sauvegarde.
//!
//! Format (version 1), tout l'en-tête est authentifié (données associées) :
//!
//! ```text
//! "NYXBAK" | version u8 = 1 | kdf u8 = 1 (Argon2id v0x13)
//! | m_kib u32 BE | t u32 BE | p u32 BE | sel (16) | nonce (24)
//! | XChaCha20-Poly1305(clé, nonce, JSON, aad = en-tête)
//! ```
//!
//! Clé = Argon2id(phrase de passe, sel), 32 octets ; paramètres par défaut
//! 64 Mio, 3 passes, 1 voie (au-dessus des recommandations OWASP 2023).
//! À la lecture, des paramètres hors bornes sont refusés AVANT tout calcul
//! (un fichier piégé ne peut pas réclamer 4 Go de mémoire). Sans la phrase
//! de passe, le fichier est illisible : personne ne peut la récupérer.
//!
//! Hygiène : clé et texte clair dans des tampons effacés à la destruction
//! (`zeroize`) ; la phrase de passe appartient à l'appelant (voir
//! [`crate::Passphrase`]). Les `String` des enregistrements déchiffrés ne
//! sont pas effacées une à une (limite assumée, comme la synchronisation).

use std::collections::BTreeMap;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::sync::{ApplyStats, Record, Table};
use crate::Vault;

/// Signature du fichier.
pub const MAGIC: &[u8; 6] = b"NYXBAK";
/// Version du format écrite par cette version de Nyx.
pub const FORMAT_VERSION: u8 = 1;
/// Extension des fichiers de sauvegarde.
pub const EXTENSION: &str = "nyxbak";
/// Type MIME proposé au sélecteur de fichiers (contenu opaque).
pub const MIME: &str = "application/octet-stream";
/// Longueur minimale de la phrase de passe (le fichier peut être attaqué
/// hors ligne : plus exigeant que le mot de passe principal).
pub const MIN_PASSPHRASE_CHARS: usize = 12;
/// Taille maximale d'un fichier de sauvegarde lu.
pub const MAX_FILE_BYTES: usize = 256 << 20;
/// Avertissement à afficher à l'export comme à la restauration.
pub const WARNING: &str = "Sans la phrase de passe, la sauvegarde est illisible : personne ne peut la récupérer.";

const KDF_ARGON2ID: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const HEADER_LEN: usize = MAGIC.len() + 2 + 12 + SALT_LEN + NONCE_LEN;
/// Enregistrements appliqués par transaction à la restauration.
const APPLY_CHUNK: usize = 500;

/// Paramètres Argon2id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    /// Mémoire, en Kio.
    pub m_kib: u32,
    /// Nombre de passes.
    pub t: u32,
    /// Parallélisme (voies).
    pub p: u32,
}

impl KdfParams {
    /// Paramètres écrits par défaut : 64 Mio, 3 passes, 1 voie.
    pub const DEFAULT: KdfParams = KdfParams { m_kib: 64 * 1024, t: 3, p: 1 };
}

/// Bornes acceptées à la lecture.
#[derive(Debug, Clone, Copy)]
struct Limits {
    min: KdfParams,
    max: KdfParams,
}

impl Limits {
    const PROD: Limits =
        Limits { min: KdfParams { m_kib: 19 * 1024, t: 2, p: 1 }, max: KdfParams { m_kib: 1024 * 1024, t: 16, p: 8 } };

    fn accept(&self, k: KdfParams) -> bool {
        (self.min.m_kib..=self.max.m_kib).contains(&k.m_kib)
            && (self.min.t..=self.max.t).contains(&k.t)
            && (self.min.p..=self.max.p).contains(&k.p)
    }
}

/// Échec d'une sauvegarde ou d'une restauration (messages affichables,
/// jamais de secret dedans).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupError {
    /// Phrase de passe refusée à l'export (trop courte, différente…).
    WeakPassphrase(&'static str),
    /// Ce n'est pas une sauvegarde Nyx.
    NotABackup,
    /// Sauvegarde d'un format plus récent (ou inconnu).
    UnsupportedVersion(u8),
    /// En-tête incohérent ou paramètres hors bornes.
    Corrupt,
    /// Phrase de passe incorrecte, ou fichier altéré (indiscernables).
    WrongPassphraseOrTampered,
    /// Fichier trop gros.
    TooLarge,
    /// Erreur du coffre ou interne.
    Failed(String),
}

impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WeakPassphrase(why) => f.write_str(why),
            Self::NotABackup => f.write_str("Ce fichier n'est pas une sauvegarde Nyx"),
            Self::UnsupportedVersion(v) => {
                write!(f, "Sauvegarde au format {v}, non pris en charge : mettez Nyx à jour")
            }
            Self::Corrupt => f.write_str("Sauvegarde endommagée"),
            Self::WrongPassphraseOrTampered => f.write_str("Phrase de passe incorrecte, ou fichier modifié"),
            Self::TooLarge => f.write_str("Fichier trop volumineux pour une sauvegarde Nyx"),
            Self::Failed(e) => write!(f, "Sauvegarde impossible : {e}"),
        }
    }
}

impl std::error::Error for BackupError {}

fn failed(e: impl std::fmt::Display) -> BackupError {
    BackupError::Failed(e.to_string())
}

/// Comparaison en temps constant (longueurs publiques).
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let diff = a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y));
    std::hint::black_box(diff) == 0
}

/// Contrôle d'une phrase de passe d'export (et de sa confirmation).
pub fn check_passphrase(passphrase: &str, confirm: &str) -> Result<(), BackupError> {
    if passphrase.trim().is_empty() {
        return Err(BackupError::WeakPassphrase("La phrase de passe est vide"));
    }
    if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(BackupError::WeakPassphrase("La phrase de passe doit faire au moins 12 caractères"));
    }
    if !ct_eq(passphrase.as_bytes(), confirm.as_bytes()) {
        return Err(BackupError::WeakPassphrase("Les phrases de passe ne correspondent pas"));
    }
    Ok(())
}

/// Nom de fichier proposé : `nyx-sauvegarde-AAAA-MM-JJ.nyxbak`.
pub fn file_name(date: chrono::NaiveDate) -> String {
    format!("nyx-sauvegarde-{}.{EXTENSION}", date.format("%Y-%m-%d"))
}

/// Nom de fichier du jour (date locale).
pub fn file_name_today() -> String {
    file_name(chrono::Local::now().date_naive())
}

// ── Contenu ───────────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize)]
struct Content {
    format: String,
    version: u8,
    created_ms: u64,
    history: bool,
    /// Enregistrements, chacun relu individuellement à la restauration (un
    /// type inconnu d'une version future est compté comme refusé).
    records: Vec<serde_json::Value>,
}

const CONTENT_FORMAT: &str = "nyx-sauvegarde";

/// Ce que contient une sauvegarde (avant chiffrement).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExportSummary {
    pub passwords: usize,
    pub bookmarks: usize,
    pub history: usize,
    pub addresses: usize,
    pub settings: usize,
}

/// Enregistrements à sauvegarder (pierres tombales comprises : elles
/// gardent une suppression récente gagnante à la restauration).
fn collect(vault: &Vault, history: bool) -> Result<(Vec<Record>, ExportSummary), BackupError> {
    let mut out = Vec::new();
    let mut sum = ExportSummary::default();
    for t in Table::ALL {
        if t == Table::History && !history {
            continue;
        }
        let records: Vec<Record> =
            vault.sync_changes(t, 0, usize::MAX).map_err(failed)?.into_iter().map(|c| c.record).collect();
        let live = records.iter().filter(|r| !r.deleted).count();
        match t {
            Table::Passwords => sum.passwords = live,
            Table::Bookmarks => sum.bookmarks = live,
            Table::History => sum.history = live,
            Table::Settings => sum.settings = live,
            Table::Addresses => sum.addresses = live,
        }
        out.extend(records);
    }
    Ok((out, sum))
}

// ── Chiffrement ──────────────────────────────────────────────────────────

fn derive(passphrase: &str, salt: &[u8], k: KdfParams) -> Result<Zeroizing<[u8; 32]>, BackupError> {
    let params = Params::new(k.m_kib, k.t, k.p, Some(32)).map_err(|_| BackupError::Corrupt)?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
        .map_err(|_| BackupError::Corrupt)?;
    Ok(key)
}

fn header(k: KdfParams, salt: &[u8; SALT_LEN], nonce: &[u8; NONCE_LEN]) -> Vec<u8> {
    let mut h = Vec::with_capacity(HEADER_LEN);
    h.extend_from_slice(MAGIC);
    h.push(FORMAT_VERSION);
    h.push(KDF_ARGON2ID);
    h.extend_from_slice(&k.m_kib.to_be_bytes());
    h.extend_from_slice(&k.t.to_be_bytes());
    h.extend_from_slice(&k.p.to_be_bytes());
    h.extend_from_slice(salt);
    h.extend_from_slice(nonce);
    h
}

fn random<const N: usize>() -> Result<[u8; N], BackupError> {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).map_err(|e| failed(format!("CSPRNG indisponible : {e}")))?;
    Ok(b)
}

/// Chiffre `plain` (déjà sérialisé) avec `passphrase`.
fn seal(plain: &[u8], passphrase: &str, k: KdfParams) -> Result<Vec<u8>, BackupError> {
    let salt = random::<SALT_LEN>()?;
    let nonce = random::<NONCE_LEN>()?;
    let key = derive(passphrase, &salt, k)?;
    let head = header(k, &salt, &nonce);
    let cipher = XChaCha20Poly1305::new_from_slice(key.as_ref()).map_err(failed)?;
    let ct = cipher
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: plain, aad: &head })
        .map_err(|_| failed("chiffrement"))?;
    let mut out = head;
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Déchiffre un fichier ; vérifie signature, version et bornes AVANT de
/// dériver la clé.
fn unseal(file: &[u8], passphrase: &str, limits: Limits) -> Result<Zeroizing<Vec<u8>>, BackupError> {
    if file.len() > MAX_FILE_BYTES {
        return Err(BackupError::TooLarge);
    }
    if file.len() < MAGIC.len() || &file[..MAGIC.len()] != MAGIC {
        return Err(BackupError::NotABackup);
    }
    let version = *file.get(MAGIC.len()).ok_or(BackupError::Corrupt)?;
    if version != FORMAT_VERSION {
        return Err(BackupError::UnsupportedVersion(version));
    }
    if file.len() < HEADER_LEN + 16 {
        return Err(BackupError::Corrupt);
    }
    let (head, ct) = file.split_at(HEADER_LEN);
    if head[MAGIC.len() + 1] != KDF_ARGON2ID {
        return Err(BackupError::Corrupt);
    }
    let u32_at = |i: usize| u32::from_be_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
    let base = MAGIC.len() + 2;
    let k = KdfParams { m_kib: u32_at(base), t: u32_at(base + 4), p: u32_at(base + 8) };
    if !limits.accept(k) {
        return Err(BackupError::Corrupt);
    }
    let salt = &head[base + 12..base + 12 + SALT_LEN];
    let nonce = &head[base + 12 + SALT_LEN..];
    let key = derive(passphrase, salt, k)?;
    let cipher = XChaCha20Poly1305::new_from_slice(key.as_ref()).map_err(failed)?;
    cipher
        .decrypt(XNonce::from_slice(nonce), Payload { msg: ct, aad: head })
        .map(Zeroizing::new)
        .map_err(|_| BackupError::WrongPassphraseOrTampered)
}

// ── API ───────────────────────────────────────────────────────────────────

// Deux temps, pour les coquilles : la lecture du coffre (rapide, sous le
// verrou du coffre) d'un côté, Argon2id (≈ 1 s, hors verrou, hors fil
// d'interface) de l'autre.

/// Contenu lu dans le coffre, pas encore chiffré (texte clair effacé à la
/// destruction).
pub struct Prepared {
    plain: Zeroizing<Vec<u8>>,
    pub summary: ExportSummary,
}

/// Étape 1 de l'export : lit le coffre.
pub fn prepare(vault: &Vault, history: bool) -> Result<Prepared, BackupError> {
    let (records, summary) = collect(vault, history)?;
    let records = records.iter().map(serde_json::to_value).collect::<Result<Vec<_>, _>>().map_err(failed)?;
    let content = Content {
        format: CONTENT_FORMAT.into(),
        version: FORMAT_VERSION,
        created_ms: crate::hlc::now_millis(),
        history,
        records,
    };
    let plain = Zeroizing::new(serde_json::to_vec(&content).map_err(failed)?);
    Ok(Prepared { plain, summary })
}

/// Étape 2 de l'export : contrôle la phrase de passe et chiffre (lent).
pub fn seal_prepared(prepared: Prepared, passphrase: &str, confirm: &str) -> Result<Vec<u8>, BackupError> {
    check_passphrase(passphrase, confirm)?;
    seal(&prepared.plain, passphrase, KdfParams::DEFAULT)
}

/// Sauvegarde chiffrée de `vault` (octets du fichier `.nyxbak`), en une
/// fois. `passphrase`/`confirm` sont contrôlées ici ; `history` : inclure
/// l'historique.
pub fn export(vault: &Vault, passphrase: &str, confirm: &str, history: bool) -> Result<(Vec<u8>, ExportSummary), BackupError> {
    check_passphrase(passphrase, confirm)?;
    export_with(vault, passphrase, history, KdfParams::DEFAULT)
}

fn export_with(vault: &Vault, passphrase: &str, history: bool, k: KdfParams) -> Result<(Vec<u8>, ExportSummary), BackupError> {
    let p = prepare(vault, history)?;
    Ok((seal(&p.plain, passphrase, k)?, p.summary))
}

/// Bilan d'une restauration, par table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoreReport {
    pub tables: BTreeMap<Table, ApplyStats>,
    /// Enregistrements illisibles (type inconnu d'une version future…).
    pub unreadable: usize,
    /// La sauvegarde contenait l'historique.
    pub history: bool,
    /// Date de la sauvegarde (ms epoch).
    pub created_ms: u64,
}

impl RestoreReport {
    /// Enregistrements ajoutés ou mis à jour, toutes tables.
    pub fn applied(&self) -> usize {
        self.tables.values().map(|s| s.applied).sum()
    }

    /// Phrase française pour l'utilisateur.
    pub fn message(&self) -> String {
        let n = |t: Table| self.tables.get(&t).map_or(0, |s| s.applied);
        let skipped: usize = self.tables.values().map(|s| s.skipped).sum();
        let mut parts = vec![
            format!("{} mot(s) de passe", n(Table::Passwords)),
            format!("{} favori(s)", n(Table::Bookmarks)),
            format!("{} adresse(s)", n(Table::Addresses)),
            format!("{} réglage(s)", n(Table::Settings)),
        ];
        if self.history {
            parts.push(format!("{} visite(s)", n(Table::History)));
        }
        let mut s = format!("Restauré : {}", parts.join(", "));
        if skipped > 0 {
            s.push_str(&format!(" · {skipped} déjà à jour ou plus récent(s) ici, conservé(s)"));
        }
        let rejected: usize = self.tables.values().map(|s| s.rejected).sum::<usize>() + self.unreadable;
        if rejected > 0 {
            s.push_str(&format!(" · {rejected} ignoré(s)"));
        }
        s
    }
}

/// Restaure `file` dans `vault` avec la règle de la synchronisation
/// (« dernier écrivain gagne » par enregistrement, jamais d'écrasement
/// aveugle). Rien n'est écrit si la phrase de passe ou le fichier est
/// refusé.
pub fn restore(vault: &Vault, file: &[u8], passphrase: &str) -> Result<RestoreReport, BackupError> {
    restore_with(vault, file, passphrase, Limits::PROD)
}

/// Sauvegarde déchiffrée et vérifiée, pas encore appliquée.
pub struct Opened {
    content: Content,
}

/// Étape 1 de la restauration : déchiffre et vérifie (lent, sans coffre).
pub fn open(file: &[u8], passphrase: &str) -> Result<Opened, BackupError> {
    open_with(file, passphrase, Limits::PROD)
}

fn open_with(file: &[u8], passphrase: &str, limits: Limits) -> Result<Opened, BackupError> {
    let plain = unseal(file, passphrase, limits)?;
    let content: Content = serde_json::from_slice(&plain).map_err(|_| BackupError::Corrupt)?;
    drop(plain);
    if content.format != CONTENT_FORMAT {
        return Err(BackupError::Corrupt);
    }
    if content.version != FORMAT_VERSION {
        return Err(BackupError::UnsupportedVersion(content.version));
    }
    Ok(Opened { content })
}

fn restore_with(vault: &Vault, file: &[u8], passphrase: &str, limits: Limits) -> Result<RestoreReport, BackupError> {
    apply(vault, open_with(file, passphrase, limits)?)
}

/// Étape 2 de la restauration : fusion dans le coffre (rapide).
pub fn apply(vault: &Vault, opened: Opened) -> Result<RestoreReport, BackupError> {
    let content = opened.content;
    let mut report = RestoreReport { history: content.history, created_ms: content.created_ms, ..Default::default() };
    let mut by_table: BTreeMap<Table, Vec<Record>> = BTreeMap::new();
    for v in content.records {
        match serde_json::from_value::<Record>(v) {
            Ok(r) => by_table.entry(r.table()).or_default().push(r),
            Err(_) => report.unreadable += 1,
        }
    }
    for (t, records) in by_table {
        let total = report.tables.entry(t).or_default();
        for chunk in records.chunks(APPLY_CHUNK) {
            let s = vault.sync_apply(chunk, None).map_err(failed)?;
            total.applied += s.applied;
            total.skipped += s.skipped;
            total.rejected += s.rejected;
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Address, Bookmark, Password, RecordData};
    use std::path::PathBuf;

    /// Paramètres légers pour les tests (mêmes chemins de code).
    const FAST: KdfParams = KdfParams { m_kib: 256, t: 1, p: 1 };
    const TEST_LIMITS: Limits = Limits { min: FAST, max: KdfParams { m_kib: 64 * 1024, t: 4, p: 2 } };
    const PASS: &str = "correct horse battery staple";

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir().join(format!("nyx_vault_backup_{}_{name}.db", std::process::id()));
            for ext in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{ext}", p.display()));
            }
            Self(p)
        }
        fn open(&self) -> Vault {
            Vault::open(&self.0, "pw").unwrap()
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            for ext in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{ext}", self.0.display()));
            }
        }
    }

    fn filled(v: &Vault) {
        v.add_password(&Password::new("bank.fr", "alex", "s3cret")).unwrap();
        v.add_bookmark(&Bookmark::new("https://rust-lang.org", "Rust")).unwrap();
        v.push_history("https://a.org", "A").unwrap();
        v.set_setting("app_settings", "engine=brave").unwrap();
        v.set_setting("local.window", "jamais exporté").unwrap();
        v.save_address(&Address { label: "Maison".into(), city: "Paris".into(), ..Address::default() }).unwrap();
    }

    fn export_fast(v: &Vault, history: bool) -> Vec<u8> {
        export_with(v, PASS, history, FAST).unwrap().0
    }

    #[test]
    fn aller_retour_complet() {
        let (ta, tb) = (Tmp::new("rt_a"), Tmp::new("rt_b"));
        let a = ta.open();
        filled(&a);
        let (file, sum) = export_with(&a, PASS, true, FAST).unwrap();
        assert_eq!(sum, ExportSummary { passwords: 1, bookmarks: 1, history: 1, addresses: 1, settings: 1 });
        assert_eq!(&file[..6], MAGIC);
        assert!(!file.windows(6).any(|w| w == b"s3cret"), "aucun secret en clair");
        assert!(!file.windows(5).any(|w| w == b"Paris"));

        let b = tb.open();
        let r = restore_with(&b, &file, PASS, TEST_LIMITS).unwrap();
        assert_eq!(r.applied(), 5);
        assert!(r.history);
        assert_eq!(b.passwords_for("bank.fr").unwrap()[0].password, "s3cret");
        assert_eq!(b.list_bookmarks().unwrap().len(), 1);
        assert_eq!(b.recent_history(10).unwrap().len(), 1);
        assert_eq!(b.list_addresses().unwrap()[0].city, "Paris");
        assert_eq!(b.setting("app_settings").unwrap().as_deref(), Some("engine=brave"));
        assert_eq!(b.setting("local.window").unwrap(), None, "réglage local jamais sauvegardé");
        assert!(r.message().starts_with("Restauré : 1 mot(s) de passe"), "{}", r.message());

        // Restaurer une seconde fois : rien ne change (idempotent).
        let again = restore_with(&b, &file, PASS, TEST_LIMITS).unwrap();
        assert_eq!(again.applied(), 0);
        assert!(again.message().contains("déjà à jour"));
    }

    #[test]
    fn historique_optionnel() {
        let (ta, tb) = (Tmp::new("h_a"), Tmp::new("h_b"));
        let a = ta.open();
        filled(&a);
        let (file, sum) = export_with(&a, PASS, false, FAST).unwrap();
        assert_eq!(sum.history, 0);
        let b = tb.open();
        let r = restore_with(&b, &file, PASS, TEST_LIMITS).unwrap();
        assert!(!r.history);
        assert!(b.recent_history(10).unwrap().is_empty());
        assert_eq!(b.passwords_for("bank.fr").unwrap().len(), 1);
    }

    #[test]
    fn mauvaise_phrase_de_passe_rien_n_est_ecrit() {
        let (ta, tb) = (Tmp::new("bad_a"), Tmp::new("bad_b"));
        let a = ta.open();
        filled(&a);
        let file = export_fast(&a, true);
        let b = tb.open();
        assert_eq!(
            restore_with(&b, &file, "autre phrase de passe", TEST_LIMITS),
            Err(BackupError::WrongPassphraseOrTampered)
        );
        assert!(b.list_password_domains().unwrap().is_empty());
    }

    #[test]
    fn fichier_altere_refuse() {
        let t = Tmp::new("tamper");
        let a = t.open();
        filled(&a);
        let file = export_fast(&a, false);
        // Un octet modifié n'importe où (en-tête compris, sauf signature et
        // version qui ont leurs propres erreurs) : refusé.
        for i in [MAGIC.len() + 2 + 12, HEADER_LEN - 1, HEADER_LEN, file.len() / 2, file.len() - 1] {
            let mut bad = file.clone();
            bad[i] ^= 0x01;
            assert_eq!(restore_with(&a, &bad, PASS, TEST_LIMITS), Err(BackupError::WrongPassphraseOrTampered), "{i}");
        }
        // Tronqué.
        assert!(restore_with(&a, &file[..file.len() - 1], PASS, TEST_LIMITS).is_err());
        assert_eq!(restore_with(&a, &file[..HEADER_LEN], PASS, TEST_LIMITS), Err(BackupError::Corrupt));
        // Paramètres de dérivation modifiés → hors bornes ou tag invalide.
        let mut bad = file.clone();
        bad[MAGIC.len() + 2] = 0xFF; // m_kib énorme
        assert_eq!(restore_with(&a, &bad, PASS, TEST_LIMITS), Err(BackupError::Corrupt));
        let mut bad = file.clone();
        bad[MAGIC.len() + 1] = 9; // autre KDF
        assert_eq!(restore_with(&a, &bad, PASS, TEST_LIMITS), Err(BackupError::Corrupt));
    }

    #[test]
    fn version_et_signature() {
        let t = Tmp::new("version");
        let a = t.open();
        let file = export_fast(&a, false);
        let mut v2 = file.clone();
        v2[MAGIC.len()] = 2;
        assert_eq!(restore_with(&a, &v2, PASS, TEST_LIMITS), Err(BackupError::UnsupportedVersion(2)));
        assert!(BackupError::UnsupportedVersion(2).to_string().contains("mettez Nyx à jour"));
        assert_eq!(restore_with(&a, b"PK\x03\x04 zip", PASS, TEST_LIMITS), Err(BackupError::NotABackup));
        assert_eq!(restore_with(&a, b"", PASS, TEST_LIMITS), Err(BackupError::NotABackup));
        assert_eq!(restore_with(&a, b"NYXBAK", PASS, TEST_LIMITS), Err(BackupError::Corrupt));
        // Bornes de production : des paramètres faibles sont refusés.
        assert_eq!(restore(&a, &file, PASS), Err(BackupError::Corrupt));
    }

    #[test]
    fn bornes_de_production() {
        assert!(Limits::PROD.accept(KdfParams::DEFAULT));
        assert!(!Limits::PROD.accept(KdfParams { m_kib: 4 * 1024 * 1024, t: 3, p: 1 }), "4 Gio refusés");
        assert!(!Limits::PROD.accept(KdfParams { m_kib: 64 * 1024, t: 1000, p: 1 }));
        assert!(!Limits::PROD.accept(KdfParams { m_kib: 1024, t: 3, p: 1 }));
        assert!(!Limits::PROD.accept(KdfParams { m_kib: 64 * 1024, t: 3, p: 0 }));
    }

    #[test]
    fn fusion_jamais_aveugle() {
        // La sauvegarde contient une valeur ANCIENNE : la valeur plus récente
        // du coffre est conservée ; une suppression plus récente aussi.
        let t = Tmp::new("merge");
        let v = t.open();
        let id = v.add_password(&Password::new("x.org", "u", "ancien")).unwrap();
        v.add_bookmark(&Bookmark::new("https://keep.org", "K")).unwrap();
        let file = export_fast(&v, false);
        std::thread::sleep(std::time::Duration::from_millis(2));
        v.update_password(id, "récent").unwrap();
        let bid = v.list_bookmarks().unwrap()[0].id.unwrap();
        v.delete_bookmark(bid).unwrap();
        v.add_bookmark(&Bookmark::new("https://new.org", "N")).unwrap();

        let r = restore_with(&v, &file, PASS, TEST_LIMITS).unwrap();
        assert_eq!(r.applied(), 0, "{r:?}");
        assert_eq!(v.passwords_for("x.org").unwrap()[0].password, "récent");
        let urls: Vec<String> = v.list_bookmarks().unwrap().into_iter().map(|b| b.url).collect();
        assert_eq!(urls, vec!["https://new.org".to_string()], "suppression récente conservée, ajout récent gardé");
    }

    #[test]
    fn plus_recent_dans_la_sauvegarde_gagne() {
        // Coffre A sauvegardé après une édition plus récente que celle du
        // coffre B : B prend la valeur de la sauvegarde.
        let (ta, tb) = (Tmp::new("newer_a"), Tmp::new("newer_b"));
        let (a, b) = (ta.open(), tb.open());
        let id = a.add_password(&Password::new("y.org", "u", "v1")).unwrap();
        let first = export_fast(&a, false);
        restore_with(&b, &first, PASS, TEST_LIMITS).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        a.update_password(id, "v2").unwrap();
        let second = export_fast(&a, false);
        let r = restore_with(&b, &second, PASS, TEST_LIMITS).unwrap();
        assert_eq!(r.tables[&Table::Passwords].applied, 1);
        assert_eq!(b.passwords_for("y.org").unwrap()[0].password, "v2");
    }

    #[test]
    fn enregistrement_inconnu_compte_sans_bloquer() {
        let t = Tmp::new("unknown");
        let v = t.open();
        let rec = Record {
            uuid: crate::sync::setting_uuid("k"),
            updated_at: crate::hlc::from_millis(crate::hlc::now_millis()),
            deleted: false,
            origin_device: "d".into(),
            data: RecordData::Setting { key: "k".into(), value: "v".into() },
        };
        let content = Content {
            format: CONTENT_FORMAT.into(),
            version: FORMAT_VERSION,
            created_ms: 1,
            history: false,
            records: vec![serde_json::to_value(&rec).unwrap(), serde_json::json!({"t": "futur", "x": 1})],
        };
        let file = seal(&serde_json::to_vec(&content).unwrap(), PASS, FAST).unwrap();
        let r = restore_with(&v, &file, PASS, TEST_LIMITS).unwrap();
        assert_eq!((r.applied(), r.unreadable), (1, 1));
        assert_eq!(v.setting("k").unwrap().as_deref(), Some("v"));
        // Contenu chiffré valide mais d'un autre format : refusé.
        let other = seal(br#"{"format":"autre","version":1,"created_ms":0,"history":false,"records":[]}"#, PASS, FAST)
            .unwrap();
        assert_eq!(restore_with(&v, &other, PASS, TEST_LIMITS), Err(BackupError::Corrupt));
    }

    #[test]
    fn phrase_de_passe_controlee() {
        assert!(matches!(check_passphrase("", ""), Err(BackupError::WeakPassphrase(_))));
        assert!(matches!(check_passphrase("court", "court"), Err(BackupError::WeakPassphrase(_))));
        assert!(matches!(check_passphrase(PASS, "autre chose encore"), Err(BackupError::WeakPassphrase(_))));
        assert_eq!(check_passphrase(PASS, PASS), Ok(()));
        let t = Tmp::new("weak");
        assert!(export(&t.open(), "court", "court", false).is_err());
        assert!(ct_eq(b"abc", b"abc") && !ct_eq(b"abc", b"abd") && !ct_eq(b"abc", b"ab"));
    }

    #[test]
    fn en_deux_temps() {
        let (ta, tb) = (Tmp::new("two_a"), Tmp::new("two_b"));
        let a = ta.open();
        filled(&a);
        let p = prepare(&a, false).unwrap();
        assert_eq!(p.summary.passwords, 1);
        assert!(matches!(seal_prepared(prepare(&a, false).unwrap(), "court", "court"), Err(BackupError::WeakPassphrase(_))));
        let file = seal_prepared(p, PASS, PASS).unwrap();
        let opened = open(&file, PASS).unwrap();
        let r = apply(&tb.open(), opened).unwrap();
        assert_eq!(r.tables[&Table::Passwords].applied, 1);
        assert!(matches!(open(&file, "mauvaise phrase de passe"), Err(BackupError::WrongPassphraseOrTampered)));
    }

    #[test]
    fn nom_de_fichier() {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        assert_eq!(file_name(d), "nyx-sauvegarde-2026-12-04.nyxbak");
        assert!(file_name_today().starts_with("nyx-sauvegarde-"));
    }

    #[test]
    fn parametres_par_defaut_reels() {
        // Une fois avec les vrais paramètres (64 Mio, 3 passes).
        let t = Tmp::new("default");
        let v = t.open();
        v.add_password(&Password::new("z.org", "u", "p")).unwrap();
        let (file, _) = export(&v, PASS, PASS, false).unwrap();
        let base = MAGIC.len() + 2;
        assert_eq!(&file[base..base + 4], &(64u32 * 1024).to_be_bytes());
        let r = restore(&v, &file, PASS).unwrap();
        assert_eq!(r.applied(), 0);
    }
}
