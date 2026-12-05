//! Journal de diagnostic du PC — `%LOCALAPPDATA%\Nyx\logs\nyx.log`.
//!
//! Politique (niveaux, masquage, format, rotation, mode détaillé) :
//! `nyx_core::journal`. Ici, seulement l'écriture :
//! • [`log`] met en forme la ligne (déjà masquée), la garde en mémoire
//!   (500 dernières, page « Journal de diagnostic ») et la confie au fil
//!   `nyx-journal` par un canal borné ; canal plein → ligne comptée
//!   perdue, jamais d'attente : le thread UI n'est jamais bloqué ;
//! • le fil écrit par lots (tampon vidé quand le canal est vide), tourne
//!   les fichiers à ≈ 1 Mo (`nyx.log`, `.1`, `.2`) ;
//! • [`append_direct`] : écriture immédiate sans verrou ni fil, pour le
//!   filtre d'exception native (processus en train de mourir).
//!
//! Module testé partout (fichiers temporaires).

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub use nyx_core::journal::area;
use nyx_core::journal::{self as policy, Level, Record, Ring, Verbosity};

/// Lignes en attente d'écriture au plus (au-delà : perdues, comptées).
const QUEUE: usize = 1024;
/// Fichier du réglage « Normal / Détaillé ».
const LEVEL_FILE: &str = "niveau.txt";

enum Msg {
    Line(String),
    /// « Effacer » : fichiers vidés.
    Clear,
    /// Nouveau réglage à écrire (`niveau.txt`).
    Level(String),
    /// Vider le tampon, puis répondre.
    Flush(SyncSender<()>),
}

/// Journal ouvert (un par processus en production, cf. [`init`]).
pub struct Journal {
    dir: PathBuf,
    tx: SyncSender<Msg>,
    ring: Arc<Mutex<Ring<String>>>,
    verbosity: Mutex<Verbosity>,
    dropped: AtomicU64,
    home: Option<String>,
    /// Décalage local (minutes) du dernier enregistrement (filtre natif).
    offset: AtomicI32,
}

impl Journal {
    /// Ouvre le journal dans `dir` (créé) et lance le fil d'écriture.
    /// `home` : `%USERPROFILE%`, masqué dans chaque ligne.
    pub fn start(dir: PathBuf, home: Option<String>) -> Option<Arc<Self>> {
        fs::create_dir_all(&dir).ok()?;
        let verbosity = fs::read_to_string(dir.join(LEVEL_FILE)).map(|s| Verbosity::parse(&s)).unwrap_or_default();
        let (tx, rx) = mpsc::sync_channel(QUEUE);
        let ring = Arc::new(Mutex::new(Ring::new(policy::VIEW_LINES)));
        let journal = Arc::new(Self {
            dir: dir.clone(),
            tx,
            ring: ring.clone(),
            verbosity: Mutex::new(verbosity),
            dropped: AtomicU64::new(0),
            home: home.filter(|h| !h.trim().is_empty()),
            offset: AtomicI32::new(local_offset_min()),
        });
        std::thread::Builder::new().name("nyx-journal".into()).spawn(move || writer(dir, rx, ring)).ok()?;
        Some(journal)
    }

    /// Ce niveau est-il écrit maintenant ?
    pub fn enabled(&self, level: Level) -> bool {
        level != Level::Detail || self.verbosity().is_detailed(unix_secs())
    }

    /// Écrit un enregistrement (masqué) ; ne bloque jamais.
    pub fn log(&self, level: Level, area: &str, message: &str) {
        if level == Level::Detail && !self.expire_detail() {
            return;
        }
        let offset = local_offset_min();
        self.offset.store(offset, Ordering::Relaxed);
        let line = Record::new(unix_ms(), offset, level, area, message, self.home.as_deref()).line();
        self.push(line);
    }

