//! Appareils liés côté Android — helpers Rust **purs** (testés sur l'hôte),
//! appelés par `jni_exports::sync` (`io.nyx.browser.NyxSync`). Toute la
//! logique de synchronisation vit dans `nyx-sync` ; ici on ne fait
//! qu'orchestrer pour Kotlin :
//!
//! * **appairage** ([`Pairing`]) sur un thread Rust :
//!   - QR (`pairBegin`) : `pairing::accept`, sans code à comparer ; rend
//!     directement le résultat (associé, erreur, ou ordinateur injoignable) ;
//!   - saisie du code (`pairBeginCode`) : `pairing::accept_manual` ; rend la
//!     main dès que le code de vérification est connu (après le handshake,
//!     au même moment que le PC) ; l'utilisateur répond, `pairConfirm(oui/
//!     non)` débloque le thread (canal) et attend le résultat.
//!
//!   Kotlin appelle tout depuis un fil d'arrière-plan ;
//! * **synchronisation** ([`sync_now`]) : découverte mDNS + session avec
//!   chaque appareil trouvé, sur une connexion au coffre dédiée (le
//!   `Vault` de la session n'est pas `Sync` et ne doit pas rester verrouillé
//!   pendant le réseau), ouverte avec la clé gardée en mémoire ;
//! * liste / renommage / révocation sur le coffre de la session.
//!
//! [`SYNC_LOCK`] sérialise les opérations qui ouvrent une seconde
//! connexion : un changement de mot de passe principal (rechiffrement)
//! attend qu'aucune ne soit en cours.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use nyx_sync::{pairing, Profile, SyncEngine, SyncError};
use serde::{Deserialize, Serialize};
use serde_json::json;
use vault::{Key, Vault};

/// Délai d'E/S pendant l'appairage (un PC d'une version précédente fait
/// encore comparer un code à son utilisateur avant de répondre).
pub const PAIR_IO_TIMEOUT: Duration = Duration::from_secs(120);
/// Attente de la réponse de l'utilisateur : la durée de l'offre (2 min).
pub const CONFIRM_TIMEOUT: Duration = pairing::PAIR_TTL;
/// Recherche mDNS du PC qui attend un téléphone (saisie du code) ; avec la
/// connexion TCP, l'échec « injoignable » tombe en ~8 s au plus tôt.
pub const BROWSE_PAIR: Duration = Duration::from_secs(6);
/// Message quand personne n'a répondu à la question du code à temps.
pub const PAIR_TIMEOUT_MESSAGE: &str = "Délai de 2 minutes dépassé : l'association a été annulée. Recommencez depuis l'ordinateur.";
/// Recherche mDNS d'une synchronisation.
pub const BROWSE: Duration = Duration::from_secs(3);
/// Dernière synchronisation (réglage local, même clé que Windows).
pub const LAST_SYNC_KEY: &str = "local.sync.last";

/// Une seule opération à connexion dédiée à la fois (appairage, synchro,
/// rechiffrement).
pub static SYNC_LOCK: Mutex<()> = Mutex::new(());

pub const BUSY: &str = "Synchronisation en cours, réessayez dans un instant";

/// Verrou de synchronisation, sans attendre (`None` = occupé).
pub fn try_sync_lock() -> Option<MutexGuard<'static, ()>> {
    match SYNC_LOCK.try_lock() {
        Ok(g) => Some(g),
        Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

fn now_ms() -> u64 {
    nyx_sync::hlc::now_millis()
}

// ── Appairage ───────────────────────────────────────────────────────────

/// Échec d'un appairage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairFail {
    /// Message affichable tel quel.
    Error(String),
    /// Ordinateur introuvable ou injoignable : Kotlin remplace l'attente par
    /// les explications (même Wi-Fi, réseau « Privé », pare-feu, VPN…) et
    /// « Réessayer ».
    Unreachable(String),
}

impl PairFail {
    fn from_sync(e: &anyhow::Error) -> Self {
        let message = nyx_sync::user_message(e);
        match e.downcast_ref::<SyncError>() {
            Some(SyncError::Unreachable) => Self::Unreachable(message),
            _ => Self::Error(message),
        }
    }
}

