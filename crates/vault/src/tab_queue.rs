//! « Envoyer à un appareil » : files locales (schéma v5) des onglets à
//! envoyer et des onglets reçus. Ce ne sont PAS des tables synchronisées :
//! un onglet part une seule fois, vers UN appareil appairé, dans le canal
//! chiffré de la synchronisation (`nyx-sync`, message `Tabs`).
//!
//! Bornes : au plus [`MAX_QUEUED`] éléments par file, chacun expire après
//! [`TAB_TTL_MS`] (7 jours) ; seules des URL http(s) de taille raisonnable
//! sont acceptées, à l'envoi comme à la réception. Un onglet reçu ne
//! s'ouvre jamais tout seul : la coquille attend un appui de l'utilisateur.

use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::hlc;
use crate::sync::random_uuid;

/// Taille maximale de chaque file.
pub const MAX_QUEUED: usize = 50;
/// Durée de vie d'un onglet en attente (envoi ou réception).
pub const TAB_TTL_MS: u64 = 7 * 24 * 3600 * 1000;
/// Longueur maximale d'une URL envoyée.
pub const MAX_URL_LEN: usize = 8 * 1024;
/// Longueur maximale d'un titre (caractères).
pub const MAX_TITLE_CHARS: usize = 300;

/// Un onglet tel qu'il voyage (et tel qu'il attend dans la file d'envoi).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedTab {
    /// Identifiant aléatoire (dédoublonnage à la réception).
    pub id: String,
    pub url: String,
    pub title: String,
    /// Date de l'envoi (ms epoch, horloge de l'expéditeur).
    pub created_ms: u64,
}

/// Un onglet reçu d'un autre appareil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceivedTab {
    pub id: String,
    pub from_device: String,
    pub from_name: String,
    pub url: String,
    pub title: String,
    pub sent_ms: u64,
    pub received_ms: u64,
    pub seen: bool,
}

/// URL acceptable : http(s) seulement, sans espace ni caractère de
/// contrôle, taille bornée. `javascript:`, `data:`, `file:`, `intent:`…
/// sont refusés des deux côtés.
pub fn valid_tab_url(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    let scheme_ok = lower.starts_with("https://") || lower.starts_with("http://");
    scheme_ok
        && url.len() <= MAX_URL_LEN
        && url.len() > "http://".len()
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Titre nettoyé (une ligne, sans caractère de contrôle, borné).
pub fn clean_title(title: &str) -> String {
    title
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_TITLE_CHARS)
        .collect()
}

fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn cutoff(now_ms: u64) -> i64 {
    now_ms.saturating_sub(TAB_TTL_MS) as i64
}

/// Purge les éléments expirés des deux files (fait à chaque écriture).
pub(crate) fn purge(conn: &Connection, now_ms: u64) -> Result<()> {
    let c = cutoff(now_ms);
    conn.execute("DELETE FROM tab_outbox WHERE created_ms < ?1", [c])?;
    conn.execute("DELETE FROM tab_inbox WHERE received_ms < ?1", [c])?;
    Ok(())
}

/// Ne garde que les [`MAX_QUEUED`] plus récents de `table`.
fn bound(conn: &Connection, table: &str, order_col: &str) -> Result<()> {
    conn.execute(
        &format!(
            "DELETE FROM {table} WHERE id NOT IN (SELECT id FROM {table} ORDER BY {order_col} DESC, id LIMIT ?1)"
        ),
        [MAX_QUEUED as i64],
    )?;
    Ok(())
}

// ── File d'envoi ─────────────────────────────────────────────────────────

/// Met un onglet en attente pour `target` (identifiant d'appareil). La
/// coquille a déjà vérifié que `target` est un appareil appairé actif ; la
/// session ne le livrera de toute façon qu'à ce pair authentifié.
pub fn enqueue(conn: &Connection, target: &str, url: &str, title: &str, now_ms: u64) -> Result<String> {
    if !valid_id(target) {
        return Err(anyhow!("appareil inconnu"));
    }
    if !valid_tab_url(url) {
        return Err(anyhow!("seules les pages web (http, https) peuvent être envoyées"));
    }
    let id = random_uuid()?;
    let tx = conn.unchecked_transaction()?;
    purge(&tx, now_ms)?;
    tx.execute(
        "INSERT INTO tab_outbox (id, target, url, title, created_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, target, url, clean_title(title), now_ms as i64],
    )?;
    bound(&tx, "tab_outbox", "created_ms")?;
    tx.commit()?;
    Ok(id)
}

