//! Session de synchronisation entre deux appareils appairés.
//!
//! Canal : TCP + Noise `KK_25519_ChaChaPoly_BLAKE2s` (les deux clés
//! statiques sont connues d'avance). Le premier message ne porte AUCUN
//! identifiant en clair : le répondeur essaie chacune des clés des appareils
//! actifs de son profil (≤ 32) jusqu'à ce que le message se déchiffre.
//!
//! Protocole (semi-duplex, l'initiateur mène) :
//!
//! ```text
//! I → R  Hello { appareil, profil, filigranes que I a pour R }
//! R → I  Hello { … }
//! I → R  Batch { table, enregistrements, upto }*  [Tabs]  Done
//! R → I  Batch*  [Tabs]  Done
//! ```
//!
//! `Tabs` (« Envoyer à un appareil ») porte les onglets en attente pour CE
//! pair, authentifié par le handshake KK : un onglet ne part jamais vers un
//! appareil qui n'est pas appairé et actif. Ils sont retirés de la file
//! d'envoi une fois la session terminée sans erreur ; le récepteur
//! dédoublonne par identifiant (une relivraison après coupure est sans
//! effet).
//!
//! Chaque `Batch` est appliqué dans une transaction qui avance aussi le
//! filigrane (`upto` = `local_hlc` de l'émetteur) : une session coupée
//! reprend au dernier lot validé, et rejouer un lot ne change rien.
//!
//! Compatibilité : `Hello` porte deux champs facultatifs, ignorés par les
//! pairs plus anciens (serde ignore les champs inconnus) — `features`
//! (capacités : [`FEATURE_ADDRESSES`]…) et `ext_watermarks` (filigranes des
//! tables apparues après le protocole d'origine). Une table ou un message
//! nouveau n'est JAMAIS envoyé à un pair qui ne l'a pas annoncé : un ancien
//! Nyx continue de se synchroniser normalement, sans les nouveautés.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::{SocketAddr, TcpListener, TcpStream};
use vault::{ApplyStats, Change, QueuedTab, Record, Table};

use crate::profile::{Device, Profile};
use crate::wire::{self, hs_read_frame, hs_write, noise, read_frame, Channel};
use crate::{SyncEngine, SyncError};

pub(crate) const PARAMS: &str = "Noise_KK_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"nyx-sync/v1";
/// Enregistrements lus par requête au coffre.
pub const BATCH_RECORDS: usize = 256;
/// Taille visée d'un lot sérialisé.
pub const BATCH_BYTES: usize = 512 * 1024;

/// Capacité « table des adresses » (schéma v4 du coffre).
pub const FEATURE_ADDRESSES: &str = "addresses";

/// Capacité « onglets envoyés » (message `Tabs`).
pub const FEATURE_TABS: &str = "tabs";

/// Capacités annoncées par cette version.
const FEATURES: &[&str] = &[FEATURE_ADDRESSES, FEATURE_TABS];

#[derive(Serialize, Deserialize)]
#[serde(tag = "m", rename_all = "snake_case")]
enum Msg {
    Hello {
        device_id: String,
        profile: Profile,
        /// Filigranes des tables du protocole d'origine ([`Table::V3`]).
        watermarks: BTreeMap<Table, u64>,
        /// Capacités du pair (absent chez les anciens : aucune).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        features: Vec<String>,
        /// Filigranes des tables plus récentes, par nom (un nom inconnu est
        /// ignoré au lieu de rendre tout le message illisible).
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        ext_watermarks: BTreeMap<String, u64>,
    },
    Batch { table: Table, records: Vec<Record>, upto: u64 },
    /// Onglets envoyés à ce pair (seulement s'il a annoncé [`FEATURE_TABS`]).
    Tabs { items: Vec<QueuedTab> },
    Done,
}

/// Bilan d'une session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncReport {
    pub peer: Device,
    /// Enregistrements envoyés.
    pub sent: usize,
    /// Bilan de l'application des enregistrements reçus.
    pub received: ApplyStats,
    /// Onglets livrés à ce pair (retirés de la file d'envoi).
    pub tabs_sent: usize,
    /// Nouveaux onglets reçus de ce pair (rangés dans la file de réception).
    pub tabs_received: usize,
}

/// Bilan d'une synchronisation avec tous les appareils trouvés
/// (`discovery::sync_all`), affichable tel quel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncSummary {
    /// Autres appareils actifs du profil.
    pub known: usize,
    /// Appareils du profil trouvés sur le réseau.
    pub found: usize,
    /// Sessions réussies.
    pub reports: Vec<SyncReport>,
    /// Échecs : (nom de l'appareil, raison).
    pub failures: Vec<(String, String)>,
}

