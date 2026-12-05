pub mod addresses;
pub mod backup;
mod bookmarks;
mod chrome;
mod db;
/// Bases d'autres navigateurs (historique, marque-pages), lues sur copie.
pub mod foreign;
mod history;
pub mod hlc;
mod key;
pub mod keyfile;
pub mod keymode;
mod models;
mod passwords;
mod settings;
pub mod tab_queue;
pub mod sync;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
mod addresses_tests;

pub use addresses::Address;
pub use chrome::read_chrome_history;
pub use key::{Key, Passphrase, RawKey, RAW_KEY_LEN};
pub use history::VisitedUrl;
pub use models::{Bookmark, HistoryEntry, Login, Password};
pub use passwords::ImportOutcome;
pub use sync::{ApplyStats, Change, Record, RecordData, Table};
pub use tab_queue::{QueuedTab, ReceivedTab};

use anyhow::Result;
use rusqlite::Connection;
use std::cell::Cell;
use std::path::{Path, PathBuf};

pub struct Vault {
    conn: Connection,
    path: PathBuf,
    /// Clé courante = mot de passe principal (sinon clé d'appareil).
    master: Cell<bool>,
    /// Identifiant (aléatoire, 128 bits) de cet appareil : `origin_device`
    /// de toutes les écritures locales.
    device: String,
}

impl Vault {
    /// Ouvre (ou crée) le vault chiffré au chemin donné.
    /// La passphrase est utilisée par SQLCipher pour dériver la clé AES-256.
    pub fn open(path: &Path, passphrase: &str) -> Result<Self> {
        Self::open_with(path, &Key::passphrase(passphrase))
    }

    /// Ouvre (ou crée) le vault avec une passphrase ou une clé brute.
    pub fn open_with(path: &Path, key: &Key) -> Result<Self> {
        let conn = db::open(path, key)?;
        let device = sync::device_id(&conn)?;
        Ok(Self { conn, path: path.to_owned(), master: Cell::new(key.is_passphrase()), device })
    }

    /// `true` si le coffre EXISTANT à `path` s'ouvre avec `key` (n'en crée
    /// jamais ; ne migre rien).
    pub fn check_key(path: &Path, key: &Key) -> bool {
        db::check_key(path, key)
    }

    /// Rechiffre le coffre avec `new` (`PRAGMA rekey`), dans les deux sens
    /// passphrase ⇄ clé brute. Les données sont conservées.
    pub fn change_key(&self, new: &Key) -> Result<()> {
        db::rekey(&self.conn, new)?;
        self.master.set(new.is_passphrase());
        Ok(())
    }

    /// `true` si le coffre est protégé par un mot de passe principal.
    pub fn has_master_password(&self) -> bool {
        self.master.get()
    }

    pub fn path(&self) -> &Path { &self.path }

    // ── Bookmarks ──────────────────────────────────────────────────────────

    pub fn add_bookmark(&self, b: &Bookmark) -> Result<i64> {
        bookmarks::add(&self.conn, &self.device, b)
    }

    pub fn list_bookmarks(&self) -> Result<Vec<Bookmark>> {
        bookmarks::list(&self.conn)
    }

    pub fn search_bookmarks(&self, query: &str) -> Result<Vec<Bookmark>> {
        bookmarks::search(&self.conn, query)
    }

    /// Favoris contenant `query` (URL ou titre), au plus `limit`.
    pub fn search_bookmarks_limited(&self, query: &str, limit: usize) -> Result<Vec<Bookmark>> {
        bookmarks::search_limited(&self.conn, query, limit)
    }

    pub fn delete_bookmark(&self, id: i64) -> Result<()> {
        bookmarks::delete(&self.conn, &self.device, id)
    }

    /// Remplace tous les bookmarks d'un coup (sync du store mémoire).
    pub fn replace_bookmarks(&self, items: &[Bookmark]) -> Result<()> {
        bookmarks::replace_all(&self.conn, &self.device, items)
    }

    // ── Passwords ──────────────────────────────────────────────────────────

    pub fn add_password(&self, p: &Password) -> Result<i64> {
        passwords::add(&self.conn, &self.device, p)
    }

    /// Import d'un lot `(domaine, identifiant, mot de passe)` dans une
    /// transaction, avec dédoublonnage (cf. [`ImportOutcome`]).
    pub fn import_passwords(&self, items: &[(&str, &str, &str)]) -> Result<Vec<ImportOutcome>> {
        passwords::import_batch(&self.conn, &self.device, items)
    }