fn queued_from_row(r: &Row) -> rusqlite::Result<QueuedTab> {
    Ok(QueuedTab { id: r.get(0)?, url: r.get(1)?, title: r.get(2)?, created_ms: r.get::<_, i64>(3)? as u64 })
}

/// Onglets en attente pour `target`, non expirés, les plus anciens d'abord.
pub fn outbox_for(conn: &Connection, target: &str, now_ms: u64) -> Result<Vec<QueuedTab>> {
    let mut stmt = conn.prepare(
        "SELECT id, url, title, created_ms FROM tab_outbox WHERE target = ?1 AND created_ms >= ?2
         ORDER BY created_ms, id LIMIT ?3",
    )?;
    let rows = stmt.query_map(params![target, cutoff(now_ms), MAX_QUEUED as i64], queued_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Nombre d'onglets en attente (tous appareils), non expirés.
pub fn outbox_len(conn: &Connection, now_ms: u64) -> Result<usize> {
    let n: i64 = conn.query_row("SELECT count(*) FROM tab_outbox WHERE created_ms >= ?1", [cutoff(now_ms)], |r| {
        r.get(0)
    })?;
    Ok(n as usize)
}

/// Retire des onglets livrés.
pub fn outbox_remove(conn: &Connection, ids: &[String]) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    for id in ids {
        tx.execute("DELETE FROM tab_outbox WHERE id = ?1", [id])?;
    }
    tx.commit()?;
    Ok(())
}

/// Oublie tout ce qui attendait pour `target` (appareil retiré).
pub fn outbox_forget(conn: &Connection, target: &str) -> Result<usize> {
    Ok(conn.execute("DELETE FROM tab_outbox WHERE target = ?1", [target])?)
}

// ── File de réception ────────────────────────────────────────────────────

/// Range des onglets reçus de `from_device` ; rend le nombre de nouveaux.
/// Les éléments invalides (URL non http(s), identifiant malformé, expirés
/// ou datés de plus d'un jour dans le futur) et les doublons sont ignorés.
pub fn inbox_add(conn: &Connection, from_device: &str, from_name: &str, items: &[QueuedTab], now_ms: u64) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    purge(&tx, now_ms)?;
    let name = clean_title(from_name).chars().take(64).collect::<String>();
    let mut added = 0;
    for it in items.iter().take(MAX_QUEUED) {
        let fresh = it.created_ms.saturating_add(TAB_TTL_MS) >= now_ms && it.created_ms <= now_ms + 24 * 3600 * 1000;
        if !valid_id(&it.id) || !valid_tab_url(&it.url) || !fresh {
            continue;
        }
        added += tx.execute(
            "INSERT OR IGNORE INTO tab_inbox (id, from_device, from_name, url, title, sent_ms, received_ms, seen)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)",
            params![it.id, from_device, name, it.url, clean_title(&it.title), it.created_ms as i64, now_ms as i64],
        )?;
    }
    bound(&tx, "tab_inbox", "received_ms")?;
    tx.commit()?;
    Ok(added)
}

fn received_from_row(r: &Row) -> rusqlite::Result<ReceivedTab> {
    Ok(ReceivedTab {
        id: r.get(0)?,
        from_device: r.get(1)?,
        from_name: r.get(2)?,
        url: r.get(3)?,
        title: r.get(4)?,
        sent_ms: r.get::<_, i64>(5)? as u64,
        received_ms: r.get::<_, i64>(6)? as u64,
        seen: r.get::<_, i64>(7)? != 0,
    })
}

const INBOX_COLS: &str = "id, from_device, from_name, url, title, sent_ms, received_ms, seen";

