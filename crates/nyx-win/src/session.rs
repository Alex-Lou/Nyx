//! « Rouvrir les onglets au démarrage » et « Fermé récemment » — pur,
//! testé sur l'hôte (même modèle que `TabSession.kt` / `ClosedTabs.kt`).
//!
//! Contenu : pour chaque onglet NORMAL, dans l'ordre, l'URL, le titre et le
//! zoom, plus l'onglet actif et les 10 derniers onglets normaux fermés.
//! Jamais un onglet privé, jamais une page d'alerte NyxGuard, jamais une
//! page interne liée à un onglet (source, console).
//!
//! Les URL sont sensibles : le fichier `%LOCALAPPDATA%\Nyx\session.dat` est
//! scellé par DPAPI (`vault::keyfile::Seal`, compte Windows courant) ; un
//! échec de scellement n'écrit rien (jamais en clair). Écritures sur un fil
//! dédié ([`Writer`]) : regroupées ([`DEBOUNCE`]), seulement quand le
//! contenu change, atomiques (fichier temporaire puis renommage).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use vault::keyfile::Seal;

use crate::nav;
use crate::tabs::{SlotRef, TabId, Tabs};

/// Nom du fichier de session (dans `%LOCALAPPDATA%\Nyx`).
pub const FILE_NAME: &str = "session.dat";
/// En-tête du fichier (détecte un fichier étranger ou tronqué).
const MAGIC: &[u8] = b"NYXSESS1\n";
const VERSION: u32 = 1;

/// Regroupement des écritures.
pub const DEBOUNCE: Duration = Duration::from_millis(1500);

/// Garde-fous : nombre d'onglets, longueurs d'URL et de titre enregistrés.
const MAX_TABS: usize = 200;
const MAX_URL: usize = 8192;
const MAX_TITLE: usize = 300;
/// Fichier relu au plus (octets) : 200 onglets de 8 Kio, plus le scellement.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// Onglets normaux fermés récemment, au plus.
pub const CLOSED_MAX: usize = 10;

/// Réglages locaux (jamais synchronisés : préfixe `local.` du coffre).
pub const PREFS_KEY: &str = "local.onglets";

/// `%LOCALAPPDATA%\Nyx\session.dat`. `None` si `LOCALAPPDATA` est absent.
pub fn path(localappdata: Option<&str>) -> Option<PathBuf> {
    localappdata
        .filter(|a| !a.trim().is_empty())
        .map(|a| PathBuf::from(format!(r"{}\Nyx\{FILE_NAME}", a.trim_end_matches(['\\', '/']))))
}

// ── Réglages ────────────────────────────────────────────────────────────

/// Réglages des onglets (Paramètres › Onglets).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prefs {
    /// « Rouvrir les onglets au démarrage » (activé par défaut).
    pub restore: bool,
    /// Suggestions de recherche DuckDuckGo (coupées par défaut).
    pub remote: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { restore: true, remote: false }
    }
}

impl Prefs {
    /// Lu depuis `restore=1&remote=0` ; clé absente ou illisible : défaut.
    pub fn parse(query: &str) -> Self {
        let d = Self::default();
        let flag = |k: &str, def: bool| match nav::query_param(query, k) {
            Some("1") => true,
            Some("0") => false,
            _ => def,
        };
        Self { restore: flag("restore", d.restore), remote: flag("remote", d.remote) }
    }

    pub fn to_query(self) -> String {
        format!("restore={}&remote={}", u8::from(self.restore), u8::from(self.remote))
    }
}

/// Action des Paramètres (`nyx://onglets/restore?on=1`, `…/remote?on=0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabsOp {
    Restore(bool),
    Remote(bool),
}

/// Préfixe des actions (chemin interne).
pub const PREFIX: &str = "onglets/";