impl From<String> for PairFail {
    fn from(message: String) -> Self {
        Self::Error(message)
    }
}

/// État d'un appairage, tel que renvoyé à Kotlin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairState {
    /// Recherche / connexion / handshake en cours.
    Connecting,
    /// Saisie du code : handshake fait, afficher le code de vérification
    /// `code` (« Le code de l'ordinateur est-il … ? »), attendre la réponse.
    Confirm { code: String },
    /// Réponse transmise, fin du protocole en cours.
    Finishing,
    /// Terminé : nom du PC rejoint, ou échec.
    Done(Result<String, PairFail>),
}

impl PairState {
    /// JSON pour Kotlin : `{"state":"confirm","code":…}`,
    /// `{"state":"done","pc":…}`, `{"state":"error","message":…}`,
    /// `{"state":"unreachable","message":…}`, ou `{"state":"pending"}`
    /// (encore en cours à l'expiration de l'attente).
    pub fn to_json(&self) -> String {
        match self {
            Self::Connecting | Self::Finishing => json!({ "state": "pending" }),
            Self::Confirm { code } => json!({ "state": "confirm", "code": code }),
            Self::Done(Ok(pc)) => json!({ "state": "done", "pc": pc }),
            Self::Done(Err(PairFail::Error(message))) => json!({ "state": "error", "message": message }),
            Self::Done(Err(PairFail::Unreachable(message))) => json!({ "state": "unreachable", "message": message }),
        }
        .to_string()
    }
}

/// Appairage en cours : état partagé avec le thread qui exécute le
/// protocole, réponse de l'utilisateur par canal.
pub struct Pairing {
    state: Mutex<PairState>,
    changed: Condvar,
    answer: Mutex<Option<Sender<bool>>>,
    /// Personne n'a répondu à la question du code à temps.
    timed_out: AtomicBool,
}

impl Pairing {
    /// Lance `run` sur un thread. `run` reçoit la fonction de confirmation
    /// à passer au protocole : elle publie le code de vérification, puis
    /// attend [`Pairing::answer`] (au plus `confirm_timeout`, refus sinon).
    pub fn start<R>(run: R, confirm_timeout: Duration) -> Arc<Self>
    where
        R: FnOnce(&dyn Fn(&str) -> bool) -> Result<String, PairFail> + Send + 'static,
    {
        let (tx, rx) = mpsc::channel::<bool>();
        let me = Arc::new(Self {
            state: Mutex::new(PairState::Connecting),
            changed: Condvar::new(),
            answer: Mutex::new(Some(tx)),
            timed_out: AtomicBool::new(false),
        });
        let worker = me.clone();
        let spawned = std::thread::Builder::new().name("nyx-pair".into()).spawn(move || {
            let confirm = |code: &str| worker.await_answer(&rx, code, confirm_timeout);
            let mut result = run(&confirm);
            if result.is_err() && worker.timed_out.load(Ordering::SeqCst) {
                result = Err(PairFail::Error(PAIR_TIMEOUT_MESSAGE.into()));
            }
            worker.set(PairState::Done(result));
        });
        if spawned.is_err() {
            me.set(PairState::Done(Err(PairFail::Error("Impossible de démarrer l'appairage".into()))));
        }
        me
    }

