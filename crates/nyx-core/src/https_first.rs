//! HTTPS d'abord — pur, sans I/O.
//!
//! Toute navigation principale `http://` (adresse tapée, lien, redirection)
//! est d'abord tentée en `https://`. Si cette tentative échoue (connexion,
//! certificat, délai), la coquille montre « Ce site ne propose pas de
//! connexion chiffrée » avant de charger la version en clair ; « Continuer
//! en HTTP » vaut pour l'hôte, le temps de la session ([`Exceptions`]).
//!
//! Jamais pour le réseau local (`localhost`, 192.168.x, 10.x, `.local`,
//! noms sans point…, cf. [`url::is_local_host`]) : les applis web de Nyx
//! en LAN restent en http. Jamais non plus pour une adresse IP brute ni un
//! port explicite autre que 80 (un service sur `:8080` n'a pas de pendant
//! chiffré sur le même port). Complète la liste HSTS préchargée
//! (`hsts_policy`), qui, elle, ne propose jamais de repli.

use std::collections::{HashSet, VecDeque};

use crate::url;

/// Hôtes « Continuer en HTTP » retenus au plus (les plus anciens oubliés).
pub const MAX_EXCEPTIONS: usize = 256;

/// `https://…` à tenter à la place de `u`, ou `None` (pas http, réseau
/// local, IP brute, port non standard, URL sans hôte).
pub fn upgrade(u: &str) -> Option<String> {
    if !url::is_http(u) {
        return None;
    }
    let s = u.trim();
    let rest = &s[s.find("://")? + 3..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.contains('@') {
        return None; // identifiants dans l'URL : laissés tels quels
    }
    let host = url::host_of(u)?;
    if url::is_local_host(&host) || host.parse::<std::net::IpAddr>().is_ok() || authority.starts_with('[') {
        return None;
    }
    let authority = match authority.rsplit_once(':') {
        Some((h, "80")) => h,
        Some((_, p)) if !p.is_empty() => return None,
        Some((h, _)) => h,
        None => authority,
    };
    Some(format!("https://{authority}{tail}"))
}

/// `http://…` correspondant à une tentative `https://…` (repli proposé).
pub fn downgrade(u: &str) -> Option<String> {
    let s = u.trim();
    if url::scheme_of(s).as_deref() != Some("https") {
        return None;
    }
    Some(format!("http://{}", &s[s.find("://")? + 3..]))
}

/// Hôtes pour lesquels l'utilisateur a choisi « Continuer en HTTP »
/// (session seulement, jamais écrit). Borné.
#[derive(Debug, Default)]
pub struct Exceptions {
    set: HashSet<String>,
    order: VecDeque<String>,
}

impl Exceptions {
    pub fn allow(&mut self, u: &str) {
        let Some(host) = url::host_of(u).map(|h| h.into_owned()) else { return };
        if self.set.insert(host.clone()) {
            self.order.push_back(host);
            while self.order.len() > MAX_EXCEPTIONS {
                if let Some(old) = self.order.pop_front() {
                    self.set.remove(&old);
                }
            }
        }
    }

    pub fn allowed(&self, u: &str) -> bool {
        url::host_of(u).is_some_and(|h| self.set.contains(h.as_ref()))
    }

    /// Hôtes retenus, du plus ancien au plus récent.
    pub fn hosts(&self) -> Vec<String> {
        self.order.iter().cloned().collect()
    }

    /// Oublie `host` (HTTPS d'abord de nouveau) ; `""` : tous.
    pub fn forget(&mut self, host: &str) {
        if host.is_empty() {
            self.set.clear();
            self.order.clear();
        } else if self.set.remove(host) {
            self.order.retain(|h| h != host);
        }
    }

    pub fn len(&self) -> usize {
        self.set.len()
    }

    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_public_http() {
        assert_eq!(upgrade("http://example.com/a?b#c").as_deref(), Some("https://example.com/a?b#c"));
        assert_eq!(upgrade("HTTP://Example.com").as_deref(), Some("https://Example.com"));
        assert_eq!(upgrade("http://example.com:80/x").as_deref(), Some("https://example.com/x"));
        assert_eq!(upgrade("http://www.example.fr").as_deref(), Some("https://www.example.fr"));
    }

    #[test]
    fn never_upgrades_local_ip_ports_or_others() {
        for u in [
            "https://example.com/", "http://localhost:3000/", "http://192.168.1.20:8080/", "http://10.0.0.5/",
            "http://nas.local/", "http://router.lan/", "http://printer/", "http://172.16.0.2/", "http://[::1]/",
            "http://[fd00::2]/", "http://93.184.216.34/", "http://example.com:8080/", "http://u:p@example.com/",
            "nyx://settings", "ftp://example.com/", "javascript:alert(1)", "", "http://",
        ] {
            assert_eq!(upgrade(u), None, "{u}");
        }
    }

    #[test]
    fn downgrade_for_fallback() {
        assert_eq!(downgrade("https://example.com/x").as_deref(), Some("http://example.com/x"));
        assert_eq!(downgrade("http://example.com/x"), None);
    }

    #[test]
    fn session_exceptions_are_bounded() {
        let mut e = Exceptions::default();
        e.allow("http://old.example/");
        assert!(e.allowed("https://old.example/other"));
        assert!(!e.allowed("http://new.example/"));
        for i in 0..MAX_EXCEPTIONS + 5 {
            e.allow(&format!("http://h{i}.example/"));
        }
        assert_eq!(e.len(), MAX_EXCEPTIONS);
        assert!(!e.allowed("http://old.example/"), "le plus ancien est oublié");
        e.allow("nyx://x");
        assert!(!e.is_empty());
        let hosts = e.hosts();
        assert_eq!(hosts.len(), MAX_EXCEPTIONS);
        assert!(hosts.contains(&format!("h{}.example", MAX_EXCEPTIONS + 4)));
        e.forget(&hosts[0]);
        assert_eq!(e.len(), MAX_EXCEPTIONS - 1);
        assert!(!e.allowed(&format!("http://{}/", hosts[0])));
        e.forget("absent.example");
        assert_eq!(e.hosts().len(), MAX_EXCEPTIONS - 1);
        e.forget("");
        assert!(e.is_empty() && e.hosts().is_empty());
    }
}