    pub fn passwords_for(&self, domain: &str) -> Result<Vec<Password>> {
        passwords::find_by_domain(&self.conn, domain)
    }

    pub fn list_password_domains(&self) -> Result<Vec<String>> {
        passwords::list_domains(&self.conn)
    }

    /// Identifiants (site, nom d'utilisateur), sans les mots de passe.
    pub fn list_logins(&self) -> Result<Vec<Login>> {
        passwords::list_logins(&self.conn)
    }

    pub fn update_password(&self, id: i64, new_password: &str) -> Result<()> {
        passwords::update_password(&self.conn, &self.device, id, new_password)
    }

    pub fn delete_password(&self, id: i64) -> Result<()> {
        passwords::delete(&self.conn, &self.device, id)
    }

    // ── History ────────────────────────────────────────────────────────────

    pub fn push_history(&self, url: &str, title: &str) -> Result<()> {
        history::push(&self.conn, &self.device, url, title)
    }

    /// Retitre la dernière visite de `url` (titre arrivé après le chargement).
    pub fn retitle_history(&self, url: &str, title: &str) -> Result<bool> {
        history::retitle(&self.conn, &self.device, url, title)
    }

    /// Import en bloc d'historique `(url, titre, secondes Unix)`.
    pub fn import_history(&self, entries: &[(String, String, i64)]) -> Result<usize> {
        history::import(&self.conn, &self.device, entries)
    }

    pub fn recent_history(&self, limit: usize) -> Result<Vec<HistoryEntry>> {
        history::list_recent(&self.conn, limit)
    }

    pub fn search_history(&self, query: &str) -> Result<Vec<HistoryEntry>> {
        history::search(&self.conn, query)
    }

    /// URL visitées contenant `query` (une ligne par URL), au plus `limit`.
    pub fn search_history_grouped(&self, query: &str, limit: usize) -> Result<Vec<VisitedUrl>> {
        history::search_grouped(&self.conn, query, limit)
    }

    pub fn clear_history(&self) -> Result<()> {
        history::clear(&self.conn, &self.device)
    }