    fn lock(&self) -> MutexGuard<'_, PairState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn set(&self, s: PairState) {
        *self.lock() = s;
        self.changed.notify_all();
    }

    pub fn state(&self) -> PairState {
        self.lock().clone()
    }

    fn await_answer(&self, rx: &Receiver<bool>, code: &str, timeout: Duration) -> bool {
        self.set(PairState::Confirm { code: code.to_string() });
        // Délai dépassé ou appairage abandonné : refus.
        let yes = match rx.recv_timeout(timeout) {
            Ok(yes) => yes,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.timed_out.store(true, Ordering::SeqCst);
                false
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => false,
        };
        self.set(PairState::Finishing);
        yes
    }

    /// Attend (au plus `timeout`) que l'état satisfasse `done`.
    fn wait_until(&self, timeout: Duration, done: impl Fn(&PairState) -> bool) -> PairState {
        let deadline = Instant::now() + timeout;
        let mut g = self.lock();
        while !done(&g) {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else { break };
            g = self.changed.wait_timeout(g, left).map(|(g, _)| g).unwrap_or_else(|p| p.into_inner().0);
        }
        g.clone()
    }

    /// Étape 1 : attend le code (ou l'échec).
    pub fn wait_code(&self, timeout: Duration) -> PairState {
        self.wait_until(timeout, |s| matches!(s, PairState::Confirm { .. } | PairState::Done(_)))
    }

    /// Étape 2 : transmet la réponse puis attend la fin.
    pub fn answer(&self, yes: bool, timeout: Duration) -> PairState {
        if let Some(tx) = self.answer.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = tx.send(yes);
        }
        self.wait_until(timeout, |s| matches!(s, PairState::Done(_)))
    }

    /// Abandon (écran quitté) : refus si le code est affiché ; sinon le
    /// protocole échouera de lui-même (délais).
    pub fn cancel(&self) {
        if let Some(tx) = self.answer.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = tx.send(false);
        }
    }
}

fn device_name(name: &str) -> &str {
    if name.trim().is_empty() { "Téléphone" } else { name }
}

/// QR : exécute `pairing::accept` sur une connexion dédiée au coffre. Aucun
/// code à comparer.
pub fn accept_offer(db: &Path, key: &Key, offer: &str, name: &str) -> Result<String, PairFail> {
    let _busy = SYNC_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let vault = Vault::open_with(db, key).map_err(|e| format!("Coffre inaccessible : {e:#}"))?;
    let mut engine = SyncEngine::open(&vault).map_err(|e| PairFail::from_sync(&e))?;
    engine.set_io_timeout(PAIR_IO_TIMEOUT);
    pairing::accept(offer.trim(), &engine, device_name(name)).map(|pc| pc.name).map_err(|e| PairFail::from_sync(&e))
}

/// Où joindre le PC pour la saisie du code : l'adresse tapée (`ip[:port]`),
/// sinon son annonce mDNS `_nyx-pair._tcp` (le verrou multicast Wi-Fi est
/// pris côté Kotlin). Rien trouvé : [`PairFail::Unreachable`].
fn manual_addrs(address: &str, browse: Duration) -> Result<Vec<SocketAddr>, PairFail> {
    if !address.trim().is_empty() {
        let a = pairing::parse_manual_addr(address).map_err(|e| PairFail::from_sync(&e.into()))?;
        return Ok(vec![a]);
    }
    let found = nyx_sync::discovery::browse_pairing(browse).unwrap_or_default();
    if found.is_empty() {
        return Err(PairFail::Unreachable(
            "Aucun ordinateur Nyx en attente d'un téléphone sur ce réseau".into(),
        ));
    }
    Ok(found)
}

/// Saisie du code : exécute `pairing::accept_manual` sur une connexion
/// dédiée au coffre. `confirm(code_de_vérification)` pose la question.
pub fn accept_code(
    db: &Path,
    key: &Key,
    code: &str,
    address: &str,
    name: &str,
    browse: Duration,
    confirm: &dyn Fn(&str) -> bool,
) -> Result<String, PairFail> {
    // Code mal tapé : dit tout de suite, sans réseau.
    if pairing::normalize_code(code).is_none() {
        return Err(PairFail::from_sync(&SyncError::OfferInvalid("code").into()));
    }
    let _busy = SYNC_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let addrs = manual_addrs(address, browse)?;
    let vault = Vault::open_with(db, key).map_err(|e| format!("Coffre inaccessible : {e:#}"))?;
    let mut engine = SyncEngine::open(&vault).map_err(|e| PairFail::from_sync(&e))?;
    engine.set_io_timeout(PAIR_IO_TIMEOUT);
    pairing::accept_manual(code, &addrs, &engine, device_name(name), confirm)
        .map(|pc| pc.name)
        .map_err(|e| PairFail::from_sync(&e))
}

