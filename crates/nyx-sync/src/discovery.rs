//! Découverte LAN par mDNS/DNS-SD (feature `mdns`).
//!
//! Service `_nyx-sync._tcp`. Rien d'identifiant en clair : le nom
//! d'instance et le TXT ne portent que
//! * `t` = étiquette de profil (HMAC du secret de profil, 64 bits) ;
//! * `d` = indice d'appareil (HMAC du secret + identifiant, 48 bits).
//!
//! Un observateur du réseau voit qu'« un appareil Nyx » est là et peut
//! relier ses annonces dans le temps (jusqu'à la prochaine rotation du
//! secret), mais n'apprend ni nom, ni clé, ni identifiant d'appareil.
//! Repli sans mDNS : [`crate::sync_with`] avec une IP saisie à la main.
//!
//! Pendant un appairage (2 min au plus), le PC annonce en plus
//! `_nyx-pair._tcp` ([`PairAdvertiser`]) : le téléphone qui saisit le code
//! à 6 chiffres le trouve ainsi ([`browse_pairing`]). L'annonce ne porte
//! qu'un nom d'instance aléatoire, jamais le code.

use anyhow::{anyhow, Result};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use crate::profile::Device;
use crate::{SyncEngine, SyncSummary};

pub const SERVICE_TYPE: &str = "_nyx-sync._tcp.local.";

fn mdns(e: mdns_sd::Error) -> anyhow::Error {
    anyhow!("mDNS : {e}")
}