    // ── Settings ───────────────────────────────────────────────────────────

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        settings::get(&self.conn, key)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        settings::set(&self.conn, &self.device, key, value)
    }

    // ── Adresses ───────────────────────────────────────────────────────────

    /// Adresses actives, les plus récemment modifiées d'abord.
    pub fn list_addresses(&self) -> Result<Vec<Address>> {
        addresses::list(&self.conn)
    }

    pub fn address(&self, uuid: &str) -> Result<Option<Address>> {
        addresses::get(&self.conn, uuid)
    }

    /// Ajoute (`uuid` vide) ou modifie une adresse ; rend son uuid.
    pub fn save_address(&self, a: &Address) -> Result<String> {
        addresses::save(&self.conn, &self.device, a)
    }

    /// Supprime (pierre tombale synchronisée) ; `false` si introuvable.
    pub fn delete_address(&self, uuid: &str) -> Result<bool> {
        addresses::delete(&self.conn, &self.device, uuid)
    }

    // ── Envoyer à un appareil (files locales, voir `tab_queue`) ────────────

    /// Met un onglet en attente pour l'appareil `target`. Préférer
    /// `nyx_sync::SyncEngine::send_tab`, qui vérifie d'abord que `target`
    /// est un appareil appairé actif.
    pub fn tab_enqueue(&self, target: &str, url: &str, title: &str) -> Result<String> {
        tab_queue::enqueue(&self.conn, target, url, title, tab_queue::now_ms())
    }

    /// Onglets en attente pour `target` (non expirés).
    pub fn tab_outbox_for(&self, target: &str) -> Result<Vec<QueuedTab>> {
        tab_queue::outbox_for(&self.conn, target, tab_queue::now_ms())
    }

    /// Nombre d'onglets en attente d'envoi, tous appareils.
    pub fn tab_outbox_len(&self) -> Result<usize> {
        tab_queue::outbox_len(&self.conn, tab_queue::now_ms())
    }

    /// Retire des onglets livrés.
    pub fn tab_outbox_remove(&self, ids: &[String]) -> Result<()> {
        tab_queue::outbox_remove(&self.conn, ids)
    }

    /// Oublie tout ce qui attendait pour `target` (appareil retiré).
    pub fn tab_outbox_forget(&self, target: &str) -> Result<usize> {
        tab_queue::outbox_forget(&self.conn, target)
    }

    /// Range des onglets reçus ; rend le nombre de nouveaux.
    pub fn tab_inbox_add(&self, from_device: &str, from_name: &str, items: &[QueuedTab]) -> Result<usize> {
        tab_queue::inbox_add(&self.conn, from_device, from_name, items, tab_queue::now_ms())
    }

    /// Onglets reçus (non expirés), les plus récents d'abord.
    pub fn tab_inbox(&self) -> Result<Vec<ReceivedTab>> {
        tab_queue::inbox(&self.conn, tab_queue::now_ms())
    }

    /// Onglets reçus pas encore signalés (marqués signalés au passage).
    pub fn tab_inbox_take_unseen(&self) -> Result<Vec<ReceivedTab>> {
        tab_queue::inbox_take_unseen(&self.conn, tab_queue::now_ms())
    }

    /// Retire un onglet reçu (ouvert ou ignoré) et le rend.
    pub fn tab_inbox_take(&self, id: &str) -> Result<Option<ReceivedTab>> {
        tab_queue::inbox_take(&self.conn, id)
    }

    // ── Synchronisation (bas niveau, utilisé par `nyx-sync`) ───────────────

    /// Identifiant stable de cet appareil (32 caractères hexadécimaux).
    pub fn device_id(&self) -> &str {
        &self.device
    }

    /// Changements de `table` dont la `local_hlc` dépasse `after`, par ordre
    /// croissant, ≈ `limit` au plus (voir [`sync`] pour la règle d'égalité).
    pub fn sync_changes(&self, table: Table, after: u64, limit: usize) -> Result<Vec<Change>> {
        sync::changes_since(&self.conn, table, after, limit)
    }

    /// Applique des enregistrements distants (dernier écrivain gagne) ; avec
    /// `cursor = Some((pair, table, filigrane))`, avance le filigrane du pair
    /// dans la même transaction.
    pub fn sync_apply(&self, records: &[Record], cursor: Option<(&str, Table, u64)>) -> Result<ApplyStats> {
        sync::apply(&self.conn, records, cursor)
    }

    /// Plus grande `local_hlc` du pair `peer` déjà appliquée ici pour `table`.
    pub fn sync_watermark(&self, peer: &str, table: Table) -> Result<u64> {
        sync::watermark(&self.conn, peer, table)
    }

    /// Oublie les filigranes d'un pair (appareil révoqué ou ré-appairé).
    pub fn sync_forget_peer(&self, peer: &str) -> Result<()> {
        sync::forget_peer(&self.conn, peer)
    }

    /// Méta-donnée de synchronisation (clés, profil…), chiffrée au repos par
    /// SQLCipher comme le reste du coffre.
    pub fn sync_meta(&self, key: &str) -> Result<Option<Vec<u8>>> {
        sync::meta_get(&self.conn, key)
    }

    pub fn set_sync_meta(&self, key: &str, value: &[u8]) -> Result<()> {
        sync::meta_set(&self.conn, key, value)
    }

    pub fn delete_sync_meta(&self, key: &str) -> Result<()> {
        sync::meta_delete(&self.conn, key)
    }

    /// Purge les pierres tombales plus vieilles que `ttl_ms` (fait aussi à
    /// chaque ouverture avec [`sync::TOMBSTONE_TTL_MS`]).
    pub fn purge_tombstones(&self, ttl_ms: u64) -> Result<usize> {
        sync::purge_tombstones(&self.conn, ttl_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vault temporaire avec un chemin unique, nettoyé par le guard.
    struct TempVault {
        path: PathBuf,
    }

    impl TempVault {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("nyx_vault_test_{}_{}.db", std::process::id(), name));
            let _ = std::fs::remove_file(&path);
            Self { path }
        }

        fn open(&self, passphrase: &str) -> Result<Vault> {
            Vault::open(&self.path, passphrase)
        }
    }

    impl Drop for TempVault {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    #[test]
    fn bookmarks_round_trip() -> Result<()> {
        let tmp = TempVault::new("bookmarks");
        let vault = tmp.open("secret")?;

        let mut b = Bookmark::new("https://rust-lang.org", "Rust");
        b.tags = vec!["dev".into()];
        let id = vault.add_bookmark(&b)?;

        let all = vault.list_bookmarks()?;
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].url, "https://rust-lang.org");
        assert_eq!(all[0].tags, vec!["dev".to_string()]);

        assert_eq!(vault.search_bookmarks("rust")?.len(), 1);
        assert_eq!(vault.search_bookmarks("nope")?.len(), 0);

        vault.delete_bookmark(id)?;
        assert!(vault.list_bookmarks()?.is_empty());
        Ok(())
    }

    #[test]
    fn bounded_searches_group_and_limit() -> Result<()> {
        let tmp = TempVault::new("bounded");
        let vault = tmp.open("secret")?;
        let e = |u: &str, t: &str, secs: i64| (u.to_string(), t.to_string(), secs);
        vault.import_history(&[
            e("https://rust-lang.org/", "Vieux titre", 1_700_000_000),
            e("https://rust-lang.org/", "Rust", 1_700_000_100),
            e("https://docs.rs/", "Docs.rs", 1_700_000_050),
            e("https://other.org/", "Autre", 1_700_000_200),
        ])?;
        let found = vault.search_history_grouped(".org", 10)?;
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].url, "https://other.org/", "la plus récente d'abord");
        assert_eq!(found[1].url, "https://rust-lang.org/");
        assert_eq!(found[1].title, "Rust", "titre de la visite la plus récente");
        assert_eq!(found[1].visits, 2);
        assert_eq!(found[0].visits, 1);
        assert_eq!(vault.search_history_grouped("docs", 10)?.len(), 1);
        assert_eq!(vault.search_history_grouped(".org", 1)?.len(), 1, "borné");
        assert!(vault.search_history_grouped("100%", 10)?.is_empty(), "jokers échappés");

        for i in 0..5 {
            vault.add_bookmark(&Bookmark::new(format!("https://site{i}.org/"), format!("Site {i}")))?;
        }
        assert_eq!(vault.search_bookmarks_limited("site", 3)?.len(), 3);
        assert_eq!(vault.search_bookmarks_limited("Site 4", 3)?.len(), 1);
        assert!(vault.search_bookmarks_limited("absent", 3)?.is_empty());
        Ok(())
    }

    #[test]
    fn passwords_round_trip() -> Result<()> {
        let tmp = TempVault::new("passwords");
        let vault = tmp.open("secret")?;

        let id = vault.add_password(&Password::new("example.com", "alex", "hunter2"))?;
        let found = vault.passwords_for("example.com")?;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].password, "hunter2");
        assert_eq!(vault.list_password_domains()?, vec!["example.com"]);

        vault.update_password(id, "correct horse")?;
        assert_eq!(vault.passwords_for("example.com")?[0].password, "correct horse");

        vault.delete_password(id)?;
        assert!(vault.passwords_for("example.com")?.is_empty());
        Ok(())
    }

    #[test]
    fn import_passwords_dedupes_in_one_transaction() -> Result<()> {
        use ImportOutcome::*;
        let tmp = TempVault::new("import_passwords");
        let vault = tmp.open("secret")?;
        vault.add_password(&Password::new("a.com", "alex", "old"))?;
        let got = vault.import_passwords(&[
            ("a.com", "alex", "old"),
            ("a.com", "alex", "new"),
            ("a.com", "bob", "pw"),
            ("b.com", "", "pw"),
            ("b.com", "", "pw"),
        ])?;
        assert_eq!(got, vec![Duplicate, Conflict, Imported, Imported, Duplicate]);
        assert_eq!(vault.passwords_for("a.com")?.len(), 2);
        assert!(vault.passwords_for("a.com")?.iter().all(|p| p.password != "new"), "existant conservé");
        // Ré-import : rien ne change.
        let again = vault.import_passwords(&[("a.com", "bob", "pw"), ("b.com", "", "pw")])?;
        assert_eq!(again, vec![Duplicate, Duplicate]);
        // Une entrée supprimée (pierre tombale) peut être réimportée.
        let id = vault.passwords_for("b.com")?[0].id.expect("id");
        vault.delete_password(id)?;
        assert_eq!(vault.import_passwords(&[("b.com", "", "pw")])?, vec![Imported]);
        assert!(vault.import_passwords(&[])?.is_empty());
        Ok(())
    }

    #[test]
    fn import_history_keeps_dates_dedups_and_bounds() -> Result<()> {
        let tmp = TempVault::new("import_history");
        let vault = tmp.open("pw")?;
        let e = |u: &str, t: i64| (u.to_string(), String::new(), t);
        assert_eq!(vault.import_history(&[e("https://a.org", 1_600_000_000), e("https://b.org", 1_700_000_000)])?, 2);
        // Ré-import : idempotent.
        assert_eq!(vault.import_history(&[e("https://a.org", 1_600_000_000)])?, 0);
        let recent = vault.recent_history(10)?;
        assert_eq!(recent[0].url, "https://b.org");
        assert_eq!(recent[0].visited_at.timestamp(), 1_700_000_000);
        // Plafond : les plus récentes gagnent.
        let many: Vec<_> = (0..history::MAX_ENTRIES + 10).map(|i| e(&format!("https://x.org/{i}"), 1_800_000_000 + i)).collect();
        vault.import_history(&many)?;
        let all = vault.recent_history(history::MAX_ENTRIES as usize + 100)?;
        assert_eq!(all.len(), history::MAX_ENTRIES as usize);
        assert!(all.iter().all(|h| h.url != "https://a.org"));
        Ok(())
    }

    #[test]
    fn history_round_trip() -> Result<()> {
        let tmp = TempVault::new("history");
        let vault = tmp.open("secret")?;

        vault.push_history("https://a.org", "A")?;
        vault.push_history("https://b.org", "B")?;
        assert_eq!(vault.recent_history(10)?.len(), 2);
        assert_eq!(vault.search_history("a.org")?.len(), 1);

        vault.clear_history()?;
        assert!(vault.recent_history(10)?.is_empty());
        Ok(())
    }

    #[test]
    fn retitle_touches_latest_visit_only() -> Result<()> {
        let tmp = TempVault::new("retitle");
        let vault = tmp.open("secret")?;
        vault.push_history("https://a.org", "")?;
        vault.push_history("https://a.org", "")?;
        assert!(vault.retitle_history("https://a.org", "A")?);
        assert!(!vault.retitle_history("https://a.org", "A")?, "déjà à jour");
        assert!(!vault.retitle_history("https://none.org", "x")?);
        let titles: Vec<String> = vault.recent_history(10)?.into_iter().map(|h| h.title).collect();
        assert_eq!(titles.iter().filter(|t| *t == "A").count(), 1);
        Ok(())
    }

    #[test]
    fn settings_round_trip() -> Result<()> {
        let tmp = TempVault::new("settings");
        let vault = tmp.open("secret")?;

        assert_eq!(vault.setting("adblock_whitelist")?, None);
        vault.set_setting("adblock_whitelist", r#"["example.com"]"#)?;
        assert_eq!(
            vault.setting("adblock_whitelist")?.as_deref(),
            Some(r#"["example.com"]"#)
        );
        // Upsert : la nouvelle valeur remplace l'ancienne
        vault.set_setting("adblock_whitelist", "[]")?;
        assert_eq!(vault.setting("adblock_whitelist")?.as_deref(), Some("[]"));
        Ok(())
    }

    #[test]
    fn mauvaise_passphrase_rejetee() -> Result<()> {
        let tmp = TempVault::new("badpass");
        {
            let vault = tmp.open("bonne-passphrase")?;
            vault.push_history("https://a.org", "A")?;
        }
        assert!(tmp.open("mauvaise-passphrase").is_err());
        // La bonne passphrase fonctionne toujours et les données persistent
        let vault = tmp.open("bonne-passphrase")?;
        assert_eq!(vault.recent_history(10)?.len(), 1);
        Ok(())
    }

    #[test]
    fn rekey_round_trips_raw_and_passphrase() -> Result<()> {
        let tmp = TempVault::new("rekey");
        let raw = Key::Raw(RawKey::generate()?);
        let raw2 = Key::Raw(RawKey::generate()?);
        let pass = Key::passphrase("mot-de-passe");
        {
            let vault = Vault::open_with(&tmp.path, &raw)?;
            assert!(!vault.has_master_password());
            vault.add_password(&Password::new("a.org", "u", "p1"))?;
            vault.push_history("https://a.org", "A")?; // passe par le WAL
        }
        assert!(Vault::check_key(&tmp.path, &raw));
        assert!(!Vault::check_key(&tmp.path, &raw2));
        assert!(!Vault::check_key(&tmp.path, &pass));

        // brute → passphrase
        {
            let vault = Vault::open_with(&tmp.path, &raw)?;
            vault.change_key(&pass)?;
            assert!(vault.has_master_password());
            vault.add_bookmark(&Bookmark::new("https://b.org", "B"))?; // écrit après rekey
        }
        assert!(!Vault::check_key(&tmp.path, &raw));
        assert!(Vault::open_with(&tmp.path, &raw).is_err());
        let vault = tmp.open("mot-de-passe")?;
        assert_eq!(vault.passwords_for("a.org")?[0].password, "p1");
        assert_eq!(vault.recent_history(10)?.len(), 1);
        assert_eq!(vault.list_bookmarks()?.len(), 1);

        // passphrase → autre brute
        vault.change_key(&raw2)?;
        assert!(!vault.has_master_password());
        drop(vault);
        assert!(tmp.open("mot-de-passe").is_err());
        let vault = Vault::open_with(&tmp.path, &raw2)?;
        assert_eq!(vault.passwords_for("a.org")?[0].password, "p1");
        assert_eq!(vault.list_bookmarks()?.len(), 1);
        Ok(())
    }

    #[test]
    fn check_key_never_creates() {
        let tmp = TempVault::new("nocreate");
        assert!(!Vault::check_key(&tmp.path, &Key::passphrase("x")));
        assert!(!tmp.path.exists());
    }

    #[test]
    fn migration_ancien_schema_sans_folder() -> Result<()> {
        let tmp = TempVault::new("oldschema");
        {
            let conn = Connection::open(&tmp.path)?;
            conn.pragma_update(None, "key", "secret")?;
            conn.execute_batch(
                "CREATE TABLE bookmarks (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    url TEXT NOT NULL, title TEXT NOT NULL,
                    tags TEXT NOT NULL DEFAULT '[]', created_at TEXT NOT NULL);
                 INSERT INTO bookmarks (url, title, created_at)
                    VALUES ('https://old.org', 'Old', '2020-01-01T00:00:00+00:00');
                 PRAGMA user_version = 1;",
            )?;
        }
        let vault = tmp.open("secret")?;
        vault.add_bookmark(&Bookmark::new("https://new.org", "New").in_folder("f"))?;
        let all = vault.list_bookmarks()?;
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|b| b.url == "https://old.org" && b.folder.is_empty()));
        assert!(all.iter().any(|b| b.url == "https://new.org" && b.folder == "f"));
        Ok(())
    }

    #[test]
    fn replace_all_preserve_created_at() -> Result<()> {
        let tmp = TempVault::new("replace");
        let vault = tmp.open("secret")?;
        let mut first = Bookmark::new("https://a.org", "A");
        first.created_at = "2021-05-05T10:00:00Z".parse()?;
        vault.add_bookmark(&first)?;

        let items = vec![Bookmark::new("https://a.org", "A2"), Bookmark::new("https://b.org", "B")];
        let b_created = items[1].created_at;
        vault.replace_bookmarks(&items)?;

        let all = vault.list_bookmarks()?;
        assert_eq!(all.len(), 2);
        let a = all.iter().find(|b| b.url == "https://a.org").unwrap();
        assert_eq!(a.title, "A2");
        assert_eq!(a.created_at, first.created_at);
        let b = all.iter().find(|b| b.url == "https://b.org").unwrap();
        assert_eq!(b.created_at, b_created);
        Ok(())
    }

    #[test]
    fn recherche_like_echappee() -> Result<()> {
        let tmp = TempVault::new("like");
        let vault = tmp.open("secret")?;
        vault.add_bookmark(&Bookmark::new("https://a.org", "100% sûr"))?;
        vault.add_bookmark(&Bookmark::new("https://b.org", "snake_case"))?;
        vault.add_bookmark(&Bookmark::new("https://c.org", "plain"))?;
        assert_eq!(vault.search_bookmarks("%")?.len(), 1);
        assert_eq!(vault.search_bookmarks("_")?.len(), 1);
        assert_eq!(vault.search_bookmarks("e_c")?.len(), 1);
        assert_eq!(vault.search_bookmarks("a\\b")?.len(), 0);

        vault.push_history("https://h.org/a_b", "x")?;
        vault.push_history("https://h.org/axb", "y")?;
        assert_eq!(vault.search_history("a_b")?.len(), 1);
        assert_eq!(vault.search_history("%")?.len(), 0);
        Ok(())
    }

    #[test]
    fn historique_borne() -> Result<()> {
        let tmp = TempVault::new("prune");
        let vault = tmp.open("secret")?;
        let cap = history::MAX_ENTRIES as usize;
        // Insertion en masse directe, puis un push déclenche l'élagage.
        vault.conn.execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1 + 10)
             INSERT INTO history (url, title, visited_at, uuid)
             SELECT 'https://x.org/' || i, 't', '2020-01-01T00:00:00Z', lower(hex(randomblob(16))) FROM n",
            [cap as i64],
        )?;
        vault.push_history("https://last.org", "last")?;
        let all = vault.recent_history(cap + 100)?;
        assert_eq!(all.len(), cap);
        assert_eq!(all[0].url, "https://last.org");
        Ok(())
    }
}
