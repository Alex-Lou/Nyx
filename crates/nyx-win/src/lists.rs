//! Listes de filtrage téléchargées (pubs, traqueurs, popups, désagréments,
//! malveillance, hameçonnage) — pur, testé sur l'hôte ; le transport HTTPS
//! est injecté (`ureq` sous Windows, cf. `adblock::init_in_background`).
//!
//! Catalogue, niveaux et règles : `nyx_core::filter_lists`, source unique
//! partagée avec Android (mêmes listes, mêmes adresses, mêmes bornes).
//! Fichiers dans `%LOCALAPPDATA%\Nyx\lists\` : `<id>.txt`, et `stamps.txt`
//! (`id date`, date du dernier téléchargement réussi ; `@listes` : dernière
//! mise à jour des listes publicitaires). Moteur sérialisé dans
//! `engine.dat`, valable tant que `engine.key` (version de Nyx, niveau,
//! taille/date des listes ; le format du moteur porte son propre `MAGIC`)
//! correspond.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use nyx_core::adfilter::ListKind;
use nyx_core::filter_lists::{self, Level, ListDef};
use nyx_core::guard_api;

const STAMPS: &str = "stamps.txt";
const ENGINE: &str = "engine.dat";
const ENGINE_KEY: &str = "engine.key";
/// Clé de `stamps.txt` : dernière passe réussie sur les listes publicitaires.
const UPDATED: &str = "@listes";

