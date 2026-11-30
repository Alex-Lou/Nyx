//! Mises à jour intégrées de Nyx (Windows + Android) — logique de confiance,
//! pure : aucune E/S réseau, seulement ce que les coquilles lui passent.
//!
//! Modèle de menace : le réseau, le contenu de GitHub Pages et même les
//! fichiers d'une Release peuvent être contrôlés par un attaquant. La seule
//! ancre de confiance est la clé Ed25519 de signature des mises à jour,
//! détenue uniquement dans un secret de la CI ; sa clé publique est
//! compilée dans les applis (`assets/update-pubkey.txt`).
//!
//! Chaîne de vérification :
//!   1. `latest.json` (≤ 16 Kio) + `latest.json.sig` (Ed25519 détachée, en
//!      base64, sur les octets EXACTS du manifeste) → [`verify`] : signature
//!      stricte (`verify_strict`), puis schéma, version `vX.Y.Z`, cohérence
//!      `version_code`, URL de téléchargement figée au dépôt public ET au
//!      même tag, SHA-256 et taille bornée ;
//!   2. anti-retour arrière : [`is_newer`] (version strictement supérieure
//!      à celle qui tourne) ;
//!   3. le fichier téléchargé n'est utilisé qu'après [`verify_file`] /
//!      [`StreamHasher`] : taille exacte + SHA-256 du manifeste signé.
//!
//! Sans clé publique compilée (fichier vide, absent du contenu ou invalide),
//! [`embedded_key`] rend `None` : le module de mise à jour est désactivé et
//! les coquilles ne font AUCUN appel réseau.

use std::fmt;
use std::io::Read;
use std::path::Path;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Manifeste publié à la racine du site (GitHub Pages de nyx-releases).
pub const MANIFEST_URL: &str = "https://alex-lou.github.io/nyx-releases/latest.json";
/// Signature détachée du manifeste.
pub const SIGNATURE_URL: &str = "https://alex-lou.github.io/nyx-releases/latest.json.sig";
/// Page de téléchargement (repli manuel).
pub const DOWNLOAD_PAGE: &str = "https://alex-lou.github.io/nyx-releases/";
/// Seul préfixe admis pour les fichiers : Releases du dépôt public. Suivi du
/// tag annoncé puis de `/`, contrôlé par [`verify`].
pub const RELEASE_PREFIX: &str = "https://github.com/Alex-Lou/nyx-releases/releases/download/";

/// Version du format de `latest.json` comprise par cette version de Nyx.
pub const SCHEMA: u32 = 1;
/// Taille maximale du manifeste.
pub const MAX_MANIFEST_BYTES: usize = 16 * 1024;
/// Taille maximale du fichier de signature (88 caractères + blancs attendus).
pub const MAX_SIGNATURE_BYTES: usize = 1024;
/// Notes de version : 2 Kio maximum.
pub const MAX_NOTES_BYTES: usize = 2048;
/// Taille maximale d'un fichier de mise à jour (exe ou APK).
pub const MAX_ASSET_BYTES: u64 = 300 * 1024 * 1024;
/// Intervalle minimal entre deux vérifications automatiques.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

/// Clé publique compilée (base64 des 32 octets bruts ; vide = désactivé).
const EMBEDDED_PUBKEY: &str = include_str!("../../../assets/update-pubkey.txt");
/// Version de ce build (fichier `VERSION` du dépôt, ex. `v0.3.2`).
const BUILD_VERSION: &str = include_str!("../../../VERSION");