impl TabsOp {
    /// `path` : chemin interne (`onglets/restore`), `query` : `on=0|1`.
    pub fn parse(path: &str, query: &str) -> Option<Self> {
        let on = match nav::query_param(query, "on")? {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        match path.strip_prefix(PREFIX)? {
            "restore" => Some(Self::Restore(on)),
            "remote" => Some(Self::Remote(on)),
            _ => None,
        }
    }

    pub fn apply(self, prefs: &mut Prefs) {
        match self {
            Self::Restore(on) => prefs.restore = on,
            Self::Remote(on) => prefs.remote = on,
        }
    }
}

fn chk(on: bool) -> &'static str {
    if on {
        " checked"
    } else {
        ""
    }
}

/// « Rouvrir les onglets au démarrage » (Paramètres › Navigation ;
/// interrupteur hors formulaire : `nyx://onglets/restore?on=`, revalidé
/// par `nav`).
pub fn restore_row(prefs: Prefs) -> String {
    format!(
        r#"<div class="row">
            <div class="row-text"><div class="row-label">Rouvrir les onglets au démarrage</div>
                <div class="row-desc">Les onglets normaux et la liste « Fermé récemment » reviennent au lancement suivant ; seul l'onglet affiché se recharge. Jamais les onglets privés. Liste chiffrée par Windows (DPAPI), sur cet ordinateur seulement.</div></div>
            <label class="toggle"><input type="checkbox" data-toggle="nyx://onglets/restore?on="{}><span class="slider"></span></label>
        </div>"#,
        chk(prefs.restore)
    )
}

/// « Suggestions de recherche DuckDuckGo » (Paramètres › Confidentialité ;
/// `nyx://onglets/remote?on=`).
pub fn remote_row(prefs: Prefs) -> String {
    format!(
        r#"<div class="row">
            <div class="row-text"><div class="row-label">Suggestions de recherche DuckDuckGo</div>
                <div class="row-desc">Le texte tapé dans la barre d'adresse est envoyé à DuckDuckGo, sans cookie, pour proposer des recherches. Jamais une adresse ni un mot de passe probable, jamais dans un onglet privé. Les favoris et l'historique, eux, sont toujours proposés sans réseau.</div></div>
            <label class="toggle"><input type="checkbox" data-toggle="nyx://onglets/remote?on="{}><span class="slider"></span></label>
        </div>"#,
        chk(prefs.remote)
    )
}

// ── Entrées enregistrées ────────────────────────────────────────────────

/// Onglet enregistré ; `url` vide = page Nouvel onglet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    #[serde(rename = "u")]
    pub url: String,
    #[serde(rename = "t", default)]
    pub title: String,
    /// Facteur de zoom (1.0 = 100 %).
    #[serde(rename = "z", default = "one")]
    pub zoom: f64,
}

fn one() -> f64 {
    1.0
}

fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => s[..i].to_string(),
        None => s.to_string(),
    }
}

/// Facteur de zoom ramené aux bornes de WebView2 (25 % à 500 %).
fn sane_zoom(z: f64) -> f64 {
    if z.is_finite() && z > 0.0 {
        z.clamp(0.25, 5.0)
    } else {
        1.0
    }
}

/// Entrée à enregistrer pour un onglet normal, ou `None` s'il ne doit pas
/// revenir : page d'alerte NyxGuard, page interne liée à un onglet
/// (source, console), schéma non web (`data:`, `blob:`, `file:`…), URL
/// démesurée. Nouvel onglet et `about:blank` reviennent en Nouvel onglet ;
/// Paramètres, Favoris et Historique reviennent tels quels.
pub fn entry(url: &str, title: &str, zoom: f64) -> Option<Saved> {
    let zoom = sane_zoom(zoom);
    if crate::guard::is_blocked_page(url) {
        return None;
    }
    // Page « hors ligne » : l'adresse demandée revient (nouvel essai).
    if crate::hors_ligne::is_page(url) {
        return crate::hors_ligne::target_of(url).and_then(|target| entry(&target, title, zoom));
    }
    if url.is_empty() || url == "about:blank" || nav::is_newtab(url) {
        return Some(Saved { url: String::new(), title: String::new(), zoom });
    }
    if url.len() > MAX_URL {
        return None;
    }
    if nav::is_internal(url) {
        let path = url.split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
        let known = [nav::SETTINGS_URL, nav::BOOKMARKS_URL, nav::HISTORY_URL];
        return known
            .iter()
            .find(|k| path.eq_ignore_ascii_case(k))
            .map(|k| Saved { url: (*k).to_string(), title: String::new(), zoom });
    }
    let web = matches!(nyx_core::url::scheme_of(url).as_deref(), Some("http" | "https"));
    web.then(|| Saved { url: url.to_string(), title: clip(title.trim(), MAX_TITLE), zoom })
}

