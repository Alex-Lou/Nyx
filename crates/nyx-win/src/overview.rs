//! Vue des onglets (grille plein écran) — modèle pur, testé sur l'hôte
//! (même esprit que `TabGrid.kt` / `TabThumbnails.kt`).
//!
//! Vignettes : capturées par WebView2 (`CapturePreview`, PNG), réduites à
//! [`THUMB_W`]×[`THUMB_H`] au plus, gardées EN MÉMOIRE seulement, jamais
//! sur le disque, dans un cache borné en octets ([`CACHE_BYTES`], les
//! moins récentes partent d'abord). Jamais de vignette d'onglet privé :
//! ils ont leur propre section, sans aperçu.

use serde::Serialize;

use crate::nav;
use crate::session::ClosedTabs;
use crate::tabs::{SlotRef, TabId, Tabs};

/// Taille maximale d'une vignette (px).
pub const THUMB_W: u32 = 320;
pub const THUMB_H: u32 = 200;
/// Octets de vignettes gardés au plus (toutes confondues).
pub const CACHE_BYTES: usize = 6 * 1024 * 1024;
/// Une vignette plus grosse que ceci est refusée.
const MAX_ONE: usize = CACHE_BYTES / 8;

/// Cache mémoire des vignettes (PNG réduits), borné en octets.
#[derive(Debug, Default)]
pub struct Thumbs {
    /// (onglet, PNG, horodatage d'usage) ; le plus ancien part d'abord.
    items: Vec<(TabId, Vec<u8>, u64)>,
    bytes: usize,
    clock: u64,
}

impl Thumbs {
    /// Garde (ou remplace) la vignette de `tab`. Refusée si vide ou trop
    /// grosse ; les plus anciennes sont retirées pour rester sous le plafond.
    pub fn put(&mut self, tab: TabId, png: Vec<u8>) -> bool {
        self.forget(tab);
        if png.is_empty() || png.len() > MAX_ONE {
            return false;
        }
        while self.bytes + png.len() > CACHE_BYTES && !self.items.is_empty() {
            let oldest = self.items.iter().enumerate().min_by_key(|(_, it)| it.2).map(|(i, _)| i).unwrap_or(0);
            let (_, old, _) = self.items.swap_remove(oldest);
            self.bytes -= old.len();
        }
        self.clock += 1;
        self.bytes += png.len();
        self.items.push((tab, png, self.clock));
        true
    }

    pub fn get(&self, tab: TabId) -> Option<&[u8]> {
        self.items.iter().find(|it| it.0 == tab).map(|it| it.1.as_slice())
    }

    /// Onglet fermé (ou devenu privé) : vignette oubliée.
    pub fn forget(&mut self, tab: TabId) {
        if let Some(i) = self.items.iter().position(|it| it.0 == tab) {
            let (_, old, _) = self.items.swap_remove(i);
            self.bytes -= old.len();
        }
    }

    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// `data:image/png;base64,…` de la vignette de `tab`.
    pub fn data_url(&self, tab: TabId) -> Option<String> {
        self.get(tab).map(|png| format!("data:image/png;base64,{}", base64(png)))
    }
}

/// Base64 standard (RFC 4648, avec `=`), pour les URL `data:`.
pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ABC[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Taille de la vignette pour une capture `w`×`h` : largeur ramenée à
/// [`THUMB_W`] (proportions gardées), hauteur coupée à [`THUMB_H`] (haut
/// de la page). `(largeur, hauteur avant coupe, hauteur finale)`.
pub fn thumb_size(w: u32, h: u32) -> Option<(u32, u32, u32)> {
    if w == 0 || h == 0 {
        return None;
    }
    let tw = w.min(THUMB_W);
    let scaled = ((u64::from(h) * u64::from(tw)) / u64::from(w)).max(1) as u32;
    Some((tw, scaled, scaled.min(THUMB_H)))
}

/// Carte d'un onglet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Card {
    pub id: TabId,
    pub title: String,
    /// Adresse affichée (vide : Nouvel onglet).
    pub url: String,
    pub active: bool,
    /// Onglet en sommeil (pas encore chargé).
    pub asleep: bool,
    /// Vignette (`data:` PNG), jamais pour un onglet privé.
    pub thumb: Option<String>,
}

/// Ligne « Fermé récemment ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClosedRow {
    pub index: usize,
    pub title: String,
    pub url: String,
}

