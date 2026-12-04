//! Lecture des bases d'AUTRES navigateurs (SQLite en clair, pas SQLCipher) :
//! historique Chromium (`History`), marque-pages et historique Firefox
//! (`places.sqlite`). Rien d'autre : ni cookies, ni identifiants.
//!
//! Le navigateur ouvert verrouille sa base : elle est d'abord copiée (avec
//! son journal `-wal` / `-journal` s'il existe, pour ne pas perdre les
//! dernières visites) dans un dossier temporaire propre à l'appel, ouverte
//! depuis cette copie, puis le dossier est supprimé — y compris en cas
//! d'erreur ([`TempCopy`] le supprime à la destruction). Le fichier source
//! n'est jamais ouvert par SQLite ni modifié.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags};

/// Lignes lues au plus (garde-fou contre une base démesurée).
const MAX_ROWS: usize = 200_000;

/// Copie temporaire d'une base ; son dossier est supprimé à la destruction.
#[derive(Debug)]
pub struct TempCopy {
    dir: PathBuf,
    db: PathBuf,
}

impl TempCopy {
    /// Copie `src` (et `src-wal`, `src-journal` s'ils existent ; jamais
    /// `-shm`, propre au processus) dans un dossier temporaire neuf.
    pub fn new(src: &Path) -> Result<Self> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "nyx-import-{}-{}-{nanos}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).with_context(|| format!("dossier temporaire {}", dir.display()))?;
        // Dossier créé : supprimé par `Drop` même si la copie échoue.
        let copy = Self { db: dir.join("base.sqlite"), dir };
        std::fs::copy(src, &copy.db).with_context(|| format!("copie de {} impossible", src.display()))?;
        for suffix in ["-wal", "-journal"] {
            let mut side = src.as_os_str().to_owned();
            side.push(suffix);
            let side = PathBuf::from(side);
            if side.is_file() {
                let mut to = copy.db.as_os_str().to_owned();
                to.push(suffix);
                // Journal illisible (verrou exclusif) : la base seule suffit.
                let _ = std::fs::copy(&side, PathBuf::from(to));
            }
        }
        Ok(copy)
    }

    pub fn path(&self) -> &Path {
        &self.db
    }

    /// Dossier temporaire (tests : vérifier qu'il disparaît).
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Ouvre la copie (lecture-écriture : SQLite rejoue ou annule le
    /// journal copié ; seule la copie est touchée).
    fn open(&self) -> Result<Connection> {
        let conn = Connection::open_with_flags(&self.db, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        Ok(conn)
    }
}

impl Drop for TempCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// `urls(url, title, last_visit_time)` du fichier `History` Chromium : les
/// `limit` pages http(s) les plus récentes, `(url, titre, temps Chrome µs)`.
pub fn read_chromium_history(history: &Path, limit: usize) -> Result<Vec<(String, String, i64)>> {
    let copy = TempCopy::new(history)?;
    let conn = copy.open()?;
    let mut stmt = conn.prepare(
        "SELECT url, title, last_visit_time FROM urls
         WHERE url LIKE 'http://%' OR url LIKE 'https://%'
         ORDER BY last_visit_time DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit.min(MAX_ROWS) as i64], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, i64>(2)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Pages http(s) visitées de `places.sqlite` (Firefox) : les `limit` plus
/// récentes, `(url, titre, temps Firefox µs depuis 1970)`.
pub fn read_firefox_history(places: &Path, limit: usize) -> Result<Vec<(String, String, i64)>> {
    let copy = TempCopy::new(places)?;
    let conn = copy.open()?;
    let mut stmt = conn.prepare(
        "SELECT url, title, last_visit_date FROM moz_places
         WHERE last_visit_date IS NOT NULL AND hidden = 0
           AND (url LIKE 'http://%' OR url LIKE 'https://%')
         ORDER BY last_visit_date DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit.min(MAX_ROWS) as i64], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, i64>(2)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Ligne brute de l'arbre des marque-pages Firefox (`moz_bookmarks` jointe
/// à `moz_places`) ; l'arbre est reconstruit par
/// `nyx_core::import::firefox::bookmarks_from_places`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacesRow {
    pub id: i64,
    pub parent: i64,
    /// 1 = marque-page, 2 = dossier, 3 = séparateur.
    pub kind: i64,
    pub position: i64,
    pub title: String,
    pub url: Option<String>,
    pub guid: String,
}

/// Tous les marque-pages et dossiers de `places.sqlite`.
pub fn read_firefox_bookmarks(places: &Path) -> Result<Vec<PlacesRow>> {
    let copy = TempCopy::new(places)?;
    let conn = copy.open()?;
    let mut stmt = conn.prepare(
        "SELECT b.id, b.parent, b.type, b.position, b.title, p.url, b.guid
         FROM moz_bookmarks b LEFT JOIN moz_places p ON p.id = b.fk
         LIMIT ?1",
    )?;
    let rows = stmt.query_map([MAX_ROWS as i64], |r| {
        Ok(PlacesRow {
            id: r.get(0)?,
            parent: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
            kind: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
            position: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
            title: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
            url: r.get(5)?,
            guid: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nyx_foreign_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn places(dir: &Path) -> PathBuf {
        let p = dir.join("places.sqlite");
        let c = Connection::open(&p).unwrap();
        c.execute_batch(
            "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT,
               hidden INTEGER NOT NULL DEFAULT 0, last_visit_date INTEGER);
             CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER DEFAULT NULL,
               parent INTEGER, position INTEGER, title TEXT, guid TEXT);
             INSERT INTO moz_places (id, url, title, hidden, last_visit_date) VALUES
               (1, 'https://www.mozilla.org/', 'Mozilla', 0, 1700000000000000),
               (2, 'https://old.example/', NULL, 0, 1600000000000000),
               (3, 'place:sort=8', NULL, 0, NULL),
               (4, 'https://hidden.example/', 'H', 1, 1750000000000000),
               (5, 'about:config', 'A', 0, 1760000000000000),
               (6, 'https://never.example/', 'N', 0, NULL);
             INSERT INTO moz_bookmarks (id, type, fk, parent, position, title, guid) VALUES
               (1, 2, NULL, 0, 0, '', 'root________'),
               (3, 2, NULL, 1, 1, 'toolbar', 'toolbar_____'),
               (10, 1, 1, 3, 0, 'Mozilla', 'aaaaaaaaaaaa'),
               (11, 1, 6, 3, 1, NULL, 'bbbbbbbbbbbb');",
        )
        .unwrap();
        p
    }

    #[test]
    fn firefox_history_and_bookmarks_from_copy() {
        let dir = tmp("ff");
        let p = places(&dir);
        let rows = read_firefox_history(&p, 10).unwrap();
        assert_eq!(rows, vec![
            ("https://www.mozilla.org/".to_string(), "Mozilla".to_string(), 1_700_000_000_000_000),
            ("https://old.example/".to_string(), String::new(), 1_600_000_000_000_000),
        ]);
        assert_eq!(read_firefox_history(&p, 1).unwrap().len(), 1);
        let bm = read_firefox_bookmarks(&p).unwrap();
        assert_eq!(bm.len(), 4);
        let b = bm.iter().find(|r| r.id == 11).unwrap();
        assert_eq!((b.title.as_str(), b.url.as_deref(), b.parent), ("", Some("https://never.example/"), 3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wal_content_is_read_and_temp_removed() {
        let dir = tmp("wal");
        let p = places(&dir);
        // Navigateur « ouvert » : connexion vivante, WAL non vidé.
        let live = Connection::open(&p).unwrap();
        live.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
             INSERT INTO moz_places (url, title, last_visit_date) VALUES ('https://fresh.example/', 'F', 1800000000000000);",
        )
        .unwrap();
        let mut wal = p.as_os_str().to_owned();
        wal.push("-wal");
        assert!(PathBuf::from(&wal).is_file(), "écriture restée dans le WAL");
        let rows = read_firefox_history(&p, 10).unwrap();
        assert_eq!(rows[0].0, "https://fresh.example/", "visite du WAL lue");
        // Aucune copie temporaire ne subsiste.
        let copy = TempCopy::new(&p).unwrap();
        let tdir = copy.dir().to_path_buf();
        assert!(copy.path().is_file());
        drop(copy);
        assert!(!tdir.exists(), "copie temporaire supprimée");
        // Source absente : le dossier temporaire déjà créé est supprimé aussi.
        assert!(TempCopy::new(&dir.join("absent.sqlite")).is_err());
        drop(live);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chromium_history_and_errors() {
        let dir = tmp("chromium");
        let p = dir.join("History");
        Connection::open(&p)
            .unwrap()
            .execute_batch(
                "CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, last_visit_time INTEGER);
                 INSERT INTO urls (url, title, last_visit_time) VALUES
                   ('https://a.example/', 'A', 13300000000000000), ('chrome://flags', 'F', 13400000000000000);",
            )
            .unwrap();
        assert_eq!(read_chromium_history(&p, 10).unwrap().len(), 1);
        assert!(read_chromium_history(&dir.join("absent"), 10).is_err());
        // Pas une base Firefox : erreur claire, pas de panique.
        assert!(read_firefox_history(&p, 10).is_err());
        let junk = dir.join("junk.sqlite");
        std::fs::write(&junk, b"pas du tout du SQLite").unwrap();
        assert!(read_firefox_bookmarks(&junk).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
