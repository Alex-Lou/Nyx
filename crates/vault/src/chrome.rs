//! Lecture de l'historique Chrome (SQLite en clair, pas SQLCipher).

use anyhow::Result;
#[cfg(test)]
use rusqlite::Connection;
use std::path::Path;

/// Lit `urls(url, title, last_visit_time)` du fichier `History` de Chrome :
/// les `limit` pages http(s) les plus récentes, `(url, titre, temps Chrome µs)`.
/// Le fichier est copié d'abord (Chrome le verrouille) dans un dossier
/// temporaire supprimé ensuite (cf. `foreign::TempCopy`) ; une base sans clé
/// s'ouvre normalement sous SQLCipher.
pub fn read_chrome_history(history: &Path, limit: usize) -> Result<Vec<(String, String, i64)>> {
    crate::foreign::read_chromium_history(history, limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_plain_sqlite_sorted_and_filtered() {
        let p = std::env::temp_dir().join(format!("nyx_chrome_hist_test_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        {
            let c = Connection::open(&p).unwrap();
            c.execute_batch(
                "CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, last_visit_time INTEGER);
                 INSERT INTO urls (url, title, last_visit_time) VALUES
                   ('https://old.com', 'Old', 100),
                   ('chrome://settings', 'S', 300),
                   ('https://new.com', NULL, 200);",
            )
            .unwrap();
        }
        let rows = read_chrome_history(&p, 10).unwrap();
        assert_eq!(rows, vec![
            ("https://new.com".to_string(), String::new(), 200),
            ("https://old.com".to_string(), "Old".to_string(), 100),
        ]);
        assert_eq!(read_chrome_history(&p, 1).unwrap().len(), 1);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn missing_file_errors() {
        assert!(read_chrome_history(Path::new("/nonexistent/History"), 5).is_err());
    }
}