/// Contenu de la grille envoyé au chrome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Grid {
    pub tabs: Vec<Card>,
    pub private: Vec<Card>,
    pub closed: Vec<ClosedRow>,
}

/// Grille : onglets normaux, puis privés (section à part, sans vignette),
/// puis fermés récemment.
pub fn grid<T>(tabs: &Tabs<T>, thumbs: &Thumbs, closed: &ClosedTabs) -> Grid {
    let active = tabs.active_id();
    let mut out = Grid { tabs: Vec::new(), private: Vec::new(), closed: Vec::new() };
    for slot in tabs.slots() {
        let id = slot.id();
        let private = slot.private();
        let card = Card {
            id,
            title: slot.title(),
            url: nav::display_url(slot.url()),
            active: active == Some(id),
            asleep: matches!(slot, SlotRef::Asleep(_)),
            thumb: if private { None } else { thumbs.data_url(id) },
        };
        if private {
            out.private.push(card);
        } else {
            out.tabs.push(card);
        }
    }
    out.closed = closed
        .list()
        .iter()
        .enumerate()
        .map(|(index, s)| ClosedRow {
            index,
            title: if s.title.is_empty() { nav::display_url(&s.url) } else { s.title.clone() },
            url: nav::display_url(&s.url),
        })
        .collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648() {
        for (plain, enc) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(plain.as_bytes()), enc, "{plain}");
        }
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
    }

    #[test]
    fn cache_is_bounded_and_lru() {
        let mut t = Thumbs::default();
        assert!(!t.put(1, Vec::new()), "vide");
        assert!(!t.put(1, vec![0; MAX_ONE + 1]), "trop grosse");
        let chunk = MAX_ONE;
        for id in 1..=8 {
            assert!(t.put(id, vec![id as u8; chunk]));
        }
        assert_eq!(t.bytes(), 8 * chunk);
        // Rafraîchir 1 : il devient le plus récent ; 2 part en premier.
        assert!(t.put(1, vec![9; chunk]));
        assert!(t.put(9, vec![9; chunk]));
        assert!(t.bytes() <= CACHE_BYTES);
        assert!(t.get(2).is_none(), "le moins récent est retiré");
        assert!(t.get(1).is_some() && t.get(9).is_some());
        t.forget(1);
        t.forget(1);
        assert!(t.get(1).is_none());
        assert_eq!(t.bytes(), 7 * chunk);
        let mut small = Thumbs::default();
        small.put(3, b"abc".to_vec());
        assert_eq!(small.data_url(3).as_deref(), Some("data:image/png;base64,YWJj"));
    }

    #[test]
    fn thumbnail_size() {
        assert_eq!(thumb_size(1920, 1080), Some((320, 180, 180)));
        assert_eq!(thumb_size(1280, 2000), Some((320, 500, 200)), "page haute : coupée");
        assert_eq!(thumb_size(200, 100), Some((200, 100, 100)), "jamais agrandie");
        assert_eq!(thumb_size(0, 10), None);
        assert_eq!(thumb_size(5000, 1), Some((320, 1, 1)));
    }

    #[test]
    fn grid_separates_private_tabs() {
        let mut tabs: Tabs<()> = Tabs::new();
        let a = tabs.open((), "https://a.org/");
        let p = tabs.open_with((), "https://p.org/", true);
        let s = tabs.push_asleep("https://s.org/", "S", 1.0);
        let mut thumbs = Thumbs::default();
        thumbs.put(a, b"png".to_vec());
        thumbs.put(p, b"prive".to_vec());
        let mut closed = ClosedTabs::default();
        closed.push("https://c.org/", "", false);
        let g = grid(&tabs, &thumbs, &closed);
        assert_eq!(g.tabs.iter().map(|c| c.id).collect::<Vec<_>>(), [a, s]);
        assert_eq!(g.private.len(), 1);
        assert_eq!(g.private[0].thumb, None, "jamais de vignette privée");
        assert!(g.tabs[0].active && g.tabs[0].thumb.is_some());
        assert!(g.tabs[1].asleep && g.tabs[1].thumb.is_none());
        assert_eq!(g.closed, [ClosedRow { index: 0, title: "https://c.org/".into(), url: "https://c.org/".into() }]);
        let js = crate::ipc::js_literal(&g);
        assert!(js.contains(r#""private":[{"id":2"#), "{js}");
        let _ = p;
    }
}
