//! Listes de sécurité téléchargées (malveillance, hameçonnage) — pur,
//! testé sur l'hôte ; le transport HTTPS est injecté (`ureq` sous Windows,
//! cf. `adblock::init_in_background`).
//!
//! Catalogue et règles : `nyx_core::filter_lists` (mêmes adresses
//! qu'Android). Fichiers dans `%LOCALAPPDATA%\Nyx\lists\` : `<id>.txt`,
//! et `stamps.txt` (`id date`, date du dernier téléchargement réussi).
//! Moteur sérialisé dans `engine.dat`, valable tant que `engine.key`
//! (version de Nyx + taille/date des listes) correspond.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use nyx_core::adfilter::ListKind;
use nyx_core::filter_lists::{self, ListDef, SECURITY_LISTS};
use nyx_core::guard_api;

const STAMPS: &str = "stamps.txt";
const ENGINE: &str = "engine.dat";
const ENGINE_KEY: &str = "engine.key";

/// Dossier des listes.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// `%LOCALAPPDATA%\Nyx\lists`.
    pub fn default_dir(localappdata: Option<&str>) -> Option<PathBuf> {
        localappdata.filter(|a| !a.trim().is_empty()).map(|a| PathBuf::from(a).join("Nyx").join("lists"))
    }

    fn list_path(&self, def: &ListDef) -> PathBuf {
        self.dir.join(format!("{}.txt", def.id))
    }

    /// Dates (secondes Unix) du dernier téléchargement réussi, par liste.
    pub fn stamp(&self, id: &str) -> u64 {
        std::fs::read_to_string(self.dir.join(STAMPS))
            .unwrap_or_default()
            .lines()
            .find_map(|l| l.split_once(' ').filter(|(k, _)| *k == id).and_then(|(_, v)| v.trim().parse().ok()))
            .unwrap_or(0)
    }

    fn set_stamp(&self, id: &str, at: u64) {
        let mut lines: Vec<String> = std::fs::read_to_string(self.dir.join(STAMPS))
            .unwrap_or_default()
            .lines()
            .filter(|l| l.split_once(' ').is_some_and(|(k, _)| k != id))
            .map(str::to_owned)
            .collect();
        lines.push(format!("{id} {at}"));
        let _ = write_atomic(&self.dir.join(STAMPS), lines.join("\n").as_bytes());
    }

    /// Clé du moteur sérialisé : version de Nyx + listes présentes.
    pub fn engine_key(&self) -> String {
        let mut key = format!("{}|", env!("CARGO_PKG_VERSION"));
        for def in SECURITY_LISTS {
            if let Ok(m) = std::fs::metadata(self.list_path(def)) {
                let at = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                key.push_str(&format!("{}:{}:{at},", def.id, m.len()));
            }
        }
        key
    }

    /// Moteur sérialisé encore valable ? Il est alors installé.
    pub fn load_cache(&self) -> bool {
        let key = std::fs::read_to_string(self.dir.join(ENGINE_KEY)).unwrap_or_default();
        let path = self.dir.join(ENGINE);
        let started = std::time::Instant::now();
        let ok = key == self.engine_key() && guard_api::load_cache(&path.to_string_lossy());
        if ok {
            let ms = started.elapsed().as_millis();
            crate::journal::info(crate::journal::area::NYXGUARD, format!("Moteur relu depuis le cache en {ms} ms"));
        }
        ok
    }

    /// Construit et installe le moteur : listes intégrées (`bundled`, gzip)
    /// + listes de sécurité téléchargées présentes ; puis le sérialise.
    pub fn build(&self, bundled: &[&[u8]]) -> bool {
        let (lists, kinds) = self.sources(bundled);
        let _ = std::fs::create_dir_all(&self.dir);
        let path = self.dir.join(ENGINE);
        let started = std::time::Instant::now();
        let stats = guard_api::build_kinds(&lists, &kinds, &path.to_string_lossy());
        let ok = stats.contains("\"ok\":true");
        // Journal : nombre de listes, taille, durée (jamais de règle ni d'adresse).
        let bytes: usize = lists.iter().map(Vec::len).sum();
        let text = format!("Moteur reconstruit : {} listes, {bytes} octets, {} ms", lists.len(), started.elapsed().as_millis());
        if ok {
            crate::journal::info(crate::journal::area::NYXGUARD, text);
        } else {
            crate::journal::erreur(crate::journal::area::NYXGUARD, format!("{text} — échec"));
        }
        if ok {
            let _ = write_atomic(&self.dir.join(ENGINE_KEY), self.engine_key().as_bytes());
        }
        ok
    }

    /// Listes à compiler et leur nature : intégrées puis téléchargées.
    pub fn sources(&self, bundled: &[&[u8]]) -> (Vec<Vec<u8>>, Vec<ListKind>) {
        let mut lists: Vec<Vec<u8>> = bundled.iter().map(|b| b.to_vec()).collect();
        let mut kinds = vec![ListKind::Ads; lists.len()];
        for def in SECURITY_LISTS {
            if let Ok(bytes) = std::fs::read(self.list_path(def)) {
                lists.push(bytes);
                kinds.push(def.kind);
            }
        }
        (lists, kinds)
    }

    /// Télécharge les listes dues (`now` : secondes Unix). `true` si au
    /// moins une a changé (le moteur est alors à reconstruire).
    pub fn update(&self, now: u64, fetch: &mut dyn FnMut(&str, usize) -> Result<String, String>) -> bool {
        let _ = std::fs::create_dir_all(&self.dir);
        let mut changed = false;
        for def in SECURITY_LISTS {
            if !filter_lists::due(def, self.stamp(def.id), now) {
                continue;
            }
            let started = std::time::Instant::now();
            let Ok(text) = filter_lists::download(def, fetch) else {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Warn, &format!("liste {} : téléchargement impossible", def.id));
                crate::journal::avert(crate::journal::area::NYXGUARD, format!("Liste {} : téléchargement impossible", def.id));
                continue;
            };
            let path = self.list_path(def);
            let same = std::fs::read(&path).is_ok_and(|old| old == text.as_bytes());
            crate::journal::info(
                crate::journal::area::NYXGUARD,
                format!(
                    "Liste {} téléchargée : {} octets en {} ms{}",
                    def.id,
                    text.len(),
                    started.elapsed().as_millis(),
                    if same { ", inchangée" } else { "" }
                ),
            );
            if !same && write_atomic(&path, text.as_bytes()).is_ok() {
                changed = true;
            }
            self.set_stamp(def.id, now);
        }
        changed
    }

    /// Prochaine vérification utile (secondes à attendre), bornée à 1 h ;
    /// 15 min tant qu'une liste n'a jamais pu être téléchargée.
    pub fn next_check(&self, now: u64) -> u64 {
        SECURITY_LISTS
            .iter()
            .map(|d| match self.stamp(d.id) {
                0 => 900,
                at => (at + d.period_secs()).saturating_sub(now),
            })
            .min()
            .unwrap_or(3600)
            .clamp(60, 3600)
    }
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_core::adfilter::{AdFilter, ListSource, Verdict};

    fn store(tag: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("nyx-win-lists-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Store::new(dir)
    }

    #[test]
    fn downloads_due_lists_and_builds_engine() {
        let s = store("a");
        let calls = std::cell::Cell::new(0);
        let mut fetch = |u: &str, _: usize| -> Result<String, String> {
            calls.set(calls.get() + 1);
            Ok(if u.contains("phishing") { "||phish-test.example^\n".into() } else { "||malware-test.example^\n".into() })
        };
        let now = 1_000_000;
        assert!(s.update(now, &mut fetch));
        assert_eq!(calls.get(), SECURITY_LISTS.len());
        assert_eq!(s.stamp("phishing-filter"), now);
        // Le lendemain moins une seconde : rien à faire.
        assert!(!s.update(now + filter_lists::DAY_SECS - 1, &mut fetch));
        assert_eq!(calls.get(), SECURITY_LISTS.len());
        // Le lendemain : téléchargées de nouveau, mais inchangées.
        assert!(!s.update(now + filter_lists::DAY_SECS, &mut fetch));
        assert!(s.next_check(now + filter_lists::DAY_SECS) >= 60);

        // Moteur compilé (sans l'installer : l'état global sert aux autres tests).
        let (lists, kinds) = s.sources(&[b"||ads-test.example^\n"]);
        assert_eq!(kinds, vec![ListKind::Ads, ListKind::Malware, ListKind::Malware, ListKind::Phishing]);
        let texts: Vec<String> = lists.iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect();
        let sources: Vec<_> = texts.iter().zip(&kinds).map(|(text, &kind)| ListSource { text, kind }).collect();
        let f = AdFilter::from_sources(&sources);
        assert_eq!(f.check_typed("https://phish-test.example/login"), Verdict::Phishing);
        assert_eq!(f.check_typed("https://malware-test.example/"), Verdict::Malware);
        // Clé du cache : suit les listes présentes.
        let key = s.engine_key();
        assert!(key.contains("phishing-filter:"), "{key}");
        std::fs::write(s.list_path(&SECURITY_LISTS[0]), "||autre.example^\n||x.example^\n").unwrap();
        assert_ne!(s.engine_key(), key);
        assert!(!s.load_cache(), "aucun moteur sérialisé");
        let _ = std::fs::remove_dir_all(&s.dir);
    }

    #[test]
    fn failures_keep_previous_lists() {
        let s = store("b");
        let mut fail = |_: &str, _: usize| -> Result<String, String> { Err("hors ligne".into()) };
        assert!(!s.update(10, &mut fail));
        assert_eq!(s.stamp("urlhaus"), 0, "un échec ne compte pas comme une mise à jour");
        assert_eq!(s.next_check(10), 900);
        assert!(Store::default_dir(Some("C:\\Users\\a\\AppData\\Local")).is_some_and(|d| d.ends_with("lists")));
        assert!(Store::default_dir(Some(" ")).is_none());
    }
}