/// Identifiant court d'un appareil pour le journal de diagnostic (8
/// premiers caractères) : jamais son nom ni son identifiant complet.
pub fn short_id(id: &str) -> String {
    id.chars().filter(char::is_ascii_alphanumeric).take(8).collect()
}

impl SyncReport {
    /// Ligne du journal de diagnostic : sens, identifiant court, comptes.
    pub fn journal_line(&self, incoming: bool) -> String {
        format!(
            "Session {} avec l'appareil {} : {} envoyés, {} appliqués, {} déjà connus, {} refusés, onglets {} envoyés / {} reçus",
            if incoming { "entrante" } else { "sortante" },
            short_id(&self.peer.device_id),
            self.sent,
            self.received.applied,
            self.received.skipped,
            self.received.rejected,
            self.tabs_sent,
            self.tabs_received
        )
    }
}

impl SyncSummary {
    /// Lignes du journal de diagnostic d'une synchronisation sortante :
    /// bilan, sessions, échecs (raison seule, jamais le nom de l'appareil).
    pub fn journal_lines(&self) -> Vec<String> {
        let mut out = vec![format!("Synchronisation : {} appareil(s) lié(s), {} trouvé(s)", self.known, self.found)];
        out.extend(self.reports.iter().map(|r| r.journal_line(false)));
        out.extend(self.failures.iter().map(|(_, why)| format!("Session en échec : {why}")));
        out
    }

    /// Des données ont été reçues (l'UI doit relire ses listes).
    pub fn changed(&self) -> bool {
        self.reports.iter().any(|r| r.received.applied > 0)
    }

    /// Nouveaux onglets reçus, tous appareils (la coquille les signale).
    pub fn tabs_received(&self) -> usize {
        self.reports.iter().map(|r| r.tabs_received).sum()
    }

    /// Au moins une session a réussi.
    pub fn ok(&self) -> bool {
        !self.reports.is_empty()
    }

    /// Message d'état en français.
    pub fn message(&self) -> String {
        if self.known == 0 {
            return "Aucun appareil lié".into();
        }
        if self.found == 0 {
            return "Aucun appareil lié trouvé sur le réseau local".into();
        }
        let mut parts: Vec<String> = self
            .reports
            .iter()
            .map(|r| format!("{} ({} reçus, {} envoyés)", r.peer.name, r.received.applied, r.sent))
            .collect();
        if !parts.is_empty() {
            parts[0] = format!("Synchronisé avec {}", parts[0]);
        }
        for (name, why) in &self.failures {
            parts.push(format!("échec avec {name} : {why}"));
        }
        let s = parts.join(" · ");
        let mut chars = s.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => s,
        }
    }
}

fn builder<'a>(engine: &'a SyncEngine, remote: &'a [u8; 32]) -> Result<snow::Builder<'a>> {
    snow::Builder::new(PARAMS.parse().map_err(noise)?)
        .local_private_key(engine.keys().private())
        .map_err(noise)?
        .remote_public_key(remote)
        .map_err(noise)?
        .prologue(PROLOGUE)
        .map_err(noise)
}

fn peers(engine: &SyncEngine) -> Result<Vec<Device>> {
    let me = engine.device_id();
    Ok(engine.profile()?.active().filter(|d| d.device_id != me).cloned().collect())
}

