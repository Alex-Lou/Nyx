//! Adresses postales (« Adresses », schéma v4) : nom, rue (plusieurs
//! lignes, séparées par `\n`), code postal, ville, pays, téléphone, e-mail,
//! et une étiquette libre (« Maison », « Travail »).
//!
//! Synchronisées comme les mots de passe et les favoris : uuid aléatoire,
//! HLC, pierres tombales (contenu effacé, uuid conservé), voir `sync.rs`.
//! L'identité exposée aux coquilles est l'uuid (stable d'un appareil à
//! l'autre), jamais le rowid.

use anyhow::{anyhow, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::sync::{random_uuid, stamp};

/// Taille maximale d'un champ (caractères) ; la rue en a deux fois plus.
pub const MAX_FIELD_CHARS: usize = 256;
/// Nombre maximal d'adresses actives (au-delà, l'ajout est refusé).
pub const MAX_ADDRESSES: usize = 200;

/// Une adresse postale. `uuid` vide = pas encore enregistrée.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    #[serde(default)]
    pub uuid: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub name: String,
    /// Lignes de rue séparées par `\n` (au plus 3 utilisées au remplissage).
    #[serde(default)]
    pub street: String,
    #[serde(default)]
    pub postal_code: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub email: String,
    /// RFC 3339 (vide pour une adresse neuve).
    #[serde(default)]
    pub created_at: String,
}

fn clip(s: &str, max: usize) -> String {
    s.trim().chars().filter(|c| !c.is_control() || *c == '\n').take(max).collect()
}

impl Address {
    /// Champs nettoyés (espaces de bord, caractères de contrôle, longueur
    /// bornée ; lignes de rue vides retirées).
    pub fn normalized(&self) -> Address {
        let street: Vec<String> = self
            .street
            .replace('\r', "\n")
            .split('\n')
            .map(|l| clip(l, MAX_FIELD_CHARS))
            .filter(|l| !l.is_empty())
            .take(4)
            .collect();
        Address {
            uuid: self.uuid.clone(),
            label: clip(&self.label, 64).replace('\n', " "),
            name: clip(&self.name, MAX_FIELD_CHARS).replace('\n', " "),
            street: street.join("\n"),
            postal_code: clip(&self.postal_code, 32).replace('\n', " "),
            city: clip(&self.city, MAX_FIELD_CHARS).replace('\n', " "),
            country: clip(&self.country, 64).replace('\n', " "),
            phone: clip(&self.phone, 64).replace('\n', " "),
            email: clip(&self.email, MAX_FIELD_CHARS).replace('\n', " "),
            created_at: self.created_at.clone(),
        }
    }

    /// Rien d'utile à enregistrer (ni rue, ni ville, ni code postal).
    pub fn is_empty(&self) -> bool {
        self.street.trim().is_empty() && self.city.trim().is_empty() && self.postal_code.trim().is_empty()
    }

    /// Même adresse, à la casse et aux espaces près (dédoublonnage de la
    /// proposition d'enregistrement ; l'étiquette est ignorée).
    pub fn same_place(&self, other: &Address) -> bool {
        fn k(s: &str) -> String {
            s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
        }
        k(&self.street) == k(&other.street)
            && k(&self.postal_code) == k(&other.postal_code)
            && k(&self.city) == k(&other.city)
            && k(&self.name) == k(&other.name)
    }
}

const COLS: &str = "uuid, label, name, street, postal_code, city, country, phone, email, created_at";

fn from_row(r: &Row) -> rusqlite::Result<Address> {
    Ok(Address {
        uuid: r.get(0)?,
        label: r.get(1)?,
        name: r.get(2)?,
        street: r.get(3)?,
        postal_code: r.get(4)?,
        city: r.get(5)?,
        country: r.get(6)?,
        phone: r.get(7)?,
        email: r.get(8)?,
        created_at: r.get(9)?,
    })
}