/// Erreur de vérification (message affichable, en français).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Manifeste, signature ou fichier plus gros que la limite.
    TooLarge,
    /// Signature illisible (base64 ou longueur).
    SignatureEncoding,
    /// Signature invalide pour cette clé (manifeste modifié ou autre clé).
    BadSignature,
    /// Clé publique illisible.
    BadKey,
    /// JSON mal formé ou champ inattendu.
    Malformed(String),
    /// Format de manifeste inconnu.
    Schema(u32),
    /// Version non conforme à `vX.Y.Z`.
    Version(String),
    /// `version_code` incohérent avec la version.
    VersionCode { expected: u32, found: u32 },
    /// Notes de version trop longues.
    Notes,
    /// Date de publication invalide.
    PublishedAt,
    /// URL hors du dépôt public ou d'un autre tag.
    Url(&'static str),
    /// Empreinte SHA-256 mal formée.
    Sha256Format(&'static str),
    /// Taille annoncée nulle ou supérieure à la limite.
    Size(&'static str),
    /// Lecture du fichier impossible.
    Io(String),
    /// Le fichier téléchargé n'a pas la taille annoncée.
    SizeMismatch { expected: u64, actual: u64 },
    /// Le fichier téléchargé n'a pas l'empreinte annoncée.
    HashMismatch,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => f.write_str("fichier de mise à jour trop volumineux"),
            Self::SignatureEncoding => f.write_str("signature de mise à jour illisible"),
            Self::BadSignature => f.write_str("signature de mise à jour invalide"),
            Self::BadKey => f.write_str("clé publique de mise à jour invalide"),
            Self::Malformed(e) => write!(f, "manifeste de mise à jour mal formé ({e})"),
            Self::Schema(s) => write!(f, "format de manifeste inconnu ({s}) : mettez Nyx à jour à la main"),
            Self::Version(v) => write!(f, "version invalide dans le manifeste : {v:?}"),
            Self::VersionCode { expected, found } => {
                write!(f, "version_code incohérent (attendu {expected}, reçu {found})")
            }
            Self::Notes => f.write_str("notes de version trop longues"),
            Self::PublishedAt => f.write_str("date de publication invalide"),
            Self::Url(p) => write!(f, "adresse de téléchargement {p} non autorisée"),
            Self::Sha256Format(p) => write!(f, "empreinte SHA-256 {p} mal formée"),
            Self::Size(p) => write!(f, "taille du fichier {p} invalide"),
            Self::Io(e) => write!(f, "lecture du fichier impossible : {e}"),
            Self::SizeMismatch { expected, actual } => {
                write!(f, "taille du fichier inattendue ({actual} octets au lieu de {expected})")
            }
            Self::HashMismatch => f.write_str("empreinte SHA-256 du fichier incorrecte : fichier rejeté"),
        }
    }
}

impl std::error::Error for Error {}

// ── Versions ────────────────────────────────────────────────────────────

/// Version `X.Y.Z` (ordre lexicographique des champs = ordre semver sans
/// préversion). `Y` et `Z` < 100 : `versionCode` Android = X·10000+Y·100+Z.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// Tag strict `vX.Y.Z` (celui des Releases et du manifeste).
    pub fn parse_tag(tag: &str) -> Option<Self> {
        Self::parse_bare(tag.strip_prefix('v')?)
    }

    /// Version qui tourne : `vX.Y.Z` ou `X.Y.Z` (Android `versionName`).
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        Self::parse_bare(text.strip_prefix('v').unwrap_or(text))
    }

    fn parse_bare(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let mut next = |max: u32| -> Option<u32> {
            let p = parts.next()?;
            // Chiffres ASCII seulement, sans zéro de tête (« 01 », « +1 »…).
            let ok = !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit());
            if !ok || (p.len() > 1 && p.starts_with('0')) {
                return None;
            }
            p.parse().ok().filter(|&n| n <= max)
        };
        let v = Self { major: next(999)?, minor: next(99)?, patch: next(99)? };
        parts.next().is_none().then_some(v)
    }

    /// `versionCode` Android correspondant.
    pub fn code(self) -> u32 {
        self.major * 10_000 + self.minor * 100 + self.patch
    }

    /// `vX.Y.Z`.
    pub fn tag(self) -> String {
        self.to_string()
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "v{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Version de ce build (fichier `VERSION`), `None` s'il est illisible.
pub fn build_version() -> Option<Version> {
    Version::parse_tag(BUILD_VERSION.trim())
}

// ── Clé publique ────────────────────────────────────────────────────────

/// Clé publique Ed25519 de signature des mises à jour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicKey(VerifyingKey);

impl PublicKey {
    /// Base64 standard des 32 octets bruts (sortie de `windows/update-key.sh`).
    pub fn from_base64(text: &str) -> Result<Self, Error> {
        let raw = STANDARD.decode(text.trim()).map_err(|_| Error::BadKey)?;
        let bytes: [u8; 32] = raw.try_into().map_err(|_| Error::BadKey)?;
        // Point faible (ordre ≤ 8) refusé : une telle « clé » validerait des
        // signatures triviales.
        let key = VerifyingKey::from_bytes(&bytes).map_err(|_| Error::BadKey)?;
        if key.is_weak() {
            return Err(Error::BadKey);
        }
        Ok(Self(key))
    }
}

/// Contenu du fichier de clé → clé. Lignes vides et commentaires `#`
/// ignorés ; vide, illisible ou plusieurs clés → `None` (désactivé).
fn parse_key_file(text: &str) -> Option<PublicKey> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    let key = lines.next()?;
    if lines.next().is_some() {
        return None;
    }
    PublicKey::from_base64(key).ok()
}