/// Vraie page à garder dans « Fermé récemment » (jamais Nouvel onglet).
fn closed_entry(url: &str, title: &str) -> Option<Saved> {
    entry(url, title, 1.0).filter(|s| !s.url.is_empty())
}

// ── Fermés récemment ────────────────────────────────────────────────────

/// Onglets normaux fermés récemment, le plus récent d'abord ([`CLOSED_MAX`]
/// au plus, une adresse une seule fois).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClosedTabs {
    entries: Vec<Saved>,
}

impl ClosedTabs {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Le plus récent d'abord.
    pub fn list(&self) -> &[Saved] {
        &self.entries
    }

    /// Onglet fermé : retenu s'il était normal et montrait une vraie page
    /// (même adresse : remontée en tête). `true` s'il a été retenu.
    pub fn push(&mut self, url: &str, title: &str, private: bool) -> bool {
        if private {
            return false;
        }
        let Some(saved) = closed_entry(url, title) else { return false };
        self.entries.retain(|e| e.url != saved.url);
        self.entries.insert(0, saved);
        self.entries.truncate(CLOSED_MAX);
        true
    }

    /// Retire et rend l'entrée `index` (0 = la plus récente).
    pub fn take(&mut self, index: usize) -> Option<Saved> {
        (index < self.entries.len()).then(|| self.entries.remove(index))
    }

    /// Relu depuis la session (le plus récent d'abord), après ceux fermés
    /// entre-temps.
    pub fn restore(&mut self, saved: &[Saved]) {
        let fresh = std::mem::take(&mut self.entries);
        for s in fresh.iter().chain(saved) {
            if self.entries.len() >= CLOSED_MAX {
                break;
            }
            if !self.entries.iter().any(|e| e.url == s.url) {
                self.entries.push(s.clone());
            }
        }
    }
}

// ── Instantané ──────────────────────────────────────────────────────────

/// Onglets normaux dans l'ordre, index de l'actif, fermés récents.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub tabs: Vec<Saved>,
    pub active: usize,
    pub closed: Vec<Saved>,
}

/// Instantané des onglets à enregistrer. `zoom` : facteur courant d'un
/// onglet éveillé (les onglets en sommeil gardent le leur). Onglet actif
/// privé ou non enregistrable : le dernier onglet enregistré qui le
/// précède devient l'actif.
pub fn snapshot<T>(tabs: &Tabs<T>, zoom: impl Fn(&T) -> f64, closed: &ClosedTabs) -> Snapshot {
    let mut out = Snapshot { closed: closed.list().to_vec(), ..Snapshot::default() };
    let active = tabs.active_id();
    for slot in tabs.slots() {
        if out.tabs.len() >= MAX_TABS {
            break;
        }
        let saved = match &slot {
            SlotRef::Awake(t) if t.private => None,
            SlotRef::Awake(t) => entry(&t.url, &t.title, zoom(&t.view)),
            SlotRef::Asleep(a) => entry(&a.url, &a.title, a.zoom),
        };
        if let Some(saved) = saved {
            out.tabs.push(saved);
        }
        if Some(slot.id()) == active {
            out.active = out.tabs.len().saturating_sub(1);
        }
    }
    out
}

#[derive(Serialize, Deserialize)]
struct Wire {
    v: u32,
    #[serde(default)]
    a: usize,
    #[serde(default)]
    t: Vec<Saved>,
    #[serde(default)]
    c: Vec<Saved>,
}