/// Adresses actives, les plus récemment modifiées d'abord.
pub fn list(conn: &Connection) -> Result<Vec<Address>> {
    let mut stmt =
        conn.prepare(&format!("SELECT {COLS} FROM addresses WHERE deleted = 0 ORDER BY updated_at DESC, uuid"))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get(conn: &Connection, uuid: &str) -> Result<Option<Address>> {
    Ok(conn
        .query_row(&format!("SELECT {COLS} FROM addresses WHERE uuid = ?1 AND deleted = 0"), [uuid], from_row)
        .optional()?)
}

/// Ajoute (`uuid` vide) ou modifie (`uuid` existant) une adresse ; rend son
/// uuid. Une adresse sans rue, ville ni code postal est refusée.
pub fn save(conn: &Connection, device: &str, a: &Address) -> Result<String> {
    let a = a.normalized();
    if a.is_empty() {
        return Err(anyhow!("adresse vide : rue, code postal ou ville requis"));
    }
    if !a.uuid.is_empty() {
        let s = stamp(conn, device)?;
        let n = conn.execute(
            "UPDATE addresses SET label = ?2, name = ?3, street = ?4, postal_code = ?5, city = ?6, country = ?7,
               phone = ?8, email = ?9, updated_at = ?10, origin_device = ?11, local_hlc = ?10
             WHERE uuid = ?1 AND deleted = 0",
            params![a.uuid, a.label, a.name, a.street, a.postal_code, a.city, a.country, a.phone, a.email, s.hlc, s.device],
        )?;
        if n == 0 {
            return Err(anyhow!("adresse introuvable"));
        }
        return Ok(a.uuid);
    }
    let count: i64 = conn.query_row("SELECT count(*) FROM addresses WHERE deleted = 0", [], |r| r.get(0))?;
    if count as usize >= MAX_ADDRESSES {
        return Err(anyhow!("trop d'adresses enregistrées ({MAX_ADDRESSES} au plus)"));
    }
    let uuid = random_uuid()?;
    let created = if a.created_at.is_empty() { Utc::now().to_rfc3339() } else { a.created_at.clone() };
    let s = stamp(conn, device)?;
    conn.execute(
        "INSERT INTO addresses (uuid, label, name, street, postal_code, city, country, phone, email, created_at,
           updated_at, origin_device, local_hlc)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?11)",
        params![uuid, a.label, a.name, a.street, a.postal_code, a.city, a.country, a.phone, a.email, created, s.hlc, s.device],
    )?;
    Ok(uuid)
}

/// Suppression = pierre tombale : tout le contenu est effacé, l'uuid reste
/// pour propager la suppression. `false` si l'adresse n'existe pas.
pub fn delete(conn: &Connection, device: &str, uuid: &str) -> Result<bool> {
    let s = stamp(conn, device)?;
    let n = conn.execute(
        "UPDATE addresses SET deleted = 1, label = '', name = '', street = '', postal_code = '', city = '',
           country = '', phone = '', email = '', created_at = '', updated_at = ?2, origin_device = ?3, local_hlc = ?2
         WHERE uuid = ?1 AND deleted = 0",
        params![uuid, s.hlc, s.device],
    )?;
    Ok(n > 0)
}

/// Table créée par la migration v4 (colonnes de synchronisation incluses).
pub(crate) const V4_ADDRESSES: &str = "
CREATE TABLE IF NOT EXISTS addresses (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    uuid          TEXT    NOT NULL,
    label         TEXT    NOT NULL DEFAULT '',
    name          TEXT    NOT NULL DEFAULT '',
    street        TEXT    NOT NULL DEFAULT '',
    postal_code   TEXT    NOT NULL DEFAULT '',
    city          TEXT    NOT NULL DEFAULT '',
    country       TEXT    NOT NULL DEFAULT '',
    phone         TEXT    NOT NULL DEFAULT '',
    email         TEXT    NOT NULL DEFAULT '',
    created_at    TEXT    NOT NULL DEFAULT '',
    updated_at    INTEGER NOT NULL DEFAULT 0,
    deleted       INTEGER NOT NULL DEFAULT 0,
    origin_device TEXT    NOT NULL DEFAULT '',
    local_hlc     INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_addresses_uuid ON addresses(uuid);
CREATE INDEX IF NOT EXISTS idx_addresses_local_hlc ON addresses(local_hlc);
";