// ── Synchronisation ─────────────────────────────────────────────────────

/// Dernière synchronisation (persistée, affichée).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastSync {
    pub at_ms: u64,
    pub ok: bool,
    pub message: String,
    #[serde(default)]
    pub changed: bool,
    /// Lignes du journal de diagnostic (identifiants courts, comptes ;
    /// jamais un nom d'appareil). Jamais persistées (cf. [`sync_now`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub journal: Vec<String>,
}

impl LastSync {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Autres appareils actifs du profil (lecture seule).
fn peers(vault: &Vault) -> usize {
    match Profile::load(vault) {
        Ok(Some(p)) => p.active().filter(|d| d.device_id != vault.device_id()).count(),
        _ => 0,
    }
}

/// « Synchroniser maintenant » : connexion dédiée, découverte, session avec
/// chaque appareil trouvé. Sans appareil lié : rien n'est créé ni envoyé.
/// `browse` = durée de la recherche mDNS.
pub fn sync_now(db: &Path, key: &Key, browse: Duration) -> LastSync {
    let Some(_busy) = try_sync_lock() else {
        return LastSync { at_ms: now_ms(), ok: false, message: BUSY.into(), changed: false, journal: Vec::new() };
    };
    let vault = match Vault::open_with(db, key) {
        Ok(v) => v,
        Err(e) => return LastSync { at_ms: now_ms(), ok: false, message: format!("Coffre inaccessible : {e:#}"), changed: false, journal: Vec::new() },
    };
    if peers(&vault) == 0 {
        return LastSync { at_ms: now_ms(), ok: false, message: "Aucun appareil lié".into(), changed: false, journal: Vec::new() };
    }
    let result = SyncEngine::open(&vault).and_then(|e| nyx_sync::discovery::sync_all(&e, browse));
    let last = match result {
        Ok(s) => LastSync {
            at_ms: now_ms(),
            ok: s.ok(),
            message: s.message(),
            changed: s.changed(),
            journal: s.journal_lines(),
        },
        Err(e) => LastSync {
            at_ms: now_ms(),
            ok: false,
            message: format!("Découverte réseau impossible : {}", nyx_sync::user_message(&e)),
            changed: false,
            journal: Vec::new(),
        },
    };
    let saved = LastSync { journal: Vec::new(), ..last.clone() };
    let _ = vault.set_setting(LAST_SYNC_KEY, &saved.to_json());
    last
}

// ── Liste, nom, révocation (coffre de la session) ───────────────────────

/// `[{id, name, addedAt, revoked, me}]` ; sans profil : cet appareil seul
/// (nom vide = « Ce téléphone » côté Kotlin). Lecture seule.
pub fn devices_json(vault: &Vault) -> String {
    let me = vault.device_id();
    let devices = match Profile::load(vault) {
        Ok(Some(p)) => p.devices,
        _ => Vec::new(),
    };
    let mut rows: Vec<serde_json::Value> = devices
        .iter()
        .map(|d| {
            json!({ "id": d.device_id, "name": d.name, "addedAt": d.added_at, "revoked": d.revoked, "me": d.device_id == me })
        })
        .collect();
    if !devices.iter().any(|d| d.device_id == me) {
        rows.insert(0, json!({ "id": me, "name": "", "addedAt": 0, "revoked": false, "me": true }));
    }
    serde_json::Value::Array(rows).to_string()
}

pub fn set_device_name(vault: &Vault, name: &str) -> Result<(), String> {
    let Some(_busy) = try_sync_lock() else { return Err(BUSY.into()) };
    if name.trim().is_empty() {
        return Err("Nom vide".into());
    }
    let engine = SyncEngine::open(vault).map_err(|e| nyx_sync::user_message(&e))?;
    engine.set_device_name(name).map_err(|e| nyx_sync::user_message(&e))
}

pub fn revoke(vault: &Vault, device_id: &str) -> Result<(), String> {
    let Some(_busy) = try_sync_lock() else { return Err(BUSY.into()) };
    let engine = SyncEngine::open(vault).map_err(|e| nyx_sync::user_message(&e))?;
    engine.revoke(device_id).map_err(|e| nyx_sync::user_message(&e))
}

/// Dernière synchronisation persistée (`""` si aucune).
pub fn last_sync_json(vault: &Vault) -> String {
    vault.setting(LAST_SYNC_KEY).ok().flatten().unwrap_or_default()
}

/// Appairage en cours (au plus un).
pub static PAIRING: Mutex<Option<Arc<Pairing>>> = Mutex::new(None);

pub fn current_pairing() -> Option<Arc<Pairing>> {
    PAIRING.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn install<R>(run: R) -> Arc<Pairing>
where
    R: FnOnce(&dyn Fn(&str) -> bool) -> Result<String, PairFail> + Send + 'static,
{
    let mut slot = PAIRING.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(old) = slot.take() {
        old.cancel();
    }
    let p = Pairing::start(run, CONFIRM_TIMEOUT);
    *slot = Some(p.clone());
    p
}

/// QR scanné : démarre un appairage avec le coffre `db` (clé `key`, copie
/// en mémoire du thread). Remplace un appairage précédent (annulé).
pub fn begin_pairing(db: PathBuf, key: Key, offer: String, name: String) -> Arc<Pairing> {
    install(move |_| accept_offer(&db, &key, &offer, &name))
}

/// Code saisi (et adresse facultative) : idem par la voie sans caméra.
pub fn begin_pairing_code(db: PathBuf, key: Key, code: String, address: String, name: String) -> Arc<Pairing> {
    install(move |confirm| accept_code(&db, &key, &code, &address, &name, BROWSE_PAIR, confirm))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr, TcpListener};

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("nyx_ffi_sync_{}_{name}.db", std::process::id()));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", p.display()));
        }
        p
    }

    /// Les tests réels partagent `PAIRING` et `SYNC_LOCK` (globaux).
    static SERIAL: Mutex<()> = Mutex::new(());

    fn err(m: &str) -> PairState {
        PairState::Done(Err(PairFail::Error(m.into())))
    }

    #[test]
    fn machine_a_etats_confirmee() {
        // Protocole simulé : publie le code, rend le nom du PC si accepté.
        let p = Pairing::start(
            |confirm| if confirm("123456") { Ok("PC".into()) } else { Err(PairFail::Error("Appairage annulé".into())) },
            Duration::from_secs(5),
        );
        let s = p.wait_code(Duration::from_secs(5));
        assert_eq!(s, PairState::Confirm { code: "123456".into() });
        assert_eq!(s.to_json(), r#"{"code":"123456","state":"confirm"}"#);
        let done = p.answer(true, Duration::from_secs(5));
        assert_eq!(done, PairState::Done(Ok("PC".into())));
        assert_eq!(done.to_json(), r#"{"pc":"PC","state":"done"}"#);
        // Seconde réponse : sans effet.
        assert_eq!(p.answer(false, Duration::from_millis(10)), PairState::Done(Ok("PC".into())));
    }

    #[test]
    fn machine_a_etats_refus_annulation_delai_echec() {
        let run = |confirm: &dyn Fn(&str) -> bool| {
            if confirm("000111") {
                Ok("PC".to_string())
            } else {
                Err(PairFail::Error("Appairage annulé".to_string()))
            }
        };
        let p = Pairing::start(run, Duration::from_secs(5));
        p.wait_code(Duration::from_secs(5));
        assert_eq!(p.answer(false, Duration::from_secs(5)), err("Appairage annulé"));

        let p = Pairing::start(run, Duration::from_secs(5));
        p.wait_code(Duration::from_secs(5));
        p.cancel();
        let s = p.wait_until(Duration::from_secs(5), |s| matches!(s, PairState::Done(_)));
        assert_eq!(s, err("Appairage annulé"));

        // Personne ne répond : refus après le délai, message explicite.
        let p = Pairing::start(run, Duration::from_millis(50));
        let s = p.answer_after_timeout();
        assert_eq!(s, err(PAIR_TIMEOUT_MESSAGE));
        assert!(PAIR_TIMEOUT_MESSAGE.contains("2 minutes"));

        // Échec avant le code (offre illisible…) : l'étape 1 rend l'erreur.
        let p = Pairing::start(|_| Err(PairFail::Error("Code illisible".into())), Duration::from_secs(5));
        let s = p.wait_code(Duration::from_secs(5));
        assert_eq!(s.to_json(), r#"{"message":"Code illisible","state":"error"}"#);

        // Injoignable : état distinct (écran d'aide + « Réessayer »).
        let p = Pairing::start(|_| Err(PairFail::Unreachable("loin".into())), Duration::from_secs(5));
        assert_eq!(p.wait_code(Duration::from_secs(5)).to_json(), r#"{"message":"loin","state":"unreachable"}"#);

        // Attente trop courte : « pending ».
        let p = Pairing::start(
            |_| {
                std::thread::sleep(Duration::from_millis(300));
                Err(PairFail::Error("x".into()))
            },
            Duration::from_secs(5),
        );
        assert_eq!(p.wait_code(Duration::from_millis(10)).to_json(), r#"{"state":"pending"}"#);
    }

    impl Pairing {
        /// Test : attend la fin sans répondre.
        fn answer_after_timeout(&self) -> PairState {
            self.wait_until(Duration::from_secs(5), |s| matches!(s, PairState::Done(_)))
        }
    }

    #[test]
    fn appairage_reel_avec_un_pc_puis_liste_et_synchro() {
        let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let (pc_db, phone_db) = (tmp("pc"), tmp("phone"));
        let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let listener = TcpListener::bind((lo, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (offer_tx, offer_rx) = mpsc::channel();
        let pc_path = pc_db.clone();
        let host = std::thread::spawn(move || {
            let v = Vault::open(&pc_path, "pc").unwrap();
            let e = SyncEngine::open(&v).unwrap();
            e.set_device_name("Bureau").unwrap();
            let mut offer = pairing::Offer::new(&e, vec![lo], port).unwrap();
            offer_tx.send(offer.encode()).unwrap();
            pairing::host(&e, &listener, &mut offer, |_| panic!("QR : rien à confirmer")).map(|d| d.name)
        });
        let offer = offer_rx.recv().unwrap();

        // Le téléphone : coffre de session + appairage sur connexion dédiée.
        let phone = Vault::open(&phone_db, "tel").unwrap();
        let before: serde_json::Value = serde_json::from_str(&devices_json(&phone)).unwrap();
        assert_eq!(before.as_array().unwrap().len(), 1);
        assert_eq!(before[0]["me"], true);
        assert!(Profile::load(&phone).unwrap().is_none(), "lecture seule : rien créé");
        // Code illisible : l'étape 1 rend un message clair.
        let bad = begin_pairing(phone_db.clone(), Key::passphrase("tel"), "nyxpair:v1:%%%".into(), "x".into());
        let s = bad.wait_code(Duration::from_secs(5));
        assert!(matches!(&s, PairState::Done(Err(PairFail::Error(m))) if m.contains("illisible")), "{s:?}");
        assert_eq!(sync_now(&phone_db, &Key::passphrase("tel"), Duration::from_millis(10)).message, "Aucun appareil lié");

        // QR : aucun code à comparer, « associé » directement.
        let p = begin_pairing(phone_db.clone(), Key::passphrase("tel"), format!("  {offer}\n"), "Pixel".into());
        let s = p.wait_code(Duration::from_secs(20));
        assert_eq!(s, PairState::Done(Ok("Bureau".into())));
        assert_eq!(s.to_json(), r#"{"pc":"Bureau","state":"done"}"#);
        assert_eq!(host.join().unwrap().unwrap(), "Pixel");

        let after: serde_json::Value = serde_json::from_str(&devices_json(&phone)).unwrap();
        let names: Vec<&str> = after.as_array().unwrap().iter().map(|d| d["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"Bureau") && names.contains(&"Pixel"), "{names:?}");
        set_device_name(&phone, "Mon Pixel").unwrap();
        assert!(devices_json(&phone).contains("Mon Pixel"));
        assert!(set_device_name(&phone, "  ").is_err());
        let pc_id = after.as_array().unwrap().iter().find(|d| d["me"] == false).unwrap()["id"].as_str().unwrap().to_string();
        assert!(last_sync_json(&phone).is_empty());
        revoke(&phone, &pc_id).unwrap();
        let v: serde_json::Value = serde_json::from_str(&devices_json(&phone)).unwrap();
        assert!(v.as_array().unwrap().iter().any(|d| d["id"] == pc_id.as_str() && d["revoked"] == true));
        assert!(revoke(&phone, "inconnu").is_err());
        let me = v.as_array().unwrap().iter().find(|d| d["me"] == true).unwrap()["id"].as_str().unwrap().to_string();
        assert!(revoke(&phone, &me).is_err(), "jamais soi-même");
        drop(phone);
        for db in [pc_db, phone_db] {
            for ext in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{ext}", db.display()));
            }
        }
    }

    #[test]
    fn appairage_par_saisie_du_code_avec_adresse() {
        let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let (pc_db, phone_db) = (tmp("man_pc"), tmp("man_phone"));
        let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let listener = TcpListener::bind((lo, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (code_tx, code_rx) = mpsc::channel();
        let (sas_tx, sas_rx) = mpsc::channel();
        let pc_path = pc_db.clone();
        let host = std::thread::spawn(move || {
            let v = Vault::open(&pc_path, "pc").unwrap();
            let e = SyncEngine::open(&v).unwrap();
            e.set_device_name("Bureau").unwrap();
            let mut offer = pairing::Offer::new(&e, vec![lo], port).unwrap();
            code_tx.send(offer.manual_code().to_string()).unwrap();
            pairing::host(&e, &listener, &mut offer, |s| {
                if let pairing::HostStep::Verify { sas, .. } = s {
                    let _ = sas_tx.send(sas.to_string());
                }
            })
            .map(|d| d.name)
        });
        let code = code_rx.recv().unwrap();
        let key = || Key::passphrase("tel");
        drop(Vault::open(&phone_db, "tel").unwrap());

        // Code mal tapé : refusé tout de suite. Adresse illisible : idem.
        let s = begin_pairing_code(phone_db.clone(), key(), "12 34".into(), String::new(), "x".into())
            .wait_code(Duration::from_secs(5));
        assert!(matches!(&s, PairState::Done(Err(PairFail::Error(m))) if m.contains("6 chiffres")), "{s:?}");
        let s = begin_pairing_code(phone_db.clone(), key(), code.clone(), "pc.local".into(), "x".into())
            .wait_code(Duration::from_secs(5));
        assert!(matches!(&s, PairState::Done(Err(PairFail::Error(m))) if m.contains("Adresse")), "{s:?}");
        // Port fermé : injoignable (écran d'aide).
        let closed = TcpListener::bind((lo, 0)).unwrap().local_addr().unwrap();
        let s = begin_pairing_code(phone_db.clone(), key(), code.clone(), closed.to_string(), "x".into())
            .wait_code(Duration::from_secs(20));
        assert!(matches!(&s, PairState::Done(Err(PairFail::Unreachable(_)))), "{s:?}");

        let p = begin_pairing_code(phone_db.clone(), key(), code, format!("127.0.0.1:{port}"), "Pixel".into());
        let s = p.wait_code(Duration::from_secs(20));
        let PairState::Confirm { code: phone_sas } = s else { panic!("{s:?}") };
        assert_eq!(phone_sas, sas_rx.recv_timeout(Duration::from_secs(5)).unwrap(), "même code, même moment");
        assert!(try_sync_lock().is_none(), "rechiffrement bloqué pendant l'appairage");
        assert_eq!(p.answer(true, Duration::from_secs(20)), PairState::Done(Ok("Bureau".into())));
        assert_eq!(host.join().unwrap().unwrap(), "Pixel");
        let phone = Vault::open(&phone_db, "tel").unwrap();
        assert!(devices_json(&phone).contains("Bureau"));
        drop(phone);
        for db in [pc_db, phone_db] {
            for ext in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{ext}", db.display()));
            }
        }
    }
}