/// Instantané → JSON compact (`{"v":1,"a":…,"t":[…],"c":[…]}`).
pub fn encode(s: &Snapshot) -> String {
    let tabs: Vec<Saved> = s.tabs.iter().take(MAX_TABS).cloned().collect();
    let closed: Vec<Saved> = s.closed.iter().take(CLOSED_MAX).cloned().collect();
    let a = s.active.min(tabs.len().saturating_sub(1));
    serde_json::to_string(&Wire { v: VERSION, a, t: tabs, c: closed }).unwrap_or_default()
}

/// Contenu relu et revalidé entrée par entrée (fichier ancien ou abîmé) ;
/// `None` s'il n'y a rien à rouvrir.
pub fn decode(json: &str) -> Option<Snapshot> {
    let wire: Wire = serde_json::from_str(json).ok()?;
    if wire.v != VERSION {
        return None;
    }
    let mut tabs = Vec::new();
    let mut active = 0;
    for (i, t) in wire.t.iter().take(MAX_TABS).enumerate() {
        if let Some(saved) = entry(&t.url, &t.title, t.zoom) {
            if i <= wire.a {
                active = tabs.len();
            }
            tabs.push(saved);
        }
    }
    let mut closed: Vec<Saved> = Vec::new();
    for c in wire.c.iter().take(CLOSED_MAX) {
        if let Some(saved) = closed_entry(&c.url, &c.title) {
            if !closed.iter().any(|x| x.url == saved.url) {
                closed.push(saved);
            }
        }
    }
    (!tabs.is_empty() || !closed.is_empty()).then_some(Snapshot { tabs, active, closed })
}

// ── Fichier ─────────────────────────────────────────────────────────────

/// Écrit `bytes` d'un seul coup : `path.tmp`, synchronisé, puis renommé
/// (remplace l'ancien fichier, `MoveFileEx` sous Windows).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = tmp_path(path);
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".tmp");
    PathBuf::from(p)
}

/// Scelle et écrit le JSON ; rien n'est écrit si le scellement échoue.
pub fn store<S: Seal>(path: &Path, json: &str, seal: &S) -> Result<(), String> {
    let sealed = seal.seal(json.as_bytes()).map_err(|e| format!("scellement : {e:#}"))?;
    let mut bytes = Vec::with_capacity(MAGIC.len() + sealed.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&sealed);
    write_atomic(path, &bytes).map_err(|e| format!("écriture : {e}"))
}

/// Relit la session : `None` si absente, trop grande, étrangère,
/// indescellable (autre compte, autre machine) ou vide.
pub fn read<S: Seal>(path: &Path, seal: &S) -> Option<Snapshot> {
    if std::fs::metadata(path).ok()?.len() > MAX_FILE {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let sealed = bytes.strip_prefix(MAGIC)?;
    let plain = seal.unseal(sealed).ok()?;
    decode(std::str::from_utf8(&plain).ok()?)
}

/// Supprime la session enregistrée (et un éventuel reste temporaire).
pub fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(tmp_path(path));
}

// ── Fil d'écriture ──────────────────────────────────────────────────────

enum Msg {
    Save(String),
    Discard,
}

/// Fil d'écriture de la session : chaque [`Writer::save`] remplace le
/// contenu en attente ; l'écriture a lieu [`DEBOUNCE`] après le dernier
/// changement. À la destruction, ce qui attend est écrit aussitôt.
pub struct Writer {
    tx: Option<Sender<Msg>>,
    thread: Option<JoinHandle<()>>,
    /// Dernier contenu confié (pas de réécriture identique).
    last: Option<String>,
}

impl std::fmt::Debug for Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("session::Writer")
    }
}