/// Clé compilée dans ce build ; `None` = mises à jour intégrées désactivées
/// (aucun appel réseau ne doit être fait).
pub fn embedded_key() -> Option<PublicKey> {
    parse_key_file(EMBEDDED_PUBKEY)
}

/// `true` si ce build sait vérifier des mises à jour.
pub fn enabled() -> bool {
    embedded_key().is_some()
}

// ── Manifeste ───────────────────────────────────────────────────────────

/// Fichier téléchargeable d'une plateforme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub url: String,
    /// SHA-256, 64 caractères hexadécimaux minuscules.
    pub sha256: String,
    /// Taille exacte en octets.
    pub size: u64,
}

/// `latest.json` vérifié.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    /// Tag `vX.Y.Z`.
    pub version: String,
    pub version_code: u32,
    pub published_at: String,
    pub notes: String,
    pub android: Asset,
    pub windows: Asset,
}

impl Manifest {
    /// Version annoncée (toujours lisible après [`verify`]).
    pub fn parsed_version(&self) -> Option<Version> {
        Version::parse_tag(&self.version)
    }
}

/// Vérifie signature puis contenu du manifeste. Rien n'est interprété avant
/// que la signature (sur les octets bruts) soit valide.
pub fn verify(manifest_bytes: &[u8], sig_b64: &str, key: &PublicKey) -> Result<Manifest, Error> {
    if manifest_bytes.len() > MAX_MANIFEST_BYTES || sig_b64.len() > MAX_SIGNATURE_BYTES {
        return Err(Error::TooLarge);
    }
    let raw = STANDARD.decode(sig_b64.trim()).map_err(|_| Error::SignatureEncoding)?;
    let sig = Signature::from_slice(&raw).map_err(|_| Error::SignatureEncoding)?;
    // `verify_strict` : refuse les signatures malléables et les points
    // faibles (RFC 8032 strict), contrairement à `verify`.
    key.0.verify_strict(manifest_bytes, &sig).map_err(|_| Error::BadSignature)?;
    let manifest: Manifest =
        serde_json::from_slice(manifest_bytes).map_err(|e| Error::Malformed(e.to_string()))?;
    validate(&manifest)?;
    Ok(manifest)
}

fn validate(m: &Manifest) -> Result<(), Error> {
    if m.schema != SCHEMA {
        return Err(Error::Schema(m.schema));
    }
    let version = Version::parse_tag(&m.version).ok_or_else(|| Error::Version(m.version.clone()))?;
    if m.version_code != version.code() {
        return Err(Error::VersionCode { expected: version.code(), found: m.version_code });
    }
    if m.notes.len() > MAX_NOTES_BYTES {
        return Err(Error::Notes);
    }
    if m.published_at.is_empty() || m.published_at.len() > 64 || m.published_at.chars().any(char::is_control) {
        return Err(Error::PublishedAt);
    }
    check_asset(&m.android, &m.version, "Android")?;
    check_asset(&m.windows, &m.version, "Windows")
}