/// Annonce de cet appareil ; retirée au `drop`.
pub struct Advertiser {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Advertiser {
    /// Annonce le service de synchronisation écoutant sur `port`.
    pub fn start(engine: &SyncEngine, port: u16) -> Result<Self> {
        let profile = engine.profile()?;
        let tag = profile.discovery_tag();
        let hint = profile.device_hint(engine.device_id());
        let daemon = ServiceDaemon::new().map_err(mdns)?;
        let instance = format!("nyx-{tag}-{hint}");
        let host = format!("nyx-{hint}.local.");
        let info = ServiceInfo::new(SERVICE_TYPE, &instance, &host, "", port, &[("t", tag.as_str()), ("d", hint.as_str())][..])
            .map_err(mdns)?
            .enable_addr_auto();
        let fullname = info.get_fullname().to_string();
        daemon.register(info).map_err(mdns)?;
        Ok(Self { daemon, fullname })
    }
}

impl Drop for Advertiser {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

/// Service annoncé par un PC pendant un appairage (2 min au plus), pour
/// que le téléphone qui saisit le code le trouve sans taper d'adresse.
pub const PAIR_SERVICE_TYPE: &str = "_nyx-pair._tcp.local.";

/// Annonce « appairage ouvert » ; retirée au `drop`. Nom d'instance
/// aléatoire, TXT `v=1` seulement : ni nom, ni clé, ni code.
pub struct PairAdvertiser {
    daemon: ServiceDaemon,
    fullname: String,
}

impl PairAdvertiser {
    pub fn start(port: u16) -> Result<Self> {
        let mut r = [0u8; 4];
        getrandom::getrandom(&mut r).map_err(|e| anyhow!("CSPRNG indisponible : {e}"))?;
        let id: String = r.iter().map(|b| format!("{b:02x}")).collect();
        let daemon = ServiceDaemon::new().map_err(mdns)?;
        let instance = format!("nyx-pair-{id}");
        let host = format!("nyx-pair-{id}.local.");
        let info = ServiceInfo::new(PAIR_SERVICE_TYPE, &instance, &host, "", port, &[("v", "1")][..])
            .map_err(mdns)?
            .enable_addr_auto();
        let fullname = info.get_fullname().to_string();
        daemon.register(info).map_err(mdns)?;
        Ok(Self { daemon, fullname })
    }
}

impl Drop for PairAdvertiser {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

/// Cherche un PC en cours d'appairage, au plus `timeout` ; rend dès la
/// première annonce résolue ses adresses (IPv4 d'abord ; IPv6 lien-local
/// écartées, inutilisables sans interface). Vide : rien trouvé.
pub fn browse_pairing(timeout: Duration) -> Result<Vec<SocketAddr>> {
    let daemon = ServiceDaemon::new().map_err(mdns)?;
    let rx = daemon.browse(PAIR_SERVICE_TYPE).map_err(mdns)?;
    let deadline = Instant::now() + timeout;
    let mut found: Vec<SocketAddr> = Vec::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let Ok(ev) = rx.recv_timeout(left) else { break };
        let ServiceEvent::ServiceResolved(svc) = ev else { continue };
        found = pairing_addrs(svc.addresses.iter().map(|ip| ip.to_ip_addr()), svc.port);
        if !found.is_empty() {
            break;
        }
    }
    let _ = daemon.stop_browse(PAIR_SERVICE_TYPE);
    let _ = daemon.shutdown();
    Ok(found)
}

/// Adresses utilisables d'une annonce, IPv4 d'abord.
fn pairing_addrs(ips: impl Iterator<Item = std::net::IpAddr>, port: u16) -> Vec<SocketAddr> {
    let mut v: Vec<std::net::IpAddr> = ips
        .filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
        .filter(|ip| match ip {
            std::net::IpAddr::V6(v6) => (v6.segments()[0] & 0xffc0) != 0xfe80,
            std::net::IpAddr::V4(_) => true,
        })
        .collect();
    v.sort_by_key(|ip| !ip.is_ipv4());
    v.dedup();
    v.into_iter().map(|ip| SocketAddr::new(ip, port)).collect()
}

/// Un appareil du profil trouvé sur le réseau.
#[derive(Debug, Clone)]
pub struct Found {
    pub device: Device,
    pub addrs: Vec<SocketAddr>,
}

/// Cherche pendant `timeout` les autres appareils actifs du profil.
/// Les étiquettes de l'époque précédente sont acceptées (appareil qui n'a
/// pas encore appris une rotation : on pourra l'initier et le mettre à jour).
pub fn browse(engine: &SyncEngine, timeout: Duration) -> Result<Vec<Found>> {
    let profile = engine.profile()?;
    let tags = profile.accepted_tags();
    let peers: Vec<(Vec<String>, Device)> = profile
        .active()
        .filter(|d| d.device_id != engine.device_id())
        .map(|d| (profile.accepted_hints(&d.device_id), d.clone()))
        .collect();
    let daemon = ServiceDaemon::new().map_err(mdns)?;
    let rx = daemon.browse(SERVICE_TYPE).map_err(mdns)?;
    let deadline = Instant::now() + timeout;
    let mut found: Vec<Found> = Vec::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let Ok(ev) = rx.recv_timeout(left) else { break };
        let ServiceEvent::ServiceResolved(svc) = ev else { continue };
        let tag_ok = svc.get_property_val_str("t").is_some_and(|t| tags.iter().any(|x| x == t));
        let Some(hint) = svc.get_property_val_str("d").filter(|_| tag_ok) else { continue };
        let Some((_, dev)) = peers.iter().find(|(h, _)| h.iter().any(|x| x == hint)) else { continue };
        let addrs: Vec<SocketAddr> =
            svc.addresses.iter().map(|ip| SocketAddr::new(ip.to_ip_addr(), svc.port)).collect();
        match found.iter_mut().find(|f| f.device.device_id == dev.device_id) {
            Some(f) => {
                for a in addrs {
                    if !f.addrs.contains(&a) {
                        f.addrs.push(a);
                    }
                }
            }
            None => found.push(Found { device: dev.clone(), addrs }),
        }
    }
    let _ = daemon.stop_browse(SERVICE_TYPE);
    let _ = daemon.shutdown();
    Ok(found)
}

/// « Synchroniser maintenant » : cherche les appareils du profil pendant
/// `timeout` puis se synchronise avec chacun (première adresse qui
/// répond). Sans autre appareil actif dans le profil, ne touche pas au
/// réseau.
pub fn sync_all(engine: &SyncEngine, timeout: Duration) -> Result<SyncSummary> {
    let known = engine.profile()?.active().filter(|d| d.device_id != engine.device_id()).count();
    let mut summary = SyncSummary { known, ..SyncSummary::default() };
    if known == 0 {
        return Ok(summary);
    }
    let found = browse(engine, timeout)?;
    summary.found = found.len();
    for f in found {
        let mut last: Option<anyhow::Error> = None;
        let mut done = false;
        for addr in &f.addrs {
            match crate::sync_with(engine, *addr, Some(&f.device.device_id)) {
                Ok(r) => {
                    summary.reports.push(r);
                    done = true;
                    break;
                }
                Err(e) => last = Some(e),
            }
        }
        if !done {
            let why = last.map_or_else(|| "aucune adresse".to_string(), |e| format!("{e:#}"));
            summary.failures.push((f.device.name.clone(), why));
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adresses_d_appairage_ipv4_d_abord_sans_lien_local() {
        let ips = ["fe80::1", "2a01:e0a::5", "192.168.1.20", "127.0.0.1", "0.0.0.0"].map(|s| s.parse().unwrap());
        let v = pairing_addrs(ips.into_iter(), 47_420);
        let want: Vec<SocketAddr> =
            ["192.168.1.20:47420", "[2a01:e0a::5]:47420"].iter().map(|s| s.parse().unwrap()).collect();
        assert_eq!(v, want);
    }
}