impl Writer {
    pub fn spawn<S: Seal + Send + 'static>(path: PathBuf, seal: S, debounce: Duration) -> Self {
        let (tx, rx) = mpsc::channel::<Msg>();
        let thread = std::thread::Builder::new()
            .name("nyx-session".into())
            .spawn(move || {
                let mut pending: Option<String> = None;
                loop {
                    let msg = if pending.is_some() {
                        match rx.recv_timeout(debounce) {
                            Ok(m) => Some(m),
                            Err(RecvTimeoutError::Timeout) => None,
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match rx.recv() {
                            Ok(m) => Some(m),
                            Err(_) => break,
                        }
                    };
                    match msg {
                        Some(Msg::Save(json)) => pending = Some(json),
                        Some(Msg::Discard) => {
                            pending = None;
                            remove(&path);
                        }
                        None => {
                            if let Some(json) = pending.take() {
                                match store(&path, &json, &seal) {
                                    Ok(()) => crate::journal::detail(crate::journal::area::SESSION, || {
                                        format!("Session enregistrée ({} octets chiffrés)", json.len())
                                    }),
                                    Err(e) => {
                                        nyx_core::sec_log::emit(
                                            nyx_core::sec_log::Level::Warn,
                                            &format!("session non enregistrée ({e})"),
                                        );
                                        crate::journal::erreur(crate::journal::area::SESSION, format!("Session non enregistrée : {e}"));
                                    }
                                }
                            }
                        }
                    }
                }
                // Fin (fermeture de Nyx) : ce qui attend est écrit maintenant.
                if let Some(json) = pending {
                    let _ = store(&path, &json, &seal);
                }
            })
            .ok();
        Self { tx: thread.as_ref().map(|_| tx), thread, last: None }
    }

    /// Nouveau contenu (JSON de [`encode`]) ; ignoré s'il n'a pas changé.
    pub fn save(&mut self, json: String) {
        if self.last.as_deref() == Some(json.as_str()) {
            return;
        }
        if let Some(tx) = &self.tx {
            if tx.send(Msg::Save(json.clone())).is_ok() {
                self.last = Some(json);
            }
        }
    }

