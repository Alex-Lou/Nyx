//! Appairage d'un téléphone (invité) au profil d'un PC (hôte). Deux voies,
//! servies par la même écoute TCP pendant la même offre (≤ 2 min) :
//!
//! **1. QR (caméra)** — aucune comparaison de code.
//!
//! ```text
//! offre = "nyxpair:v1:" base64url( v=1 | jeton[16] | clé_hôte[32]
//!                                  | expire_à u64 | port u16 | n | adresses… )
//! ```
//!
//! Noise `XXpsk3_25519_ChaChaPoly_BLAKE2s`, PSK = SHA-256(domaine ‖ jeton),
//! prologue = octets exacts de l'offre. Le jeton (128 bits, CSPRNG) ne
//! circule que par la caméra, canal hors bande authentifié : sans le QR,
//! un attaquant réseau échoue au message 1 (prologue) ou 3 (PSK) ; même
//! avec le QR, il ne peut pas se faire passer pour le PC (l'invité exige,
//! avant de révéler sa propre clé, que la clé statique reçue au message 2
//! soit celle du QR). Handshake réussi = appairage authentifié des deux
//! côtés : « Associé ✓ » aussitôt, sans code à comparer.
//!
//! **2. Saisie (sans caméra)** — le PC affiche un code à 6 chiffres. Trop
//! court pour servir de clé : utilisé comme PSK, il se casserait hors
//! ligne (un attaquant qui joue le PC reçoit le message 3, lié au PSK, et
//! essaie le million de codes chez lui). Ici il n'entre dans AUCUNE
//! dérivation de clé :
//!
//! * Noise `XX` sans PSK (clés éphémères neuves, rien de devinable) ;
//! * code de vérification (SAS) à engagement : le PC s'engage sur un aléa
//!   `nₕ` (`Commit` = SHA-256(domaine ‖ hash ‖ nₕ)) AVANT de connaître
//!   l'aléa `nᵢ` du téléphone, puis le révèle ; SAS = 6 chiffres de
//!   SHA-256(domaine ‖ hash ‖ nₕ ‖ nᵢ), affiché au même moment des deux
//!   côtés. Un intercepteur ne peut plus « moudre » ses clés pour faire
//!   coïncider les deux codes : 1 chance sur 10⁶ par tentative ;
//! * l'utilisateur confirme sur le téléphone (« Oui, c'est le même ») ;
//!   SEULEMENT ALORS le téléphone envoie le code saisi, dans le canal
//!   chiffré ; le PC le compare (temps constant) et valide. Le code ne fait
//!   que désigner le bon téléphone auprès du PC : un intrus sur le réseau
//!   doit le deviner en ligne (5 essais max. : 5 × 10⁻⁶), et un
//!   intercepteur ne le reçoit jamais (le vrai téléphone a refusé son SAS).
//!
//! Le premier message distingue les voies : la trame ASCII
//! [`MANUAL_HELLO`] (18 octets) pour la saisie ; sinon c'est le message 1
//! XXpsk3 du QR (48 octets), comme pour les téléphones déjà en service.
//!
//! Offre à usage unique (consommée au premier appairage abouti ou après un
//! refus de SAS), expiration 2 min (≤ 5 min acceptées), invalidée après
//! [`MAX_ATTEMPTS`] tentatives ratées.

use anyhow::{bail, Result};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::profile::{Device, Profile};
use crate::wire::{self, confirmation_code, hs_read, hs_read_frame, hs_write, noise, read_frame, write_frame, Channel};
use crate::{hlc, SyncEngine, SyncError};

pub const PREFIX: &str = "nyxpair:v1:";
/// Durée de vie maximale d'une offre (acceptée au décodage d'un QR).
pub const MAX_TTL: Duration = Duration::from_secs(5 * 60);
/// Durée de vie d'une offre affichée par [`Offer::new`] : 2 minutes.
pub const PAIR_TTL: Duration = Duration::from_secs(2 * 60);
/// Tentatives ratées tolérées avant invalidation de l'offre.
pub const MAX_ATTEMPTS: u32 = 5;
/// Longueur du jeton du QR (128 bits).
pub const TOKEN_LEN: usize = 16;
/// Chiffres du code à saisir (appairage sans caméra).
pub const MANUAL_CODE_LEN: usize = 6;
/// Budget de connexion TCP de l'invité, toutes adresses confondues : au-delà,
/// [`SyncError::Unreachable`] (l'UI explique pare-feu / Wi-Fi / réseau).
pub const CONNECT_BUDGET: Duration = Duration::from_secs(8);
/// Délai max. par adresse (il en reste pour les suivantes).
const CONNECT_PER_ADDR: Duration = Duration::from_secs(4);
/// Premier message + handshake côté PC : borné court, pour qu'une connexion
/// muette ne bloque pas l'offre (le vrai téléphone attend derrière).
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Première trame de l'appairage par saisie (en clair, ne contient rien).
pub const MANUAL_HELLO: &[u8] = b"nyx-pair/manuel/v1";
const MAX_ADDRS: usize = 8;
const VERSION: u8 = 1;
const PARAMS: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
const MANUAL_PARAMS: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const MANUAL_PROLOGUE: &[u8] = b"nyx-pair-manuel/v1\0";

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).map_err(|e| anyhow::anyhow!("CSPRNG indisponible : {e}"))?;
    Ok(b)
}