fn check_asset(asset: &Asset, tag: &str, platform: &'static str) -> Result<(), Error> {
    let name = asset
        .url
        .strip_prefix(RELEASE_PREFIX)
        .and_then(|rest| rest.strip_prefix(tag))
        .and_then(|rest| rest.strip_prefix('/'))
        .ok_or(Error::Url(platform))?;
    // Nom de fichier simple : ni sous-dossier, ni `..`, ni query/fragment,
    // ni encodage (`%2F`…).
    let simple = !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    if !simple {
        return Err(Error::Url(platform));
    }
    if asset.sha256.len() != 64 || !asset.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(Error::Sha256Format(platform));
    }
    if asset.size == 0 || asset.size > MAX_ASSET_BYTES {
        return Err(Error::Size(platform));
    }
    Ok(())
}

/// Anti-retour arrière : la version annoncée est-elle STRICTEMENT plus
/// récente que `current` (`vX.Y.Z` ou `X.Y.Z`) ? Version courante
/// illisible → `false` (jamais de mise à jour à l'aveugle).
pub fn is_newer(current: &str, manifest: &Manifest) -> bool {
    match (Version::parse(current), manifest.parsed_version()) {
        (Some(cur), Some(new)) => new > cur,
        _ => false,
    }
}

/// [`verify`] puis [`is_newer`] : `Ok(None)` = à jour.
pub fn check(manifest_bytes: &[u8], sig_b64: &str, key: &PublicKey, current: &str) -> Result<Option<Manifest>, Error> {
    let manifest = verify(manifest_bytes, sig_b64, key)?;
    Ok(is_newer(current, &manifest).then_some(manifest))
}

/// Vérification automatique due ? (jamais faite, ≥ 24 h, ou horloge
/// revenue en arrière).
pub fn check_due(last_check_secs: Option<u64>, now_secs: u64) -> bool {
    match last_check_secs {
        None => true,
        Some(last) => now_secs < last || now_secs - last >= CHECK_INTERVAL_SECS,
    }
}

// ── Empreinte des fichiers ──────────────────────────────────────────────

/// SHA-256 incrémental d'un téléchargement, borné à la taille annoncée.
#[derive(Debug, Clone)]
pub struct StreamHasher {
    hasher: Sha256,
    len: u64,
    limit: u64,
}

impl StreamHasher {
    /// Bornée à `asset.size` (et à [`MAX_ASSET_BYTES`]).
    pub fn new(asset: &Asset) -> Self {
        Self { hasher: Sha256::new(), len: 0, limit: asset.size.min(MAX_ASSET_BYTES) }
    }

    /// Ajoute un bloc ; erreur dès que la taille annoncée est dépassée
    /// (le téléchargement doit alors être interrompu).
    pub fn update(&mut self, chunk: &[u8]) -> Result<(), Error> {
        self.len = self.len.saturating_add(chunk.len() as u64);
        if self.len > self.limit {
            return Err(Error::TooLarge);
        }
        self.hasher.update(chunk);
        Ok(())
    }

    /// Octets reçus.
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Taille exacte et empreinte égales à celles du manifeste signé ?
    pub fn finish(self, asset: &Asset) -> Result<(), Error> {
        if self.len != asset.size {
            return Err(Error::SizeMismatch { expected: asset.size, actual: self.len });
        }
        let hex = to_hex(&self.hasher.finalize());
        if hex.eq_ignore_ascii_case(&asset.sha256) {
            Ok(())
        } else {
            Err(Error::HashMismatch)
        }
    }
}

/// Vérifie un flux (lecture par blocs, jamais tout en mémoire).
pub fn verify_reader<R: Read>(mut reader: R, asset: &Asset) -> Result<(), Error> {
    let mut hasher = StreamHasher::new(asset);
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Error::Io(e.to_string())),
        };
        hasher.update(&buf[..n])?;
    }
    hasher.finish(asset)
}

/// Vérifie un fichier sur disque (taille + SHA-256).
pub fn verify_file(path: &Path, asset: &Asset) -> Result<(), Error> {
    let file = std::fs::File::open(path).map_err(|e| Error::Io(e.to_string()))?;
    verify_reader(std::io::BufReader::new(file), asset)
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[usize::from(b >> 4)] as char);
        out.push(HEX[usize::from(b & 0xf)] as char);
    }
    out
}

#[cfg(test)]
mod tests;