    /// Réglage coupé : la session enregistrée est effacée (après toute
    /// écriture en cours) ; réactivé plus tard, elle sera réécrite.
    pub fn discard(&mut self) {
        self.last = None;
        if let Some(tx) = &self.tx {
            let _ = tx.send(Msg::Discard);
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        drop(self.tx.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Recrée les onglets enregistrés, tous en sommeil (`Tabs::push_asleep`,
/// aucune WebView) ; rend l'identifiant de celui à réveiller et activer.
pub fn restore_into<T>(tabs: &mut Tabs<T>, snap: &Snapshot) -> Option<TabId> {
    let mut active = None;
    for (i, s) in snap.tabs.iter().enumerate() {
        let url = if s.url.is_empty() { nav::NEWTAB_URL } else { s.url.as_str() };
        let id = tabs.push_asleep(url, &s.title, s.zoom);
        if i == snap.active {
            active = Some(id);
        }
    }
    active
}

#[cfg(test)]
mod tests {
    use super::*;
    use vault::keyfile::OsAccountOnly;

    /// « Scellement » de test : inverse les octets (jamais le clair sur disque).
    struct Flip;
    impl Seal for Flip {
        fn seal(&self, plain: &[u8]) -> anyhow::Result<Vec<u8>> {
            Ok(plain.iter().map(|b| !b).collect())
        }
        fn unseal(&self, sealed: &[u8]) -> anyhow::Result<Vec<u8>> {
            Ok(sealed.iter().map(|b| !b).collect())
        }
    }

    struct Refuse;
    impl Seal for Refuse {
        fn seal(&self, _: &[u8]) -> anyhow::Result<Vec<u8>> {
            anyhow::bail!("DPAPI indisponible")
        }
        fn unseal(&self, _: &[u8]) -> anyhow::Result<Vec<u8>> {
            anyhow::bail!("DPAPI indisponible")
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx_session_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join(FILE_NAME)
    }

    #[test]
    fn entries_follow_android_rules() {
        let s = entry("https://a.org/x", "  Titre  ", 1.1).expect("web");
        assert_eq!((s.url.as_str(), s.title.as_str(), s.zoom), ("https://a.org/x", "Titre", 1.1));
        for newtab in ["", "about:blank", nav::NEWTAB_URL, "https://nyx.localhost/"] {
            assert_eq!(entry(newtab, "x", 1.0).map(|s| s.url), Some(String::new()), "{newtab}");
        }
        assert_eq!(entry("https://nyx.localhost/settings#pays", "", 1.0).map(|s| s.url).as_deref(), Some(nav::SETTINGS_URL));
        for refused in [
            "https://nyx.localhost/nyxguard/blocked?k=malware&u=x",
            "https://nyx.localhost/source?tab=3",
            "https://nyx.localhost/console?tab=3",
            "data:text/html,x",
            "blob:https://a.org/1",
            "file:///C:/x.html",
            "javascript:alert(1)",
        ] {
            assert_eq!(entry(refused, "", 1.0), None, "{refused}");
        }
        assert_eq!(entry(&format!("https://a.org/{}", "x".repeat(MAX_URL)), "", 1.0), None);
        let offline = entry("https://nyx.localhost/hors-ligne?c=7&u=https%3A%2F%2Fa.lat%2Fx", "a.lat", 1.0);
        assert_eq!(offline.map(|s| s.url).as_deref(), Some("https://a.lat/x"), "adresse demandée");
        assert_eq!(entry("https://nyx.localhost/hors-ligne?c=7", "", 1.0), None);
        assert_eq!(entry("https://a.org/", &"é".repeat(400), 1.0).map(|s| s.title.chars().count()), Some(MAX_TITLE));
        assert_eq!(entry("https://a.org/", "", f64::NAN).map(|s| s.zoom), Some(1.0));
        assert_eq!(entry("https://a.org/", "", 50.0).map(|s| s.zoom), Some(5.0));
    }

    #[test]
    fn snapshot_skips_private_and_keeps_order() {
        let mut t: Tabs<f64> = Tabs::new();
        let a = t.open(1.0, "https://a.org/");
        let p = t.open_with(2.0, "https://secret.org/", true);
        t.activate(p);
        let g = t.open(1.0, "https://nyx.localhost/nyxguard/blocked?u=x");
        t.activate(g);
        let n = t.open(1.5, nav::NEWTAB_URL);
        let s = t.push_asleep("https://s.org/", "S", 0.8);
        t.get_mut(a).expect("a").title = "A".into();
        let mut closed = ClosedTabs::default();
        closed.push("https://c.org/", "C", false);

        // Actif : page NyxGuard (non enregistrée) → l'onglet qui la précède.
        t.activate(g);
        let snap = snapshot(&t, |z| *z, &closed);
        let urls: Vec<&str> = snap.tabs.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(urls, ["https://a.org/", "", "https://s.org/"]);
        assert_eq!(snap.active, 0);
        assert_eq!(snap.tabs[1].zoom, 1.5);
        assert_eq!(snap.tabs[2].zoom, 0.8, "zoom de l'onglet endormi");
        assert_eq!(snap.closed.len(), 1);
        t.activate(n);
        assert_eq!(snapshot(&t, |z| *z, &closed).active, 1);
        t.activate(s);
        assert_eq!(snapshot(&t, |z| *z, &closed).active, 2);
        let json = encode(&snapshot(&t, |z| *z, &closed));
        assert!(!json.contains("secret"), "jamais d'onglet privé : {json}");
    }

    #[test]
    fn encode_decode_round_trip() {
        let snap = Snapshot {
            tabs: vec![
                Saved { url: "https://a.org/".into(), title: "A".into(), zoom: 1.0 },
                Saved { url: String::new(), title: String::new(), zoom: 1.25 },
            ],
            active: 1,
            closed: vec![Saved { url: "https://c.org/".into(), title: "C".into(), zoom: 1.0 }],
        };
        let json = encode(&snap);
        assert!(json.starts_with(r#"{"v":1,"a":1,"t":[{"u":"https://a.org/","t":"A","z":1.0}"#), "{json}");
        assert_eq!(decode(&json), Some(snap));
        // Actif hors bornes, entrées refusées retirées, actif recalé.
        let odd = r#"{"v":1,"a":9,"t":[{"u":"javascript:x"},{"u":"https://b.org/","t":"B"},{"u":"data:,x"}],"c":[{"u":""},{"u":"https://c.org/"},{"u":"https://c.org/"}]}"#;
        let d = decode(odd).expect("décodé");
        assert_eq!(d.tabs.len(), 1);
        assert_eq!((d.active, d.tabs[0].zoom), (0, 1.0));
        assert_eq!(d.closed.len(), 1, "fermés : vraies pages, sans doublon");
        for bad in ["", "{}", "[]", r#"{"v":2,"t":[{"u":"https://a.org/"}]}"#, r#"{"v":1,"t":[]}"#, r#"{"v":1,"t":[{"u":1}]}"#] {
            assert_eq!(decode(bad), None, "{bad}");
        }
        assert!(decode(r#"{"v":1,"t":[],"c":[{"u":"https://c.org/"}]}"#).is_some_and(|s| s.tabs.is_empty()));
        assert_eq!(encode(&Snapshot::default()), r#"{"v":1,"a":0,"t":[],"c":[]}"#);
    }

    #[test]
    fn closed_tabs_list() {
        let mut c = ClosedTabs::default();
        assert!(c.is_empty());
        assert!(!c.push("https://p.org/", "P", true), "privé : jamais");
        assert!(!c.push(nav::NEWTAB_URL, "", false), "Nouvel onglet : rien à rouvrir");
        assert!(!c.push("https://nyx.localhost/nyxguard/blocked?u=x", "", false));
        for i in 0..12 {
            assert!(c.push(&format!("https://s{i}.org/"), "", false));
        }
        assert_eq!(c.list().len(), CLOSED_MAX);
        assert_eq!(c.list()[0].url, "https://s11.org/");
        assert!(c.push("https://s5.org/", "", false));
        assert_eq!(c.list()[0].url, "https://s5.org/", "remontée en tête");
        assert_eq!(c.list().iter().filter(|s| s.url == "https://s5.org/").count(), 1);
        assert_eq!(c.take(0).map(|s| s.url).as_deref(), Some("https://s5.org/"));
        assert_eq!(c.take(99), None);

        let mut fresh = ClosedTabs::default();
        fresh.push("https://new.org/", "", false);
        fresh.restore(c.list());
        assert_eq!(fresh.list()[0].url, "https://new.org/");
        assert_eq!(fresh.list().len(), CLOSED_MAX);
    }

    #[test]
    fn prefs_and_ops() {
        assert_eq!(Prefs::parse(""), Prefs { restore: true, remote: false });
        assert_eq!(Prefs::parse("restore=0&remote=1"), Prefs { restore: false, remote: true });
        assert_eq!(Prefs::parse("restore=x"), Prefs::default());
        let p = Prefs { restore: false, remote: true };
        assert_eq!(Prefs::parse(&p.to_query()), p);
        assert_eq!(TabsOp::parse("onglets/restore", "on=0"), Some(TabsOp::Restore(false)));
        assert_eq!(TabsOp::parse("onglets/remote", "on=1"), Some(TabsOp::Remote(true)));
        assert_eq!(TabsOp::parse("onglets/remote", "on=2"), None);
        assert_eq!(TabsOp::parse("onglets/autre", "on=1"), None);
        assert_eq!(TabsOp::parse("coffre/remote", "on=1"), None);
        let mut q = Prefs::default();
        TabsOp::Remote(true).apply(&mut q);
        TabsOp::Restore(false).apply(&mut q);
        assert_eq!(q, Prefs { restore: false, remote: true });
        assert!(PREFS_KEY.starts_with("local."), "jamais synchronisé");
        let html = restore_row(Prefs::default()) + &remote_row(Prefs::default());
        assert!(html.contains("Rouvrir les onglets au démarrage"));
        assert!(html.contains(r#"data-toggle="nyx://onglets/restore?on=" checked>"#), "{html}");
        assert!(html.contains(r#"data-toggle="nyx://onglets/remote?on=">"#), "coupé par défaut");
        assert_eq!(path(Some(r"C:\Users\x\AppData\Local\")), Some(PathBuf::from(r"C:\Users\x\AppData\Local\Nyx\session.dat")));
        assert_eq!(path(Some(" ")), None);
    }

    #[test]
    fn file_is_sealed_and_atomic() {
        let p = tmp("file");
        let json = encode(&Snapshot {
            tabs: vec![Saved { url: "https://secret.example/".into(), title: "S".into(), zoom: 1.0 }],
            ..Snapshot::default()
        });
        store(&p, &json, &Flip).expect("écrit");
        let raw = std::fs::read(&p).expect("lu");
        assert!(raw.starts_with(MAGIC));
        assert!(!String::from_utf8_lossy(&raw).contains("secret"), "jamais en clair");
        assert!(!tmp_path(&p).exists(), "pas de reste temporaire");
        assert_eq!(read(&p, &Flip).map(|s| s.tabs.len()), Some(1));
        assert_eq!(read(&p, &OsAccountOnly), None, "autre clé : illisible");
        // Scellement impossible : rien n'est écrit, l'ancien fichier reste.
        assert!(store(&p, "{}", &Refuse).is_err());
        assert_eq!(read(&p, &Flip).map(|s| s.tabs.len()), Some(1));
        std::fs::write(&p, b"autre chose").expect("écrit");
        assert_eq!(read(&p, &Flip), None, "fichier étranger");
        remove(&p);
        assert!(!p.exists());
        assert_eq!(read(&p, &Flip), None);
        let _ = std::fs::remove_dir_all(p.parent().expect("dossier"));
    }

    #[test]
    fn writer_debounces_and_flushes_on_drop() {
        let p = tmp("writer");
        let snap = |u: &str| {
            encode(&Snapshot { tabs: vec![Saved { url: u.into(), title: String::new(), zoom: 1.0 }], ..Snapshot::default() })
        };
        {
            let mut w = Writer::spawn(p.clone(), Flip, Duration::from_secs(60));
            w.save(snap("https://a.org/"));
            w.save(snap("https://b.org/"));
            std::thread::sleep(Duration::from_millis(50));
            assert!(!p.exists(), "regroupé : rien d'écrit avant le délai");
        }
        assert_eq!(read(&p, &Flip).map(|s| s.tabs[0].url.clone()).as_deref(), Some("https://b.org/"), "dernier contenu écrit à la fermeture");

        let mut w = Writer::spawn(p.clone(), Flip, Duration::from_millis(30));
        w.save(snap("https://c.org/"));
        let mut ok = false;
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(20));
            if read(&p, &Flip).is_some_and(|s| s.tabs[0].url == "https://c.org/") {
                ok = true;
                break;
            }
        }
        assert!(ok, "écrit après le délai");
        w.discard();
        drop(w);
        assert!(!p.exists(), "réglage coupé : session effacée");
        let _ = std::fs::remove_dir_all(p.parent().expect("dossier"));
    }

    #[test]
    fn restore_creates_sleeping_tabs() {
        let snap = Snapshot {
            tabs: vec![
                Saved { url: "https://a.org/".into(), title: "A".into(), zoom: 1.0 },
                Saved { url: String::new(), title: String::new(), zoom: 1.0 },
            ],
            active: 1,
            closed: Vec::new(),
        };
        let mut t: Tabs<()> = Tabs::new();
        let active = restore_into(&mut t, &snap).expect("actif");
        assert_eq!(t.len(), 2);
        assert_eq!(t.iter().count(), 0, "aucune WebView avant le réveil");
        assert_eq!(t.asleep(active).map(|a| a.url.as_str()), Some(nav::NEWTAB_URL));
    }
}