/// Se synchronise avec l'appareil joignable à `addr`. `peer` = identifiant
/// attendu (découverte mDNS) ; `None` (IP saisie à la main) essaie tour à
/// tour chaque appareil actif du profil.
pub fn sync_with(engine: &SyncEngine, addr: SocketAddr, peer: Option<&str>) -> Result<SyncReport> {
    let candidates: Vec<Device> =
        peers(engine)?.into_iter().filter(|d| peer.is_none_or(|p| p == d.device_id)).collect();
    if candidates.is_empty() {
        bail!(SyncError::UnknownPeer);
    }
    let mut last: anyhow::Error = SyncError::UnknownPeer.into();
    for dev in candidates {
        match initiate(engine, addr, &dev) {
            Ok(ch) => return run(engine, ch, dev, true),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn initiate(engine: &SyncEngine, addr: SocketAddr, dev: &Device) -> Result<Channel> {
    let mut stream = wire::connect(addr, engine.io_timeout())?;
    let mut hs = builder(engine, &dev.public_key)?.build_initiator().map_err(noise)?;
    hs_write(&mut stream, &mut hs)?;
    // Le répondeur coupe s'il ne nous reconnaît pas (ou n'est pas `dev`).
    let frame = read_frame(&mut stream).map_err(|_| SyncError::HandshakeFailed)?;
    hs_read_frame(&mut hs, &frame)?;
    Channel::new(stream, hs)
}

/// Accepte UNE connexion sur `listener` et la synchronise.
pub fn serve_one(engine: &SyncEngine, listener: &TcpListener) -> Result<SyncReport> {
    let (stream, _) = listener.accept()?;
    serve_stream(engine, stream)
}

/// Répond à une connexion entrante déjà acceptée.
pub fn serve_stream(engine: &SyncEngine, mut stream: TcpStream) -> Result<SyncReport> {
    wire::prepare(&stream, engine.io_timeout())?;
    let first = read_frame(&mut stream)?;
    for dev in peers(engine)? {
        let mut hs = builder(engine, &dev.public_key)?.build_responder().map_err(noise)?;
        if hs_read_frame(&mut hs, &first).is_err() {
            continue; // pas cet appareil-là
        }
        hs_write(&mut stream, &mut hs)?;
        let ch = Channel::new(stream, hs)?;
        return run(engine, ch, dev, false);
    }
    bail!(SyncError::UnknownPeer)
}

fn run(engine: &SyncEngine, mut ch: Channel, peer: Device, initiator: bool) -> Result<SyncReport> {
    if ch.remote != peer.public_key {
        bail!(SyncError::UnknownPeer);
    }
    let vault = engine.vault();
    let mut wm = BTreeMap::new();
    let mut ext = BTreeMap::new();
    for t in Table::ALL {
        let w = vault.sync_watermark(&peer.device_id, t)?;
        if Table::V3.contains(&t) {
            wm.insert(t, w);
        } else {
            ext.insert(t.as_str().to_string(), w);
        }
    }
    let hello = Msg::Hello {
        device_id: engine.device_id().to_string(),
        profile: engine.profile()?,
        watermarks: wm,
        features: FEATURES.iter().map(|f| f.to_string()).collect(),
        ext_watermarks: ext,
    };
    let theirs = if initiator {
        ch.send_json(&hello)?;
        ch.recv_json::<Msg>()?
    } else {
        let m = ch.recv_json::<Msg>()?;
        ch.send_json(&hello)?;
        m
    };
    let Msg::Hello { device_id, profile, mut watermarks, features, ext_watermarks } = theirs else {
        bail!(SyncError::Protocol("Hello attendu"))
    };
    if device_id != peer.device_id {
        bail!(SyncError::Protocol("identité annoncée ≠ clé authentifiée"));
    }
    // Profils : union des appareils, révocations, rotation la plus récente.
    profile.validate()?;
    let mut mine = engine.profile()?;
    if mine.merge(&profile) {
        engine.save_profile(&mine)?;
    }
    if mine.device(&peer.device_id).is_none_or(|d| d.revoked) {
        bail!(SyncError::UnknownPeer);
    }

    for (name, w) in ext_watermarks {
        if let Some(t) = table_named(&name) {
            watermarks.entry(t).or_insert(w);
        }
    }
    let tables = shared_tables(&features);
    // Onglets en attente pour ce pair, seulement s'il sait les recevoir.
    let tabs = if features.iter().any(|f| f == FEATURE_TABS) {
        vault.tab_outbox_for(&peer.device_id)?
    } else {
        Vec::new()
    };
    let ((sent, received), tabs_received) = if initiator {
        let s = send_changes(engine, &mut ch, &watermarks, &tables, &tabs)?;
        let (r, t) = recv_changes(engine, &mut ch, &peer)?;
        ((s, r), t)
    } else {
        let (r, t) = recv_changes(engine, &mut ch, &peer)?;
        ((send_changes(engine, &mut ch, &watermarks, &tables, &tabs)?, r), t)
    };
    // Session complète : les onglets envoyés sont livrés.
    if !tabs.is_empty() {
        let ids: Vec<String> = tabs.iter().map(|t| t.id.clone()).collect();
        vault.tab_outbox_remove(&ids)?;
    }
    Ok(SyncReport { peer, sent, received, tabs_sent: tabs.len(), tabs_received })
}

/// Découpe `changes` en lots ≤ [`BATCH_BYTES`]. Le `upto` d'un lot ne
/// coupe jamais un groupe de `local_hlc` égales (sinon une reprise
/// sauterait la fin du groupe) : il recule alors d'un cran, et le pair
/// recevra une seconde fois ces lignes, sans effet.
fn split_batches(changes: Vec<Change>) -> Result<Vec<(Vec<Record>, u64)>> {
    let mut out = Vec::new();
    let mut cur: Vec<Record> = Vec::new();
    let mut bytes = 0usize;
    let hlcs: Vec<u64> = changes.iter().map(|c| c.local_hlc).collect();
    for (i, c) in changes.into_iter().enumerate() {
        bytes += serde_json::to_vec(&c.record)?.len();
        cur.push(c.record);
        let last = i + 1 == hlcs.len();
        if bytes >= BATCH_BYTES || last {
            let upto = if !last && hlcs[i + 1] == hlcs[i] { hlcs[i].saturating_sub(1) } else { hlcs[i] };
            out.push((std::mem::take(&mut cur), upto));
            bytes = 0;
        }
    }
    Ok(out)
}

/// Table désignée par son nom de protocole (`None` : inconnue ici).
fn table_named(name: &str) -> Option<Table> {
    Table::ALL.into_iter().find(|t| t.as_str() == name)
}

/// Tables à envoyer à un pair selon ses capacités : celles du protocole
/// d'origine, plus chaque table récente qu'il a annoncée.
fn shared_tables(features: &[String]) -> Vec<Table> {
    let mut out = Table::V3.to_vec();
    if features.iter().any(|f| f == FEATURE_ADDRESSES) {
        out.push(Table::Addresses);
    }
    out
}

fn send_changes(
    engine: &SyncEngine,
    ch: &mut Channel,
    their_wm: &BTreeMap<Table, u64>,
    tables: &[Table],
    tabs: &[QueuedTab],
) -> Result<usize> {
    let mut sent = 0;
    for &t in tables {
        let mut after = their_wm.get(&t).copied().unwrap_or(0);
        loop {
            let changes = engine.vault().sync_changes(t, after, BATCH_RECORDS)?;
            let Some(next) = changes.last().map(|c| c.local_hlc) else { break };
            for (records, upto) in split_batches(changes)? {
                sent += records.len();
                ch.send_json(&Msg::Batch { table: t, records, upto })?;
            }
            after = next;
        }
    }
    if !tabs.is_empty() {
        ch.send_json(&Msg::Tabs { items: tabs.to_vec() })?;
    }
    ch.send_json(&Msg::Done)?;
    Ok(sent)
}

/// Reçoit les lots du pair jusqu'à `Done` ; rend le bilan et le nombre de
/// nouveaux onglets reçus.
fn recv_changes(engine: &SyncEngine, ch: &mut Channel, peer: &Device) -> Result<(ApplyStats, usize)> {
    let mut total = ApplyStats::default();
    let mut tabs = 0;
    loop {
        match ch.recv_json::<Msg>()? {
            Msg::Batch { table, records, upto } => {
                let (ok, bad): (Vec<Record>, Vec<Record>) = records.into_iter().partition(|r| r.table() == table);
                let s = engine.vault().sync_apply(&ok, Some((&peer.device_id, table, upto)))?;
                total.applied += s.applied;
                total.skipped += s.skipped;
                total.rejected += s.rejected + bad.len();
            }
            Msg::Tabs { items } => {
                if items.len() > vault::tab_queue::MAX_QUEUED {
                    bail!(SyncError::Protocol("trop d'onglets envoyés"));
                }
                tabs += engine.vault().tab_inbox_add(&peer.device_id, &peer.name, &items)?;
            }
            Msg::Done => return Ok((total, tabs)),
            Msg::Hello { .. } => bail!(SyncError::Protocol("Hello inattendu")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vault::RecordData;

    fn change(h: u64, size: usize) -> Change {
        Change {
            local_hlc: h,
            record: Record {
                uuid: format!("{h:032x}"),
                updated_at: h,
                deleted: false,
                origin_device: "d".into(),
                data: RecordData::Setting { key: "k".into(), value: "x".repeat(size) },
            },
        }
    }

    fn report(name: &str, applied: usize, sent: usize) -> SyncReport {
        SyncReport {
            peer: Device { device_id: name.into(), name: name.into(), public_key: [1; 32], added_at: 0, revoked: false },
            sent,
            received: ApplyStats { applied, ..ApplyStats::default() },
            tabs_sent: 0,
            tabs_received: 0,
        }
    }

    #[test]
    fn bilan_lisible() {
        let mut s = SyncSummary::default();
        assert_eq!(s.message(), "Aucun appareil lié");
        s.known = 2;
        assert_eq!(s.message(), "Aucun appareil lié trouvé sur le réseau local");
        assert!(!s.changed() && !s.ok());
        s.found = 2;
        s.failures.push(("Tél".into(), "délai dépassé".into()));
        assert_eq!(s.message(), "Échec avec Tél : délai dépassé");
        s.reports.push(report("PC", 0, 4));
        assert!(s.ok() && !s.changed());
        assert_eq!(s.message(), "Synchronisé avec PC (0 reçus, 4 envoyés) · échec avec Tél : délai dépassé");
        s.reports.push(report("Pixel", 3, 0));
        assert!(s.changed());
        // Journal de diagnostic : identifiant court et comptes, jamais un nom.
        let lines = s.journal_lines();
        assert_eq!(lines[0], "Synchronisation : 2 appareil(s) lié(s), 2 trouvé(s)");
        assert!(lines[2].starts_with("Session sortante avec l'appareil Pixel : 0 envoyés, 3 appliqués"));
        assert_eq!(lines[3], "Session en échec : délai dépassé");
        assert!(!lines.iter().any(|l| l.contains("Tél")));
        let mut long = report("Pixel", 1, 1);
        long.peer.device_id = "3f9a2c1b-77aa-4e00-9a1b-0123456789ab".into();
        long.peer.name = "Téléphone de Lou".into();
        let line = long.journal_line(true);
        assert!(line.starts_with("Session entrante avec l'appareil 3f9a2c1b :") && !line.contains("Lou"), "{line}");
    }

    /// Forme du `Hello` des versions d'avant les capacités.
    #[derive(Serialize, Deserialize)]
    #[serde(tag = "m", rename_all = "snake_case")]
    enum LegacyMsg {
        Hello { device_id: String, profile: Profile, watermarks: BTreeMap<Table, u64> },
        Done,
    }

    fn profile() -> Profile {
        Profile::new(Device { device_id: "d".into(), name: "PC".into(), public_key: [1; 32], added_at: 0, revoked: false })
            .unwrap()
    }

    #[test]
    fn hello_compatible_dans_les_deux_sens() {
        let mut wm = BTreeMap::new();
        wm.insert(Table::Passwords, 7);
        let new = Msg::Hello {
            device_id: "d".into(),
            profile: profile(),
            watermarks: wm.clone(),
            features: vec![FEATURE_ADDRESSES.into(), "futur".into()],
            ext_watermarks: [("addresses".to_string(), 3), ("inconnue".to_string(), 9)].into_iter().collect(),
        };
        let json = serde_json::to_vec(&new).unwrap();
        // Un ancien pair lit le nouveau Hello (champs en plus ignorés).
        let LegacyMsg::Hello { watermarks, .. } = serde_json::from_slice::<LegacyMsg>(&json).unwrap() else {
            panic!("Hello attendu")
        };
        assert_eq!(watermarks, wm);
        // Un nouveau pair lit l'ancien Hello : aucune capacité.
        let old = serde_json::to_vec(&LegacyMsg::Hello { device_id: "d".into(), profile: profile(), watermarks: wm })
            .unwrap();
        let Msg::Hello { features, ext_watermarks, .. } = serde_json::from_slice::<Msg>(&old).unwrap() else {
            panic!("Hello attendu")
        };
        assert!(features.is_empty() && ext_watermarks.is_empty());
        assert_eq!(shared_tables(&features), Table::V3.to_vec(), "rien de nouveau pour un ancien pair");
        assert_eq!(shared_tables(&[FEATURE_ADDRESSES.into()]).last(), Some(&Table::Addresses));
        assert_eq!(table_named("addresses"), Some(Table::Addresses));
        assert_eq!(table_named("inconnue"), None);
        // Fin de lot : l'ancien pair comprend toujours `Done`.
        assert!(matches!(serde_json::from_slice::<LegacyMsg>(&serde_json::to_vec(&Msg::Done).unwrap()), Ok(LegacyMsg::Done)));
    }

    #[test]
    fn lots_bornes_et_upto_sur() {
        let big = BATCH_BYTES / 2 + 1;
        let b = split_batches(vec![change(1, big), change(2, big), change(3, 10)]).unwrap();
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].0.len(), b[0].1), (2, 2));
        assert_eq!((b[1].0.len(), b[1].1), (1, 3));
        // Coupure au milieu d'un groupe d'égales : upto recule.
        let b = split_batches(vec![change(5, big), change(5, big), change(5, 10)]).unwrap();
        assert_eq!(b[0].1, 4);
        assert_eq!(b[1].1, 5);
        assert!(split_batches(vec![]).unwrap().is_empty());
    }
}