/// Contenu décodé d'une offre (ce que porte le QR).
#[derive(Clone, PartialEq, Eq)]
pub struct OfferInfo {
    token: [u8; TOKEN_LEN],
    /// Clé statique Noise du PC.
    pub host_key: [u8; 32],
    /// Adresses LAN du PC.
    pub addrs: Vec<IpAddr>,
    pub port: u16,
    /// Expiration (secondes Unix).
    pub expires_at: u64,
}

impl fmt::Debug for OfferInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OfferInfo")
            .field("token", &"<masqué>")
            .field("addrs", &self.addrs)
            .field("port", &self.port)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

impl OfferInfo {
    fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(60 + 17 * self.addrs.len());
        b.push(VERSION);
        b.extend_from_slice(&self.token);
        b.extend_from_slice(&self.host_key);
        b.extend_from_slice(&self.expires_at.to_be_bytes());
        b.extend_from_slice(&self.port.to_be_bytes());
        b.push(self.addrs.len() as u8);
        for a in &self.addrs {
            match a {
                IpAddr::V4(v4) => {
                    b.push(4);
                    b.extend_from_slice(&v4.octets());
                }
                IpAddr::V6(v6) => {
                    b.push(6);
                    b.extend_from_slice(&v6.octets());
                }
            }
        }
        b
    }

    fn from_bytes(b: &[u8]) -> Result<Self, SyncError> {
        let bad = SyncError::OfferInvalid;
        let mut r = b;
        let mut take = |n: usize| -> Result<&[u8], SyncError> {
            if r.len() < n {
                return Err(bad("tronquée"));
            }
            let (h, t) = r.split_at(n);
            r = t;
            Ok(h)
        };
        if take(1)?[0] != VERSION {
            return Err(bad("version inconnue"));
        }
        let token: [u8; TOKEN_LEN] = take(TOKEN_LEN)?.try_into().map_err(|_| bad("jeton"))?;
        let host_key: [u8; 32] = take(32)?.try_into().map_err(|_| bad("clé"))?;
        let expires_at = u64::from_be_bytes(take(8)?.try_into().map_err(|_| bad("date"))?);
        let port = u16::from_be_bytes(take(2)?.try_into().map_err(|_| bad("port"))?);
        let n = take(1)?[0] as usize;
        if n == 0 || n > MAX_ADDRS {
            return Err(bad("nombre d'adresses"));
        }
        let mut addrs = Vec::with_capacity(n);
        for _ in 0..n {
            let a = match take(1)?[0] {
                4 => IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(take(4)?).map_err(|_| bad("ipv4"))?)),
                6 => IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(take(16)?).map_err(|_| bad("ipv6"))?)),
                _ => return Err(bad("famille d'adresse")),
            };
            addrs.push(a);
        }
        if !r.is_empty() {
            return Err(bad("octets en trop"));
        }
        if port == 0 {
            return Err(bad("port nul"));
        }
        Ok(Self { token, host_key, addrs, port, expires_at })
    }

    /// Chaîne compacte `nyxpair:v1:<base64url>` (à mettre dans le QR).
    pub fn encode(&self) -> String {
        format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(self.to_bytes()))
    }

    pub fn decode(s: &str) -> Result<Self, SyncError> {
        let body = s.trim().strip_prefix(PREFIX).ok_or(SyncError::OfferInvalid("préfixe"))?;
        if body.len() > 1024 {
            return Err(SyncError::OfferInvalid("trop longue"));
        }
        let bytes = URL_SAFE_NO_PAD.decode(body).map_err(|_| SyncError::OfferInvalid("base64"))?;
        Self::from_bytes(&bytes)
    }

    pub fn is_expired_at(&self, now_secs: u64) -> bool {
        now_secs >= self.expires_at
    }

    /// PSK Noise du QR : 32 octets, toute l'entropie du jeton (128 bits).
    fn psk(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(b"nyx-pair-psk-v1");
        h.update(self.token);
        h.finalize().into()
    }

    fn prologue(&self) -> Vec<u8> {
        let mut p = b"nyx-pair/v1\0".to_vec();
        p.extend_from_slice(&self.to_bytes());
        p
    }

    fn builder<'a>(&self, engine: &'a SyncEngine, psk: &'a [u8; 32], prologue: &'a [u8]) -> Result<snow::Builder<'a>> {
        snow::Builder::new(PARAMS.parse().map_err(noise)?)
            .local_private_key(engine.keys().private())
            .map_err(noise)?
            .psk(3, psk)
            .map_err(noise)?
            .prologue(prologue)
            .map_err(noise)
    }
}

/// Offre côté PC : contenu du QR, code à saisir, état (usage unique,
/// compteur d'échecs, connexions reçues).
pub struct Offer {
    info: OfferInfo,
    manual_code: String,
    consumed: bool,
    failures: u32,
    connections: u32,
}

/// Code à 6 chiffres uniforme (tirage par rejet : aucun biais modulo).
fn random_code() -> Result<String> {
    const LIMIT: u32 = u32::MAX - u32::MAX % 1_000_000;
    loop {
        let v = u32::from_be_bytes(random::<4>()?);
        if v < LIMIT {
            return Ok(format!("{:06}", v % 1_000_000));
        }
    }
}

impl Offer {
    /// Offre valable [`PAIR_TTL`] (2 min) pour joindre ce PC sur `addrs:port`.
    pub fn new(engine: &SyncEngine, addrs: Vec<IpAddr>, port: u16) -> Result<Self> {
        Self::with_ttl(engine, addrs, port, PAIR_TTL)
    }