    fn push(&self, line: String) {
        if let Ok(mut ring) = self.ring.lock() {
            ring.push(line.clone());
        }
        let lost = self.dropped.swap(0, Ordering::Relaxed);
        if lost > 0 {
            let note = Record::new(unix_ms(), self.offset.load(Ordering::Relaxed), Level::Avertissement, area::JOURNAL,
                &format!("{lost} ligne(s) perdue(s) : écriture en retard"), None);
            let _ = self.tx.try_send(Msg::Line(note.line()));
        }
        match self.tx.try_send(Msg::Line(line)) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                self.dropped.fetch_add(lost + 1, Ordering::Relaxed);
            }
            Err(TrySendError::Disconnected(_)) => {}
        }
    }

    /// Mode détaillé encore valable ? Sinon, retour au mode normal (noté).
    fn expire_detail(&self) -> bool {
        let now = unix_secs();
        let current = self.verbosity();
        if current.is_detailed(now) {
            return true;
        }
        if matches!(current, Verbosity::Detailed { .. }) {
            self.store_verbosity(Verbosity::Normal);
            self.log(Level::Info, area::JOURNAL, "Mode détaillé coupé automatiquement (24 h écoulées)");
        }
        false
    }

    pub fn verbosity(&self) -> Verbosity {
        self.verbosity.lock().map(|v| *v).unwrap_or_default()
    }

    fn store_verbosity(&self, v: Verbosity) {
        if let Ok(mut cur) = self.verbosity.lock() {
            *cur = v;
        }
        let _ = self.tx.try_send(Msg::Level(v.serialize()));
    }

    /// « Détaillé » (24 h) ou « Normal ».
    pub fn set_detailed(&self, on: bool) {
        let v = if on { Verbosity::detailed_from(unix_secs()) } else { Verbosity::Normal };
        self.store_verbosity(v);
        let text = if on { "Mode détaillé activé pour 24 h" } else { "Mode normal" };
        self.log(Level::Info, area::JOURNAL, text);
    }

    /// Dernières lignes (500 au plus), de la plus ancienne à la plus récente.
    pub fn lines(&self) -> Vec<String> {
        self.ring.lock().map(|r| r.iter().cloned().collect()).unwrap_or_default()
    }

    /// « Effacer » : mémoire et fichiers.
    pub fn clear(&self) {
        if let Ok(mut ring) = self.ring.lock() {
            ring.clear();
        }
        let _ = self.tx.try_send(Msg::Clear);
        self.log(Level::Info, area::JOURNAL, "Journal effacé");
    }

    /// Attend que tout soit écrit (au plus `timeout`) : arrêt, plantage.
    pub fn flush(&self, timeout: Duration) -> bool {
        let (ack, done) = mpsc::sync_channel(1);
        self.tx.send_timeout_compat(Msg::Flush(ack), timeout) && done.recv_timeout(timeout).is_ok()
    }

    /// Écriture immédiate, sans verrou ni fil (filtre d'exception native).
    pub fn append_direct(&self, level: Level, area: &str, message: &str) {
        let line = Record::new(unix_ms(), self.offset.load(Ordering::Relaxed), level, area, message, None).line();
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(self.dir.join(policy::FILE_NAME)) {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// `SyncSender::send` borné dans le temps (pas d'API standard) : essais
/// répétés jusqu'à `timeout`.
trait SendTimeout {
    fn send_timeout_compat(&self, msg: Msg, timeout: Duration) -> bool;
}

impl SendTimeout for SyncSender<Msg> {
    fn send_timeout_compat(&self, mut msg: Msg, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            match self.try_send(msg) {
                Ok(()) => return true,
                Err(TrySendError::Disconnected(_)) => return false,
                Err(TrySendError::Full(m)) => {
                    if std::time::Instant::now() >= deadline {
                        return false;
                    }
                    msg = m;
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }
}

/// Fil d'écriture : relit la fin du journal précédent (page du journal),
/// puis écrit par lots jusqu'à la fermeture du canal.
fn writer(dir: PathBuf, rx: Receiver<Msg>, ring: Arc<Mutex<Ring<String>>>) {
    let previous = read_tail(&dir, policy::VIEW_LINES);
    if let Ok(mut r) = ring.lock() {
        r.prepend(previous);
    }
    let path = dir.join(policy::FILE_NAME);
    let mut out = Output::open(&path);
    // Un lot = tout ce qui attend dans le canal ; tampon vidé à la fin du lot.
    while let Ok(first) = rx.recv() {
        let mut next = Some(first);
        while let Some(msg) = next.take() {
            match msg {
                Msg::Line(line) => out.write_line(&dir, &line),
                Msg::Clear => {
                    out.close();
                    for i in 1..policy::KEEP_FILES {
                        let _ = fs::remove_file(dir.join(policy::file_name(i)));
                    }
                    let _ = File::create(&path);
                    out = Output::open(&path);
                }
                Msg::Level(text) => {
                    let _ = fs::write(dir.join(LEVEL_FILE), text);
                }
                Msg::Flush(ack) => {
                    out.flush();
                    let _ = ack.try_send(());
                }
            }
            next = rx.try_recv().ok();
        }
        out.flush();
    }
    out.flush();
}

/// Fichier courant et sa taille (rotation).
struct Output {
    path: PathBuf,
    file: Option<BufWriter<File>>,
    size: u64,
}

impl Output {
    fn open(path: &Path) -> Self {
        let file = OpenOptions::new().create(true).append(true).open(path).ok();
        let size = file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
        Self { path: path.to_owned(), file: file.map(|f| BufWriter::with_capacity(16 * 1024, f)), size }
    }

    fn write_line(&mut self, dir: &Path, line: &str) {
        let incoming = line.len() as u64 + 2;
        if policy::should_rotate(self.size, incoming) {
            self.close();
            rotate(dir);
            *self = Self::open(&self.path.clone());
        }
        if let Some(f) = &mut self.file {
            if writeln!(f, "{line}").is_ok() {
                self.size += incoming;
            }
        }
    }

    fn flush(&mut self) {
        if let Some(f) = &mut self.file {
            let _ = f.flush();
        }
    }

    fn close(&mut self) {
        self.flush();
        self.file = None;
    }
}

/// `nyx.log.1` → `.2`, `nyx.log` → `.1` (le plus ancien disparaît).
fn rotate(dir: &Path) {
    for i in (1..policy::KEEP_FILES).rev() {
        let from = dir.join(policy::file_name(i - 1));
        let to = dir.join(policy::file_name(i));
        let _ = fs::remove_file(&to);
        let _ = fs::rename(from, to);
    }
}

/// Dernières lignes écrites (fichier précédent compris si besoin).
pub fn read_tail(dir: &Path, n: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for i in 0..policy::KEEP_FILES {
        let Ok(text) = fs::read_to_string(dir.join(policy::file_name(i))) else { continue };
        let mut chunk: Vec<String> = policy::tail_lines(&text, n - lines.len()).into_iter().map(str::to_owned).collect();
        chunk.append(&mut lines);
        lines = chunk;
        if lines.len() >= n {
            break;
        }
    }
    lines
}

fn unix_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn unix_secs() -> i64 {
    unix_ms() / 1000
}

fn local_offset_min() -> i32 {
    chrono::Local::now().offset().local_minus_utc() / 60
}

// ── Journal du processus ────────────────────────────────────────────────

static GLOBAL: OnceLock<Arc<Journal>> = OnceLock::new();

/// `%LOCALAPPDATA%\Nyx\logs`.
pub fn dir_path(localappdata: Option<&str>) -> Option<PathBuf> {
    let base = localappdata.filter(|d| !d.trim().is_empty())?;
    Some(Path::new(base).join("Nyx").join("logs"))
}

/// Ouvre le journal du processus (une fois, au tout début de `main`).
pub fn init(localappdata: Option<&str>, home: Option<String>) -> bool {
    let Some(dir) = dir_path(localappdata) else { return false };
    match Journal::start(dir, home) {
        Some(j) => GLOBAL.set(j).is_ok(),
        None => false,
    }
}

/// Journal du processus (`None` avant [`init`] ou en test).
pub fn get() -> Option<&'static Arc<Journal>> {
    GLOBAL.get()
}

/// Écrit dans le journal du processus (rien avant [`init`]).
pub fn log(level: Level, area: &str, message: impl AsRef<str>) {
    if let Some(j) = GLOBAL.get() {
        j.log(level, area, message.as_ref());
    }
}

pub fn erreur(area: &str, message: impl AsRef<str>) {
    log(Level::Erreur, area, message);
}

pub fn avert(area: &str, message: impl AsRef<str>) {
    log(Level::Avertissement, area, message);
}

pub fn info(area: &str, message: impl AsRef<str>) {
    log(Level::Info, area, message);
}

/// Niveau détail : le message n'est construit qu'en mode détaillé.
pub fn detail(area: &str, message: impl FnOnce() -> String) {
    if let Some(j) = GLOBAL.get().filter(|j| j.enabled(Level::Detail)) {
        j.log(Level::Detail, area, &message());
    }
}

/// Mode détaillé en vigueur ?
pub fn is_detailed() -> bool {
    GLOBAL.get().is_some_and(|j| j.enabled(Level::Detail))
}

/// Échec d'un appel COM / WebView2 : `quoi` + HRESULT en hexadécimal.
pub fn hresult(area: &str, what: &str, code: i32) {
    erreur(area, format!("{what} : échec HRESULT 0x{:08X}", code as u32));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nyx-journal-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn writes_masked_lines_and_keeps_them_in_memory() {
        let dir = temp_dir("write");
        let j = Journal::start(dir.clone(), Some(r"C:\Users\Lou".into())).unwrap();
        j.log(Level::Info, area::ONGLETS, r"ouvert https://bank.test/compte?token=1 depuis C:\Users\Lou\x");
        j.log(Level::Detail, area::ONGLETS, "invisible en mode normal");
        assert!(j.flush(Duration::from_secs(5)));
        let text = fs::read_to_string(dir.join("nyx.log")).unwrap();
        assert!(text.contains("[onglets] ouvert https://bank.test depuis %USERPROFILE%\\x"), "{text}");
        assert!(!text.contains("token") && !text.contains("invisible"));
        assert_eq!(j.lines().len(), 1);
        // Mode détaillé : écrit, et réglage gardé sur le disque.
        j.set_detailed(true);
        j.log(Level::Detail, area::ONGLETS, "visible");
        assert!(j.flush(Duration::from_secs(5)));
        assert!(fs::read_to_string(dir.join("nyx.log")).unwrap().contains("DÉTAIL [onglets] visible"));
        assert!(fs::read_to_string(dir.join(LEVEL_FILE)).unwrap().starts_with("detail "));
        // Effacer : fichiers et mémoire vidés (seule la note reste).
        j.clear();
        assert!(j.flush(Duration::from_secs(5)));
        let text = fs::read_to_string(dir.join("nyx.log")).unwrap();
        assert!(!text.contains("visible") && text.contains("Journal effacé"), "{text}");
        assert_eq!(j.lines().len(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn expired_detail_mode_falls_back_to_normal() {
        let dir = temp_dir("expire");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(LEVEL_FILE), "detail 10").unwrap();
        let j = Journal::start(dir.clone(), None).unwrap();
        assert!(!j.enabled(Level::Detail));
        j.log(Level::Detail, area::RESEAU, "rien");
        assert!(j.flush(Duration::from_secs(5)));
        assert_eq!(j.verbosity(), Verbosity::Normal);
        assert!(j.lines().iter().any(|l| l.contains("coupé automatiquement")));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rotation_keeps_three_bounded_files() {
        let dir = temp_dir("rotate");
        fs::create_dir_all(&dir).unwrap();
        let mut out = Output::open(&dir.join("nyx.log"));
        let line = "x".repeat(1000);
        for _ in 0..4000 {
            out.write_line(&dir, &line);
        }
        out.flush();
        for i in 0..3 {
            let len = fs::metadata(dir.join(policy::file_name(i))).unwrap().len();
            assert!(len <= policy::MAX_FILE_BYTES, "{i} : {len}");
        }
        assert!(!dir.join("nyx.log.3").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn tail_spans_rotated_files_and_seeds_memory() {
        let dir = temp_dir("tail");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("nyx.log.1"), "a\nb\n").unwrap();
        fs::write(dir.join("nyx.log"), "c\n").unwrap();
        assert_eq!(read_tail(&dir, 2), ["b", "c"]);
        assert_eq!(read_tail(&dir, 10), ["a", "b", "c"]);
        let j = Journal::start(dir.clone(), None).unwrap();
        j.log(Level::Erreur, area::PLANTAGE, "neuf");
        assert!(j.flush(Duration::from_secs(5)));
        let lines = j.lines();
        assert_eq!(&lines[..3], ["a", "b", "c"]);
        assert!(lines[3].contains("[plantage] neuf"));
        j.append_direct(Level::Erreur, area::PLANTAGE, "direct");
        assert!(fs::read_to_string(dir.join("nyx.log")).unwrap().contains("direct"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn dir_under_localappdata() {
        assert_eq!(dir_path(Some(r"C:\L")).unwrap(), Path::new(r"C:\L").join("Nyx").join("logs"));
        assert!(dir_path(None).is_none() && dir_path(Some(" ")).is_none());
    }
}