/// Bilan d'une passe de téléchargement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pass {
    /// Au moins une liste a changé : moteur à reconstruire.
    pub changed: bool,
    /// Listes dont le téléchargement a échoué.
    pub failed: Vec<&'static str>,
    /// Listes tentées.
    pub tried: usize,
}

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

    /// Liste déjà téléchargée ?
    pub fn has(&self, def: &ListDef) -> bool {
        self.list_path(def).is_file()
    }

    /// Dates (secondes Unix) du dernier téléchargement réussi, par liste.
    pub fn stamp(&self, id: &str) -> u64 {
        std::fs::read_to_string(self.dir.join(STAMPS))
            .unwrap_or_default()
            .lines()
            .find_map(|l| l.split_once(' ').filter(|(k, _)| *k == id).and_then(|(_, v)| v.trim().parse().ok()))
            .unwrap_or(0)
    }

    /// Dernière mise à jour réussie des listes publicitaires (0 : jamais).
    pub fn updated_at(&self) -> u64 {
        self.stamp(UPDATED)
    }

    fn set_stamps(&self, stamps: &[(&str, u64)]) {
        if stamps.is_empty() {
            return;
        }
        let mut lines: Vec<String> = std::fs::read_to_string(self.dir.join(STAMPS))
            .unwrap_or_default()
            .lines()
            .filter(|l| l.split_once(' ').is_some_and(|(k, _)| stamps.iter().all(|(id, _)| k != *id)))
            .map(str::to_owned)
            .collect();
        lines.extend(stamps.iter().map(|(id, at)| format!("{id} {at}")));
        let _ = write_atomic(&self.dir.join(STAMPS), lines.join("\n").as_bytes());
    }

    /// Clé du moteur sérialisé : version de Nyx, niveau, listes présentes.
    pub fn engine_key(&self, level: Level) -> String {
        let mut key = format!("{}|{}|", env!("CARGO_PKG_VERSION"), level.as_str());
        for def in filter_lists::active(level) {
            if let Ok(m) = std::fs::metadata(self.list_path(def)) {
                let at = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                key.push_str(&format!("{}:{}:{at},", def.id, m.len()));
            }
        }
        key
    }

    /// Moteur sérialisé encore valable ? Il est alors installé.
    pub fn load_cache(&self, level: Level) -> bool {
        let key = std::fs::read_to_string(self.dir.join(ENGINE_KEY)).unwrap_or_default();
        let path = self.dir.join(ENGINE);
        let started = std::time::Instant::now();
        let ok = key == self.engine_key(level) && guard_api::load_cache(&path.to_string_lossy());
        if ok {
            let ms = started.elapsed().as_millis();
            crate::journal::info(crate::journal::area::NYXGUARD, format!("Moteur relu depuis le cache en {ms} ms"));
        }
        ok
    }

    /// Construit et installe le moteur : listes intégrées (`bundled`, gzip)
    /// puis listes téléchargées présentes pour `level` ; le sérialise.
    /// L'ancien moteur sert jusqu'à l'échange (atomique, `guard_api::install`).
    pub fn build(&self, level: Level, bundled: &[&[u8]]) -> bool {
        let key = self.engine_key(level);
        let (lists, kinds) = self.sources(level, bundled);
        let _ = std::fs::create_dir_all(&self.dir);
        let path = self.dir.join(ENGINE);
        let started = std::time::Instant::now();
        // Journal : nombre de listes et taille, lus avant que le moteur
        // ne prenne les listes (jamais de règle ni d'adresse).
        let (count, bytes) = (lists.len(), lists.iter().map(Vec::len).sum::<usize>());
        let stats = guard_api::build_kinds_owned(lists, &kinds, &path.to_string_lossy());
        let ok = stats.contains("\"ok\":true");
        let text = format!("Moteur reconstruit : {count} listes, {bytes} octets, {} ms", started.elapsed().as_millis());
        if ok {
            crate::journal::info(crate::journal::area::NYXGUARD, text);
        } else {
            crate::journal::erreur(crate::journal::area::NYXGUARD, format!("{text} — échec"));
        }
        if ok {
            let _ = write_atomic(&self.dir.join(ENGINE_KEY), key.as_bytes());
        }
        ok
    }

    /// Listes à compiler et leur nature : intégrées puis téléchargées.
    pub fn sources(&self, level: Level, bundled: &[&[u8]]) -> (Vec<Vec<u8>>, Vec<ListKind>) {
        let mut lists: Vec<Vec<u8>> = bundled.iter().map(|b| b.to_vec()).collect();
        let mut kinds = vec![ListKind::Ads; lists.len()];
        for def in filter_lists::active(level) {
            if let Ok(bytes) = std::fs::read(self.list_path(def)) {
                lists.push(bytes);
                kinds.push(def.kind);
            }
        }
        (lists, kinds)
    }

    /// Une liste active n'est pas encore là (nouveau niveau, catalogue
    /// enrichi par une mise à jour de Nyx) ?
    pub fn missing(&self, level: Level) -> bool {
        filter_lists::active(level).any(|d| !self.has(d))
    }

    /// Au moins une liste active est due (`now` : secondes Unix) ?
    pub fn any_due(&self, level: Level, now: u64) -> bool {
        filter_lists::active(level).any(|d| filter_lists::due(d, self.stamp(d.id), now))
    }

    /// Télécharge les listes dues (toutes si `force` : « Mettre à jour les
    /// listes »). Un échec garde la liste précédente.
    pub fn update(
        &self,
        level: Level,
        now: u64,
        force: bool,
        fetch: &mut dyn FnMut(&str, usize) -> Result<String, String>,
    ) -> Pass {
        let _ = std::fs::create_dir_all(&self.dir);
        let mut pass = Pass::default();
        let mut stamps: Vec<(&str, u64)> = Vec::new();
        let mut ads_ok = false;
        for def in filter_lists::active(level) {
            if !force && !filter_lists::due(def, self.stamp(def.id), now) {
                continue;
            }
            pass.tried += 1;
            let started = std::time::Instant::now();
            let Ok(text) = filter_lists::download(def, fetch) else {
                nyx_core::sec_log::emit(nyx_core::sec_log::Level::Warn, &format!("liste {} : téléchargement impossible", def.id));
                crate::journal::avert(crate::journal::area::NYXGUARD, format!("Liste {} : téléchargement impossible", def.id));
                pass.failed.push(def.id);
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
                pass.changed = true;
            }
            ads_ok |= !def.security();
            stamps.push((def.id, now));
        }
        if ads_ok {
            stamps.push((UPDATED, now));
        }
        self.set_stamps(&stamps);
        pass
    }

    /// Prochaine vérification utile (secondes à attendre), bornée à 1 h ;
    /// 15 min tant qu'une liste n'a jamais pu être téléchargée.
    pub fn next_check(&self, level: Level, now: u64) -> u64 {
        filter_lists::active(level)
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
    use nyx_core::filter_lists::{DAY_SECS, WEEK_SECS};

    fn store(tag: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("nyx-win-lists-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Store::new(dir)
    }

    fn fake(u: &str) -> String {
        if u.contains("phishing") {
            "||phish-test.example^\n".into()
        } else if u.contains("urlhaus") || u.contains("badware") {
            "||malware-test.example^\n".into()
        } else if u.contains("annoyance") {
            "##.newsletter-popup\n".into()
        } else {
            "||ads-list-test.example^\n".into()
        }
    }

    #[test]
    fn downloads_due_lists_and_builds_engine() {
        let s = store("a");
        let calls = std::cell::Cell::new(0);
        let mut fetch = |u: &str, _: usize| -> Result<String, String> {
            calls.set(calls.get() + 1);
            Ok(fake(u))
        };
        let now = 1_000_000;
        let standard = filter_lists::active(Level::Standard).count();
        assert!(s.missing(Level::Standard) && s.any_due(Level::Standard, now));
        let pass = s.update(Level::Standard, now, false, &mut fetch);
        assert!(pass.changed && pass.failed.is_empty());
        assert_eq!((calls.get(), pass.tried), (standard, standard));
        assert_eq!((s.stamp("phishing-filter"), s.updated_at()), (now, now));
        assert!(!s.missing(Level::Standard));
        assert!(s.missing(Level::Strict), "désagréments : niveau Strict seulement");
        // Le lendemain moins une seconde : rien à faire.
        assert!(!s.any_due(Level::Standard, now + DAY_SECS - 1));
        assert_eq!(s.update(Level::Standard, now + DAY_SECS - 1, false, &mut fetch), Pass::default());
        // Le lendemain : seulement les listes de sécurité, inchangées.
        let pass = s.update(Level::Standard, now + DAY_SECS, false, &mut fetch);
        assert_eq!((pass.tried, pass.changed), (filter_lists::SECURITY_LISTS.len(), false));
        assert_eq!(s.updated_at(), now, "listes publicitaires : chaque semaine");
        // « Mettre à jour les listes » : toutes, tout de suite.
        assert_eq!(s.update(Level::Standard, now + DAY_SECS, true, &mut fetch).tried, standard);
        assert_eq!(s.updated_at(), now + DAY_SECS);
        assert!(s.any_due(Level::Standard, now + DAY_SECS + WEEK_SECS));
        assert!(s.next_check(Level::Standard, now + DAY_SECS) >= 60);
        // Passage en Strict : seules les listes manquantes sont dues.
        let pass = s.update(Level::Strict, now + DAY_SECS, false, &mut fetch);
        assert_eq!(pass.tried, 3);
        assert!(!s.missing(Level::Strict));

        // Moteur compilé (sans l'installer : l'état global sert aux autres tests).
        let (lists, kinds) = s.sources(Level::Standard, &[b"||ads-test.example^\n"]);
        assert_eq!(lists.len(), 1 + standard);
        assert_eq!(kinds.iter().filter(|k| **k == ListKind::Malware).count(), 2);
        assert_eq!(kinds.iter().filter(|k| **k == ListKind::Phishing).count(), 1);
        assert_eq!(s.sources(Level::Strict, &[]).0.len(), filter_lists::CATALOG.len());
        let texts: Vec<String> = lists.iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect();
        let sources: Vec<_> = texts.iter().zip(&kinds).map(|(text, &kind)| ListSource { text, kind }).collect();
        let f = AdFilter::from_sources(&sources);
        assert_eq!(f.check_typed("https://phish-test.example/login"), Verdict::Phishing);
        assert_eq!(f.check_typed("https://malware-test.example/"), Verdict::Malware);
        assert!(f.should_block("https://ads-list-test.example/a.js", "https://news.example/", "script"));
        // Clé du cache : suit le niveau et les listes présentes.
        let key = s.engine_key(Level::Standard);
        assert!(key.contains("|standard|") && key.contains("phishing-filter:"), "{key}");
        assert!(!key.contains("fanboy"));
        assert!(s.engine_key(Level::Strict).contains("fanboy-annoyance:"));
        std::fs::write(s.list_path(&filter_lists::SECURITY_LISTS[0]), "||autre.example^\n||x.example^\n").unwrap();
        assert_ne!(s.engine_key(Level::Standard), key);
        assert!(!s.load_cache(Level::Standard), "aucun moteur sérialisé");
        let _ = std::fs::remove_dir_all(&s.dir);
    }

    #[test]
    fn failures_keep_previous_lists() {
        let s = store("b");
        let mut fail = |_: &str, _: usize| -> Result<String, String> { Err("hors ligne".into()) };
        let pass = s.update(Level::Standard, 10, false, &mut fail);
        assert!(!pass.changed);
        assert_eq!(pass.failed.len(), filter_lists::active(Level::Standard).count());
        assert_eq!(s.stamp("urlhaus"), 0, "un échec ne compte pas comme une mise à jour");
        assert_eq!(s.updated_at(), 0);
        assert_eq!(s.next_check(Level::Standard, 10), 900);
        // Une seule liste qui répond : les autres gardent leur échec.
        let mut one = |u: &str, _: usize| -> Result<String, String> {
            if u.contains("yoyo") { Ok("||x.example^\n".into()) } else { Err("HTTP 503".into()) }
        };
        let pass = s.update(Level::Standard, 20, false, &mut one);
        assert!(pass.changed && !pass.failed.contains(&"peter-lowe"));
        assert_eq!(s.updated_at(), 20);
        assert!(Store::default_dir(Some("C:\\Users\\a\\AppData\\Local")).is_some_and(|d| d.ends_with("lists")));
        assert!(Store::default_dir(Some(" ")).is_none());
        let _ = std::fs::remove_dir_all(&s.dir);
    }
}