    /// Idem avec une durée de vie choisie (plafonnée à [`MAX_TTL`]).
    pub fn with_ttl(engine: &SyncEngine, mut addrs: Vec<IpAddr>, port: u16, ttl: Duration) -> Result<Self> {
        addrs.dedup();
        addrs.truncate(MAX_ADDRS);
        if addrs.is_empty() || port == 0 {
            bail!(SyncError::OfferInvalid("adresse ou port manquant"));
        }
        let token = random::<TOKEN_LEN>()?;
        let ttl = ttl.min(MAX_TTL).as_secs();
        let info = OfferInfo { token, host_key: *engine.public_key(), addrs, port, expires_at: now_secs() + ttl };
        Ok(Self { info, manual_code: random_code()?, consumed: false, failures: 0, connections: 0 })
    }

    /// Chaîne à afficher en QR.
    pub fn encode(&self) -> String {
        self.info.encode()
    }

    pub fn info(&self) -> &OfferInfo {
        &self.info
    }

    /// Code à 6 chiffres à saisir sur le téléphone (sans caméra).
    pub fn manual_code(&self) -> &str {
        &self.manual_code
    }

    /// Encore utilisable (non consommée, non expirée).
    pub fn is_valid(&self) -> bool {
        !self.consumed && !self.info.is_expired_at(now_secs())
    }

    /// Tentatives ratées jusqu'ici.
    pub fn failures(&self) -> u32 {
        self.failures
    }

    /// Connexions TCP reçues pendant l'offre. Zéro à l'expiration : aucun
    /// téléphone n'a pu joindre le PC (pare-feu, profil réseau « Public »,
    /// autre Wi-Fi…), l'UI l'explique.
    pub fn connections(&self) -> u32 {
        self.connections
    }

    /// Échéance de l'offre sur l'horloge monotone.
    fn deadline(&self) -> Instant {
        Instant::now() + Duration::from_secs(self.info.expires_at.saturating_sub(now_secs()))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "m", rename_all = "snake_case")]
enum PairMsg {
    Join { device_id: String, name: String },
    Welcome { profile: Profile },
    Rejected,
    Ack,
    Nack,
    Done,
    // Appairage par saisie (SAS à engagement).
    Commit { c: [u8; 32] },
    Nonce { n: [u8; 32] },
    Reveal { n: [u8; 32] },
    /// « Oui, c'est le même » + le code saisi par l'utilisateur.
    Confirm { code: String },
    WrongCode,
}

fn expect_protocol<T>(what: &'static str) -> Result<T> {
    Err(SyncError::Protocol(what).into())
}

/// Engagement du PC sur son aléa, lié au handshake.
fn commitment(hash: &[u8], n_host: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"nyx-pair-commit-v1");
    h.update(hash);
    h.update(n_host);
    h.finalize().into()
}

/// Code de vérification (6 chiffres) de l'appairage par saisie.
fn sas(hash: &[u8], n_host: &[u8; 32], n_guest: &[u8; 32]) -> String {
    let mut h = Sha256::new();
    h.update(b"nyx-pair-sas-v1");
    h.update(hash);
    h.update(n_host);
    h.update(n_guest);
    confirmation_code(&h.finalize())
}