/// Onglets reçus non expirés, les plus récents d'abord.
pub fn inbox(conn: &Connection, now_ms: u64) -> Result<Vec<ReceivedTab>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {INBOX_COLS} FROM tab_inbox WHERE received_ms >= ?1 ORDER BY received_ms DESC, id LIMIT ?2"
    ))?;
    let rows = stmt.query_map(params![cutoff(now_ms), MAX_QUEUED as i64], received_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Marque comme vus (notification affichée) et rend ceux qui ne l'étaient pas.
pub fn inbox_take_unseen(conn: &Connection, now_ms: u64) -> Result<Vec<ReceivedTab>> {
    let tx = conn.unchecked_transaction()?;
    let unseen: Vec<ReceivedTab> = {
        let mut stmt = tx.prepare(&format!(
            "SELECT {INBOX_COLS} FROM tab_inbox WHERE seen = 0 AND received_ms >= ?1 ORDER BY received_ms, id"
        ))?;
        let rows = stmt.query_map([cutoff(now_ms)], received_from_row)?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    tx.execute("UPDATE tab_inbox SET seen = 1 WHERE seen = 0", [])?;
    tx.commit()?;
    Ok(unseen)
}

/// Retire un onglet reçu (ouvert ou ignoré) et le rend.
pub fn inbox_take(conn: &Connection, id: &str) -> Result<Option<ReceivedTab>> {
    let tx = conn.unchecked_transaction()?;
    let found = tx
        .query_row(&format!("SELECT {INBOX_COLS} FROM tab_inbox WHERE id = ?1"), [id], received_from_row)
        .optional()?;
    tx.execute("DELETE FROM tab_inbox WHERE id = ?1", [id])?;
    tx.commit()?;
    Ok(found)
}

/// Horloge murale (ms) — point d'entrée unique pour les coquilles.
pub fn now_ms() -> u64 {
    hlc::now_millis()
}

/// Tables créées par la migration v5.
pub(crate) const V5_TAB_QUEUE: &str = "
CREATE TABLE IF NOT EXISTS tab_outbox (
    id         TEXT    PRIMARY KEY,
    target     TEXT    NOT NULL,
    url        TEXT    NOT NULL,
    title      TEXT    NOT NULL,
    created_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tab_outbox_target ON tab_outbox(target);
CREATE TABLE IF NOT EXISTS tab_inbox (
    id          TEXT    PRIMARY KEY,
    from_device TEXT    NOT NULL,
    from_name   TEXT    NOT NULL,
    url         TEXT    NOT NULL,
    title       TEXT    NOT NULL,
    sent_ms     INTEGER NOT NULL,
    received_ms INTEGER NOT NULL,
    seen        INTEGER NOT NULL DEFAULT 0
);
";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vault;
    use std::path::PathBuf;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir().join(format!("nyx_vault_tabs_{}_{name}.db", std::process::id()));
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

    const DEV: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn urls_acceptees() {
        assert!(valid_tab_url("https://example.org/a?b=c#d"));
        assert!(valid_tab_url("HTTP://example.org"));
        for bad in [
            "",
            "http://",
            "javascript:alert(1)",
            "data:text/html,x",
            "file:///etc/passwd",
            "intent://x#Intent;end",
            "nyx://settings",
            "https://a b.org",
            "https://a.org/\n",
            "https://a.org/\u{0}",
        ] {
            assert!(!valid_tab_url(bad), "{bad}");
        }
        assert!(!valid_tab_url(&format!("https://a.org/{}", "x".repeat(MAX_URL_LEN))));
        assert_eq!(clean_title("  Un\n titre\t  "), "Un titre");
        assert_eq!(clean_title(&"é".repeat(1000)).chars().count(), MAX_TITLE_CHARS);
    }

    #[test]
    fn file_d_envoi_bornee_et_par_appareil() {
        let t = Tmp::new("out");
        let v = t.open();
        assert!(v.tab_enqueue("pas un id !", "https://a.org", "A").is_err());
        assert!(v.tab_enqueue(DEV, "javascript:alert(1)", "A").is_err());
        let first = v.tab_enqueue(DEV, "https://a.org", "A").unwrap();
        v.tab_enqueue("autre", "https://b.org", "B").unwrap();
        assert_eq!(v.tab_outbox_for(DEV).unwrap().len(), 1);
        assert_eq!(v.tab_outbox_len().unwrap(), 2);
        for i in 0..MAX_QUEUED + 5 {
            v.tab_enqueue(DEV, &format!("https://x.org/{i}"), "x").unwrap();
        }
        assert_eq!(v.tab_outbox_len().unwrap(), MAX_QUEUED, "borné à 50");
        assert!(v.tab_outbox_for(DEV).unwrap().iter().all(|q| q.id != first), "les plus anciens partent");
        let ids: Vec<String> = v.tab_outbox_for(DEV).unwrap().into_iter().map(|q| q.id).collect();
        v.tab_outbox_remove(&ids).unwrap();
        assert!(v.tab_outbox_for(DEV).unwrap().is_empty());
        v.tab_enqueue(DEV, "https://c.org", "C").unwrap();
        assert_eq!(v.tab_outbox_forget(DEV).unwrap(), 1);
    }

    #[test]
    fn expiration_sept_jours() {
        let t = Tmp::new("ttl");
        let v = t.open();
        let now = now_ms();
        enqueue(&v.conn, DEV, "https://old.org", "", now - TAB_TTL_MS - 1).unwrap();
        enqueue(&v.conn, DEV, "https://new.org", "", now).unwrap();
        let out = v.tab_outbox_for(DEV).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].url, "https://new.org");
        // Réception : trop vieux ou trop dans le futur → ignoré.
        let item = |id: &str, url: &str, at: u64| QueuedTab { id: id.into(), url: url.into(), title: "T".into(), created_ms: at };
        let n = v
            .tab_inbox_add(
                DEV,
                "PC",
                &[
                    item("a1", "https://ok.org", now),
                    item("a2", "https://vieux.org", now - TAB_TTL_MS - 10),
                    item("a3", "https://futur.org", now + 2 * 24 * 3600 * 1000),
                    item("a4", "javascript:alert(1)", now),
                    item("bad id!", "https://x.org", now),
                    item("a1", "https://ok.org", now),
                ],
            )
            .unwrap();
        assert_eq!(n, 1);
        assert_eq!(v.tab_inbox().unwrap()[0].from_name, "PC");
    }

    #[test]
    fn file_de_reception_signalee_une_fois_puis_retiree() {
        let t = Tmp::new("in");
        let v = t.open();
        let now = now_ms();
        let items: Vec<QueuedTab> = (0..3)
            .map(|i| QueuedTab { id: format!("id{i}"), url: format!("https://{i}.org"), title: format!("T{i}"), created_ms: now })
            .collect();
        assert_eq!(v.tab_inbox_add(DEV, "Bureau", &items).unwrap(), 3);
        assert_eq!(v.tab_inbox_add(DEV, "Bureau", &items).unwrap(), 0, "dédoublonné");
        let unseen = v.tab_inbox_take_unseen().unwrap();
        assert_eq!(unseen.len(), 3);
        assert!(v.tab_inbox_take_unseen().unwrap().is_empty(), "signalés une seule fois");
        let taken = v.tab_inbox_take("id1").unwrap().unwrap();
        assert_eq!((taken.url.as_str(), taken.title.as_str()), ("https://1.org", "T1"));
        assert!(v.tab_inbox_take("id1").unwrap().is_none());
        assert_eq!(v.tab_inbox().unwrap().len(), 2);
        // Borne de la file de réception.
        let many: Vec<QueuedTab> = (0..MAX_QUEUED + 10)
            .map(|i| QueuedTab { id: format!("m{i}"), url: format!("https://m{i}.org"), title: String::new(), created_ms: now })
            .collect();
        v.tab_inbox_add(DEV, "Bureau", &many).unwrap();
        v.tab_inbox_add(DEV, "Bureau", &many[MAX_QUEUED..]).unwrap();
        assert_eq!(v.tab_inbox().unwrap().len(), MAX_QUEUED);
    }
}