/// Comparaison en temps constant (longueurs publiques).
fn same_code(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Ne garde que les chiffres (« 482 193 », « 482-193 ») ; `None` si ce
/// n'est pas exactement un code à 6 chiffres.
pub fn normalize_code(input: &str) -> Option<String> {
    let digits: String = input.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    (digits.len() == MANUAL_CODE_LEN && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

/// Ce que le PC montre pendant l'attente du téléphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostStep<'a> {
    /// Téléphone connecté par la saisie du code : afficher « Vérifiez que le
    /// téléphone affiche : `sas` ». Il confirme de son côté ; Annuler reste
    /// possible (`cancelled`).
    Verify { sas: &'a str, device: &'a Device },
    /// Retour à l'attente (code erroné, téléphone parti) : réafficher le QR.
    Waiting,
}

/// Côté PC : attend le téléphone sur `listener` jusqu'à succès, expiration
/// ou trop d'échecs. Retourne l'appareil ajouté au profil.
pub fn host<S>(engine: &SyncEngine, listener: &TcpListener, offer: &mut Offer, on_step: S) -> Result<Device>
where
    S: FnMut(HostStep<'_>),
{
    host_until(engine, listener, offer, || false, on_step)
}

/// Issue d'une connexion entrante qui n'a pas abouti.
enum Attempt {
    /// Compte comme un essai raté ; `shown` : un SAS était affiché.
    Retry { shown: bool },
    /// Fin de l'appairage (offre consommée).
    Fatal(anyhow::Error),
}

/// Comme [`host`], mais abandonne (erreur [`SyncError::Rejected`]) dès que
/// `cancelled()` devient vrai (bouton « Annuler », fermeture) : vérifié
/// toutes les ~20 ms pendant l'attente, ~100 ms pendant la vérification.
pub fn host_until<C, S>(
    engine: &SyncEngine,
    listener: &TcpListener,
    offer: &mut Offer,
    cancelled: C,
    mut on_step: S,
) -> Result<Device>
where
    C: Fn() -> bool,
    S: FnMut(HostStep<'_>),
{
    listener.set_nonblocking(true)?;
    let result = loop {
        if cancelled() {
            break Err(SyncError::Rejected.into());
        }
        if offer.consumed {
            break Err(SyncError::TokenUsed.into());
        }
        if offer.info.is_expired_at(now_secs()) {
            break Err(SyncError::OfferExpired.into());
        }
        let stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            Err(e) => break Err(e.into()),
        };
        offer.connections += 1;
        match host_attempt(engine, offer, stream, &cancelled, &mut on_step) {
            Ok(device) => {
                offer.consumed = true;
                break Ok(device);
            }
            Err(Attempt::Fatal(e)) => {
                offer.consumed = true;
                break Err(e);
            }
            Err(Attempt::Retry { shown }) => {
                if shown {
                    on_step(HostStep::Waiting);
                }
                offer.failures += 1;
                if offer.failures >= MAX_ATTEMPTS {
                    offer.consumed = true;
                    break Err(SyncError::TooManyAttempts.into());
                }
            }
        }
    };
    listener.set_nonblocking(false)?;
    result
}

fn host_attempt<S>(
    engine: &SyncEngine,
    offer: &Offer,
    mut stream: TcpStream,
    cancelled: &dyn Fn() -> bool,
    on_step: &mut S,
) -> Result<Device, Attempt>
where
    S: FnMut(HostStep<'_>),
{
    let retry = |_| Attempt::Retry { shown: false };
    wire::prepare(&stream, HANDSHAKE_TIMEOUT.min(engine.io_timeout())).map_err(retry)?;
    let first = read_frame(&mut stream).map_err(retry)?;
    if first == MANUAL_HELLO {
        return host_manual(engine, offer, stream, cancelled, on_step);
    }
    // Voie QR (et téléphones déjà en service) : `first` = message 1 XXpsk3.
    let ch = host_qr_handshake(engine, &offer.info, stream, &first).map_err(retry)?;
    // Canal authentifié par le jeton : l'offre est consommée quoi qu'il arrive.
    host_qr_session(engine, ch, cancelled).map_err(Attempt::Fatal)
}

fn host_qr_handshake(engine: &SyncEngine, info: &OfferInfo, mut stream: TcpStream, msg1: &[u8]) -> Result<Channel> {
    let (psk, prologue) = (info.psk(), info.prologue());
    let mut hs = info.builder(engine, &psk, &prologue)?.build_responder().map_err(noise)?;
    hs_read_frame(&mut hs, msg1)?;
    hs_write(&mut stream, &mut hs)?;
    hs_read(&mut stream, &mut hs)?; // échoue sans le bon jeton
    let ch = Channel::new(stream, hs)?;
    ch.set_timeout(engine.io_timeout())?;
    Ok(ch)
}

/// `Join` de l'invité → appareil candidat + profil proposé.
fn read_join(engine: &SyncEngine, ch: &mut Channel) -> Result<(Device, Profile)> {
    let PairMsg::Join { device_id, name } = ch.recv_json()? else { return expect_protocol("Join attendu") };
    let candidate = Device {
        device_id,
        name: name.trim().chars().take(64).collect(),
        public_key: ch.remote,
        added_at: hlc::now_millis(),
        revoked: false,
    };
    if candidate.device_id == engine.device_id() || candidate.public_key == *engine.public_key() {
        return expect_protocol("l'invité se présente comme l'hôte");
    }
    let mut proposed = engine.profile()?;
    proposed.upsert(candidate.clone())?;
    proposed.validate()?;
    Ok((candidate, proposed))
}

fn host_qr_session(engine: &SyncEngine, mut ch: Channel, cancelled: &dyn Fn() -> bool) -> Result<Device> {
    let (candidate, proposed) = read_join(engine, &mut ch)?;
    // Plus de code à comparer : le PSK du QR a authentifié le téléphone.
    host_finish(engine, ch, candidate, proposed, cancelled)
}

/// Fin commune : profil envoyé, `Ack` attendu (un ancien téléphone fait
/// encore comparer un code à son utilisateur : attente annulable), puis
/// enregistrement. Le PC valide en premier ; l'invité seulement après
/// `Done` (si `Done` se perd, un nouvel appairage remplace l'entrée).
fn host_finish(
    engine: &SyncEngine,
    mut ch: Channel,
    candidate: Device,
    proposed: Profile,
    cancelled: &dyn Fn() -> bool,
) -> Result<Device> {
    ch.send_json(&PairMsg::Welcome { profile: proposed.clone() })?;
    ch.wait_readable(Instant::now() + engine.io_timeout(), cancelled)?;
    match ch.recv_json()? {
        PairMsg::Ack => {}
        PairMsg::Nack => bail!(SyncError::Rejected),
        _ => return expect_protocol("Ack attendu"),
    }
    // Relit le profil (il a pu changer entre-temps) et y ajoute l'invité.
    let mut current = engine.profile()?;
    current.merge(&proposed);
    current.upsert(candidate.clone())?;
    engine.save_profile(&current)?;
    engine.vault().sync_forget_peer(&candidate.device_id)?;
    ch.send_json(&PairMsg::Done)?;
    Ok(candidate)
}

fn manual_builder<'a>(engine: &'a SyncEngine) -> Result<snow::Builder<'a>> {
    snow::Builder::new(MANUAL_PARAMS.parse().map_err(noise)?)
        .local_private_key(engine.keys().private())
        .map_err(noise)?
        .prologue(MANUAL_PROLOGUE)
        .map_err(noise)
}

fn host_manual<S>(
    engine: &SyncEngine,
    offer: &Offer,
    mut stream: TcpStream,
    cancelled: &dyn Fn() -> bool,
    on_step: &mut S,
) -> Result<Device, Attempt>
where
    S: FnMut(HostStep<'_>),
{
    let retry = |_| Attempt::Retry { shown: false };
    let mut ch = (|| -> Result<Channel> {
        let mut hs = manual_builder(engine)?.build_responder().map_err(noise)?;
        hs_read(&mut stream, &mut hs)?;
        hs_write(&mut stream, &mut hs)?;
        hs_read(&mut stream, &mut hs)?;
        Channel::new(stream, hs)
    })()
    .map_err(retry)?;
    let (candidate, proposed) = read_join(engine, &mut ch).map_err(retry)?;

    // SAS à engagement : nₕ fixé (et engagé) avant de voir nᵢ.
    let n_host = random::<32>().map_err(Attempt::Fatal)?;
    ch.send_json(&PairMsg::Commit { c: commitment(&ch.hash, &n_host) }).map_err(retry)?;
    let Ok(PairMsg::Nonce { n: n_guest }) = ch.recv_json() else { return Err(Attempt::Retry { shown: false }) };
    ch.send_json(&PairMsg::Reveal { n: n_host }).map_err(retry)?;
    let code = sas(&ch.hash, &n_host, &n_guest);
    on_step(HostStep::Verify { sas: &code, device: &candidate });

    // L'utilisateur compare et répond sur le téléphone : jusqu'à la fin de
    // l'offre, Annuler possible ici.
    let shown = |_| Attempt::Retry { shown: true };
    if let Err(e) = ch.wait_readable(offer.deadline(), cancelled) {
        return Err(match e.downcast_ref::<SyncError>() {
            Some(_) => Attempt::Fatal(e), // annulé ou expiré
            None => Attempt::Retry { shown: true },
        });
    }
    ch.set_timeout(engine.io_timeout()).map_err(shown)?;
    match ch.recv_json() {
        Ok(PairMsg::Confirm { code: typed }) if same_code(&typed, &offer.manual_code) => {
            host_finish(engine, ch, candidate, proposed, cancelled).map_err(Attempt::Fatal)
        }
        Ok(PairMsg::Confirm { .. }) => {
            let _ = ch.send_json(&PairMsg::WrongCode);
            Err(Attempt::Retry { shown: true })
        }
        // Deux codes différents : interception probable, on arrête tout.
        Ok(PairMsg::Nack) => Err(Attempt::Fatal(SyncError::SasMismatch.into())),
        _ => Err(Attempt::Retry { shown: true }),
    }
}

/// Essaie `addrs` dans l'ordre (≤ [`CONNECT_BUDGET`] au total) et lance
/// `then` sur la première connexion établie ; une erreur de `then` passe à
/// l'adresse suivante, sauf si `fatal` la juge définitive. Aucune connexion
/// TCP établie : [`SyncError::Unreachable`].
fn try_addrs<T>(
    addrs: &[SocketAddr],
    io: Duration,
    mut then: impl FnMut(TcpStream) -> Result<T>,
    fatal: impl Fn(&anyhow::Error) -> bool,
) -> Result<T> {
    let deadline = Instant::now() + CONNECT_BUDGET;
    let mut last: Option<anyhow::Error> = None;
    for addr in addrs {
        let Some(left) = deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else { break };
        let Ok(stream) = wire::connect_within(*addr, left.min(CONNECT_PER_ADDR), io) else { continue };
        match then(stream) {
            Ok(v) => return Ok(v),
            Err(e) if fatal(&e) => return Err(e),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| SyncError::Unreachable.into()))
}

/// Côté téléphone, voie QR : se connecte au PC de `offer` et rejoint son
/// profil sous le nom `device_name`. Aucun code à comparer : le jeton du QR
/// authentifie les deux côtés. Retourne le PC.
///
/// Rejoindre un profil REMPLACE le profil actuel de l'appareil (ses données
/// locales restent et seront fusionnées à la première synchronisation).
pub fn accept(offer: &str, engine: &SyncEngine, device_name: &str) -> Result<Device> {
    let info = OfferInfo::decode(offer)?;
    if info.is_expired_at(now_secs()) {
        bail!(SyncError::OfferExpired);
    }
    if info.host_key == *engine.public_key() {
        bail!(SyncError::Protocol("offre émise par cet appareil"));
    }
    let addrs: Vec<SocketAddr> = info.addrs.iter().map(|ip| SocketAddr::new(*ip, info.port)).collect();
    let ch = try_addrs(
        &addrs,
        engine.io_timeout(),
        |stream| guest_qr_handshake(engine, &info, stream),
        |e| e.downcast_ref::<SyncError>() == Some(&SyncError::HostKeyMismatch),
    )?;
    guest_finish(engine, ch, &info.host_key, device_name)
}

fn guest_qr_handshake(engine: &SyncEngine, info: &OfferInfo, mut stream: TcpStream) -> Result<Channel> {
    let (psk, prologue) = (info.psk(), info.prologue());
    let mut hs = info.builder(engine, &psk, &prologue)?.build_initiator().map_err(noise)?;
    hs_write(&mut stream, &mut hs)?;
    // Mauvais jeton/offre : l'hôte ne déchiffre pas le message 1 (PSK et
    // prologue y sont déjà liés) et coupe.
    hs_read(&mut stream, &mut hs).map_err(|e| if wire::is_io(&e) { SyncError::HandshakeFailed.into() } else { e })?;
    // Message 2 : clé statique de l'hôte → doit être celle du QR, sinon on
    // s'arrête AVANT de révéler la nôtre (message 3).
    if hs.get_remote_static() != Some(&info.host_key[..]) {
        bail!(SyncError::HostKeyMismatch);
    }
    hs_write(&mut stream, &mut hs)?;
    Channel::new(stream, hs)
}

/// Fin commune côté téléphone : `Join` (sauf s'il est déjà parti), profil
/// reçu et vérifié (le PC `host_key` et ce téléphone y figurent), `Ack`,
/// `Done`, puis enregistrement.
fn guest_finish(engine: &SyncEngine, mut ch: Channel, host_key: &[u8; 32], name: &str) -> Result<Device> {
    let name: String = name.trim().chars().take(64).collect();
    ch.send_json(&PairMsg::Join { device_id: engine.device_id().to_string(), name })?;
    let profile = guest_welcome(&mut ch)?;
    guest_commit(engine, ch, host_key, profile)
}

fn guest_welcome(ch: &mut Channel) -> Result<Profile> {
    match ch.recv_json() {
        Ok(PairMsg::Welcome { profile }) => Ok(profile),
        Ok(PairMsg::Rejected) => bail!(SyncError::Rejected),
        Ok(PairMsg::WrongCode) => bail!(SyncError::WrongCode),
        Ok(_) => expect_protocol("Welcome attendu"),
        // Mauvais jeton : l'hôte coupe après le message 3.
        Err(e) if wire::is_io(&e) => bail!(SyncError::HandshakeFailed),
        Err(e) => Err(e),
    }
}

fn guest_commit(engine: &SyncEngine, mut ch: Channel, host_key: &[u8; 32], profile: Profile) -> Result<Device> {
    profile.validate()?;
    let host = match profile.by_key(host_key) {
        Some(h) if !h.revoked => h.clone(),
        _ => return expect_protocol("hôte absent du profil"),
    };
    match profile.device(engine.device_id()) {
        Some(me) if me.public_key == *engine.public_key() && !me.revoked => {}
        _ => return expect_protocol("profil reçu sans cet appareil"),
    }
    ch.send_json(&PairMsg::Ack)?;
    match ch.recv_json()? {
        PairMsg::Done => {}
        _ => return expect_protocol("Done attendu"),
    }
    engine.save_profile(&profile)?;
    engine.vault().sync_forget_peer(&host.device_id)?;
    Ok(host)
}

/// Côté téléphone, voie saisie (sans caméra) : `code` = les 6 chiffres
/// affichés par le PC, `addrs` = où le joindre (annonce mDNS
/// `_nyx-pair._tcp` ou adresse tapée). `confirm(sas)` pose la question « Le
/// code de l'ordinateur est-il … ? » ; le code saisi ne part qu'après un
/// « oui ». Retourne le PC.
pub fn accept_manual<F>(code: &str, addrs: &[SocketAddr], engine: &SyncEngine, device_name: &str, confirm: F) -> Result<Device>
where
    F: FnOnce(&str) -> bool,
{
    let code = normalize_code(code).ok_or(SyncError::OfferInvalid("code"))?;
    let mut ch = try_addrs(addrs, engine.io_timeout(), |stream| guest_manual_handshake(engine, stream), |_| false)?;
    let name: String = device_name.trim().chars().take(64).collect();
    ch.send_json(&PairMsg::Join { device_id: engine.device_id().to_string(), name })?;
    let PairMsg::Commit { c } = ch.recv_json()? else { return expect_protocol("Commit attendu") };
    let n_guest = random::<32>()?;
    ch.send_json(&PairMsg::Nonce { n: n_guest })?;
    let PairMsg::Reveal { n: n_host } = ch.recv_json()? else { return expect_protocol("Reveal attendu") };
    if commitment(&ch.hash, &n_host) != c {
        bail!(SyncError::Protocol("engagement du PC invalide"));
    }
    if !confirm(&sas(&ch.hash, &n_host, &n_guest)) {
        let _ = ch.send_json(&PairMsg::Nack);
        bail!(SyncError::SasMismatch);
    }
    ch.send_json(&PairMsg::Confirm { code })?;
    let profile = guest_welcome(&mut ch)?;
    let host_key = ch.remote;
    guest_commit(engine, ch, &host_key, profile)
}

fn guest_manual_handshake(engine: &SyncEngine, mut stream: TcpStream) -> Result<Channel> {
    write_frame(&mut stream, MANUAL_HELLO)?;
    let mut hs = manual_builder(engine)?.build_initiator().map_err(noise)?;
    hs_write(&mut stream, &mut hs)?;
    hs_read(&mut stream, &mut hs)?;
    hs_write(&mut stream, &mut hs)?;
    let ch = Channel::new(stream, hs)?;
    if ch.remote == *engine.public_key() {
        bail!(SyncError::Protocol("ordinateur = cet appareil"));
    }
    Ok(ch)
}

/// Adresse tapée sur le téléphone : `192.168.1.20`, `192.168.1.20:47421`,
/// `[fe80::1]:47420`… Port absent → [`crate::DEFAULT_PORT`].
pub fn parse_manual_addr(input: &str) -> Result<SocketAddr, SyncError> {
    let s = input.trim();
    if let Ok(a) = s.parse::<SocketAddr>() {
        return (a.port() != 0).then_some(a).ok_or(SyncError::OfferInvalid("adresse"));
    }
    s.trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
        .map(|ip| SocketAddr::new(ip, crate::DEFAULT_PORT))
        .map_err(|_| SyncError::OfferInvalid("adresse"))
}

/// Adresses LAN probables de cet appareil (IPv4 puis IPv6), sans envoyer de
/// paquet : l'OS choisit l'interface de sortie d'un socket UDP « connecté ».
pub fn lan_addrs() -> Vec<IpAddr> {
    let probe = |bind: &str, to: &str| -> Option<IpAddr> {
        let s = UdpSocket::bind(bind).ok()?;
        s.connect(to).ok()?;
        let ip = s.local_addr().ok()?.ip();
        (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
    };
    [probe("0.0.0.0:0", "192.0.2.1:9"), probe("[::]:0", "[2001:db8::1]:9")].into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(expires_at: u64) -> OfferInfo {
        OfferInfo {
            token: [7; TOKEN_LEN],
            host_key: [9; 32],
            addrs: vec!["192.168.1.20".parse().unwrap(), "fe80::1".parse().unwrap()],
            port: 47_833,
            expires_at,
        }
    }

    #[test]
    fn qr_encode_decode() {
        let o = sample(1_900_000_000);
        let s = o.encode();
        assert!(s.starts_with("nyxpair:v1:"));
        assert!(s.len() < 140, "QR compact : {} car.", s.len());
        assert!(s[PREFIX.len()..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert_eq!(OfferInfo::decode(&s).unwrap(), o);
        assert_eq!(OfferInfo::decode(&format!("  {s}\n")).unwrap(), o);
        assert!(!format!("{o:?}").contains("7, 7"), "jeton masqué en Debug");
    }

    #[test]
    fn qr_rejets() {
        let s = sample(1).encode();
        assert_eq!(OfferInfo::decode("nyxpair:v2:AAAA"), Err(SyncError::OfferInvalid("préfixe")));
        assert_eq!(OfferInfo::decode("nyxpair:v1:!!!"), Err(SyncError::OfferInvalid("base64")));
        let bytes = sample(1).to_bytes();
        for cut in [1, 10, 40, bytes.len() - 1] {
            let t = format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(&bytes[..cut]));
            assert!(OfferInfo::decode(&t).is_err(), "tronquée à {cut}");
        }
        let mut extra = bytes.clone();
        extra.push(0);
        assert!(OfferInfo::decode(&format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(&extra))).is_err());
        let mut v2 = bytes;
        v2[0] = 2;
        assert_eq!(
            OfferInfo::decode(&format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(&v2))),
            Err(SyncError::OfferInvalid("version inconnue"))
        );
        assert!(OfferInfo::decode(&s).is_ok());
    }

    #[test]
    fn expiration() {
        let o = sample(1_000);
        assert!(!o.is_expired_at(999));
        assert!(o.is_expired_at(1_000));
        assert!(o.is_expired_at(5_000));
    }

    struct Tmp(std::path::PathBuf);
    impl Tmp {
        fn new(n: &str) -> Self {
            let p = std::env::temp_dir().join(format!("nyx_sync_pair_{}_{n}.db", std::process::id()));
            let _ = std::fs::remove_file(&p);
            Self(p)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            for ext in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{ext}", self.0.display()));
            }
        }
    }

    /// Le jeton du QR est tiré du CSPRNG sur 128 bits pleins, voyage tel
    /// quel dans le QR, et TOUT entier entre dans le PSK Noise (32 octets).
    #[test]
    fn jeton_du_qr_128_bits_et_psk_noise() {
        const { assert!(TOKEN_LEN * 8 >= 128) };
        let t = Tmp::new("entropie");
        let v = vault::Vault::open(&t.0, "pw").unwrap();
        let e = SyncEngine::open(&v).unwrap();
        let offers: Vec<Offer> =
            (0..64).map(|_| Offer::new(&e, vec![IpAddr::V4(Ipv4Addr::LOCALHOST)], 47_420).unwrap()).collect();
        // Le QR transporte bien les 16 octets du jeton (décodage fidèle).
        for o in &offers {
            let back = OfferInfo::decode(&o.encode()).unwrap();
            assert_eq!(back.token, o.info.token);
            assert_eq!(back.psk(), o.info.psk());
        }
        // Tous distincts, aucun octet figé : 64 tirages × 128 bits.
        let mut tokens: Vec<[u8; TOKEN_LEN]> = offers.iter().map(|o| o.info.token).collect();
        tokens.sort_unstable();
        tokens.dedup();
        assert_eq!(tokens.len(), offers.len());
        for i in 0..TOKEN_LEN {
            let first = offers[0].info.token[i];
            assert!(offers.iter().any(|o| o.info.token[i] != first), "octet {i} constant");
        }
        // Chaque bit du jeton change le PSK (aucune troncature avant Noise).
        let base = sample(1);
        for bit in 0..TOKEN_LEN * 8 {
            let mut other = base.clone();
            other.token[bit / 8] ^= 1 << (bit % 8);
            assert_ne!(base.psk(), other.psk(), "bit {bit}");
            assert_ne!(base.prologue(), other.prologue());
        }
        // Proportion de bits à 1 sur 64 × 128 bits : ≈ 50 %.
        let ones: u32 = offers.iter().flat_map(|o| o.info.token).map(u8::count_ones).sum();
        let total = (offers.len() * TOKEN_LEN * 8) as f64;
        assert!((f64::from(ones) / total - 0.5).abs() < 0.05, "{ones}/{total}");
        // Paramètres Noise : le PSK entre au message 3 (XXpsk3).
        assert_eq!(PARAMS, "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s");
    }

    #[test]
    fn code_a_saisir_et_normalisation() {
        let codes: Vec<String> = (0..200).map(|_| random_code().unwrap()).collect();
        assert!(codes.iter().all(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_digit())));
        let mut uniq = codes.clone();
        uniq.sort();
        uniq.dedup();
        assert!(uniq.len() > 190, "codes variés");
        assert_eq!(normalize_code(" 482 193 "), Some("482193".into()));
        assert_eq!(normalize_code("482-193"), Some("482193".into()));
        assert_eq!(normalize_code("48219"), None);
        assert_eq!(normalize_code("4821934"), None);
        assert_eq!(normalize_code("48219a"), None);
        assert_eq!(normalize_code("４８２１９３"), None, "chiffres ASCII seulement");
        assert!(same_code("123456", "123456"));
        assert!(!same_code("123456", "123457"));
        assert!(!same_code("123456", "12345"));
    }

    #[test]
    fn sas_lie_au_hash_et_aux_deux_aleas() {
        let (h, nh, ng) = ([1u8; 32], [2u8; 32], [3u8; 32]);
        let base = sas(&h, &nh, &ng);
        assert_eq!(base.len(), 6);
        assert_eq!(base, sas(&h, &nh, &ng), "déterministe");
        let mut h2 = h;
        h2[31] ^= 1;
        let mut nh2 = nh;
        nh2[0] ^= 1;
        let mut ng2 = ng;
        ng2[0] ^= 1;
        // Sur 6 chiffres une collision reste possible (10⁻⁶) mais pas ici.
        assert_ne!(base, sas(&h2, &nh, &ng));
        assert_ne!(base, sas(&h, &nh2, &ng));
        assert_ne!(base, sas(&h, &nh, &ng2));
        assert_ne!(commitment(&h, &nh), commitment(&h2, &nh));
        assert_ne!(commitment(&h, &nh), commitment(&h, &nh2));
    }

    #[test]
    fn adresse_tapee() {
        assert_eq!(parse_manual_addr("192.168.1.20"), Ok("192.168.1.20:47420".parse().unwrap()));
        assert_eq!(parse_manual_addr(" 192.168.1.20:47421 "), Ok("192.168.1.20:47421".parse().unwrap()));
        assert_eq!(parse_manual_addr("[fe80::1]:47422"), Ok("[fe80::1]:47422".parse().unwrap()));
        assert_eq!(parse_manual_addr("fe80::1"), Ok("[fe80::1]:47420".parse().unwrap()));
        assert_eq!(parse_manual_addr("pc.local"), Err(SyncError::OfferInvalid("adresse")));
        assert_eq!(parse_manual_addr("1.2.3.4:0"), Err(SyncError::OfferInvalid("adresse")));
    }

    /// Attaquant qui a VU le QR (jeton compris) mais ne possède pas la clé
    /// privée du PC : il répond avec sa propre clé statique. L'invité doit
    /// s'arrêter après le message 2, sans avoir révélé sa clé ni son profil.
    #[test]
    fn mitm_avec_jeton_vole_mais_mauvaise_cle_statique() {
        let (tp, ta, tg) = (Tmp::new("mitm_pc"), Tmp::new("mitm_att"), Tmp::new("mitm_guest"));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let pc_vault = vault::Vault::open(&tp.0, "pw").unwrap();
        let pc = SyncEngine::open(&pc_vault).unwrap();
        let genuine = Offer::new(&pc, vec![IpAddr::V4(Ipv4Addr::LOCALHOST)], port).unwrap();
        let info = genuine.info().clone();
        let qr = genuine.encode();
        let att_path = ta.0.clone();
        let h = std::thread::spawn(move || {
            let v = vault::Vault::open(&att_path, "pw").unwrap();
            let mut att = SyncEngine::open(&v).unwrap();
            att.set_io_timeout(Duration::from_secs(3));
            let (mut s, _) = listener.accept().unwrap();
            wire::prepare(&s, Duration::from_secs(3)).unwrap();
            let msg1 = read_frame(&mut s).unwrap();
            // Mêmes PSK et prologue que le vrai PC, autre clé statique.
            host_qr_handshake(&att, &info, s, &msg1).map(|_| ())
        });
        let gv = vault::Vault::open(&tg.0, "pw").unwrap();
        let mut guest = SyncEngine::open(&gv).unwrap();
        guest.set_io_timeout(Duration::from_secs(3));
        let err = accept(&qr, &guest, "victime").unwrap_err();
        assert_eq!(err.downcast_ref::<SyncError>(), Some(&SyncError::HostKeyMismatch));
        assert!(h.join().unwrap().is_err(), "l'attaquant n'obtient pas de canal");
        assert_eq!(guest.devices().unwrap().len(), 1, "profil de l'invité intact");
    }

    #[test]
    fn psk_lie_au_jeton() {
        let a = sample(1);
        let mut b = sample(1);
        b.token[0] ^= 1;
        assert_ne!(a.psk(), b.psk());
        assert_ne!(a.prologue(), b.prologue());
    }

    #[test]
    fn premiere_trame_distingue_les_voies() {
        // Message 1 XXpsk3 = e (32) + étiquette AEAD (16) : jamais 18 octets.
        assert_eq!(MANUAL_HELLO.len(), 18);
        let t = Tmp::new("msg1");
        let v = vault::Vault::open(&t.0, "pw").unwrap();
        let e = SyncEngine::open(&v).unwrap();
        let info = sample(u64::MAX);
        let (psk, prologue) = (info.psk(), info.prologue());
        let mut hs = info.builder(&e, &psk, &prologue).unwrap().build_initiator().unwrap();
        let mut buf = [0u8; 256];
        let n = hs.write_message(&[], &mut buf).unwrap();
        assert_eq!(n, 48);
        assert_ne!(&buf[..n], MANUAL_HELLO);
    }
}
