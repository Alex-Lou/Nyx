//! Machine à états des onglets — pure et générique sur la vue (`T` =
//! `wry::WebView` sous Windows, `()` dans les tests).
//!
//! Invariant : `active` désigne toujours un onglet existant, ou `None` si la
//! liste est vide. Fermer un onglet rend sa vue à l'appelant, qui la *drop*
//! (libère la WebView2) : aucune référence ne survit ici.
//!
//! Onglets « en sommeil » (session restaurée) : rangés à leur place dans la
//! barre, mais sans vue (aucune WebView) tant qu'ils n'ont pas été choisis.
//! `get`, `active` et `iter` ne voient que les onglets éveillés : le reste
//! de la coquille n'a jamais affaire à un onglet sans vue. L'appelant
//! réveille un onglet ([`Tabs::wake`]) AVANT de l'activer : l'onglet actif
//! est donc toujours éveillé.

use crate::ipc::TabView;
use crate::nav;

pub type TabId = u32;

/// Longueur max d'un titre affiché (en caractères).
const TITLE_MAX: usize = 60;

#[derive(Debug)]
pub struct Tab<T> {
    pub id: TabId,
    pub view: T,
    /// URL moteur courante (`https://nyx.localhost/…` pour les pages internes).
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// Onglet privé (profil WebView2 InPrivate, jamais enregistré).
    pub private: bool,
}

/// Titre lisible : titre du document, sinon URL affichable, sinon
/// « Nouvel onglet ». Tronqué proprement (frontière de caractère).
fn shown_title(title: &str, url: &str) -> String {
    let title = title.trim();
    let url = nav::display_url(url);
    let base = if !title.is_empty() {
        title
    } else if !url.is_empty() {
        url.as_str()
    } else {
        "Nouvel onglet"
    };
    match base.char_indices().nth(TITLE_MAX) {
        Some((cut, _)) => format!("{}…", &base[..cut]),
        None => base.to_string(),
    }
}

impl<T> Tab<T> {
    /// Titre lisible et borné (cf. [`shown_title`]).
    pub fn display_title(&self) -> String {
        shown_title(&self.title, &self.url)
    }
}

/// Onglet restauré en sommeil : adresse, titre et zoom, sans WebView.
#[derive(Debug, Clone, PartialEq)]
pub struct Asleep {
    pub id: TabId,
    pub url: String,
    pub title: String,
    /// Facteur de zoom à rétablir au réveil (1.0 = 100 %).
    pub zoom: f64,
}

/// Place dans la barre : onglet éveillé (avec sa vue) ou en sommeil.
#[derive(Debug)]
enum Slot<T> {
    Awake(Tab<T>),
    Asleep(Asleep),
}

impl<T> Slot<T> {
    fn id(&self) -> TabId {
        match self {
            Self::Awake(t) => t.id,
            Self::Asleep(a) => a.id,
        }
    }
}

/// Vue en lecture d'une place de la barre.
#[derive(Debug)]
pub enum SlotRef<'a, T> {
    Awake(&'a Tab<T>),
    Asleep(&'a Asleep),
}

impl<T> SlotRef<'_, T> {
    pub fn id(&self) -> TabId {
        match self {
            Self::Awake(t) => t.id,
            Self::Asleep(a) => a.id,
        }
    }

    /// URL moteur (celle enregistrée, pour un onglet en sommeil).
    pub fn url(&self) -> &str {
        match self {
            Self::Awake(t) => &t.url,
            Self::Asleep(a) => &a.url,
        }
    }

    /// Titre du document tel quel (peut être vide).
    pub fn raw_title(&self) -> &str {
        match self {
            Self::Awake(t) => &t.title,
            Self::Asleep(a) => &a.title,
        }
    }

    /// Titre affiché (borné).
    pub fn title(&self) -> String {
        match self {
            Self::Awake(t) => t.display_title(),
            Self::Asleep(a) => shown_title(&a.title, &a.url),
        }
    }

    pub fn private(&self) -> bool {
        matches!(self, Self::Awake(t) if t.private)
    }
}

#[derive(Debug)]
pub struct Tabs<T> {
    tabs: Vec<Slot<T>>,
    active: Option<TabId>,
    next_id: TabId,
}

impl<T> Default for Tabs<T> {
    fn default() -> Self {
        Self { tabs: Vec::new(), active: None, next_id: 1 }
    }
}

impl<T> Tabs<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Identifiant que recevra le prochain onglet ouvert (les handlers de la
    /// WebView le capturent avant que la vue n'existe).
    pub fn next_id(&self) -> TabId {
        self.next_id
    }

    fn take_id(&mut self) -> TabId {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    /// Ajoute un onglet (à droite de l'actif) sans l'activer. Le premier
    /// onglet devient actif d'office.
    #[cfg(test)]
    pub fn open(&mut self, view: T, url: &str) -> TabId {
        self.open_with(view, url, false)
    }

    /// Comme [`Self::open`], onglet privé ou non.
    pub fn open_with(&mut self, view: T, url: &str, private: bool) -> TabId {
        let id = self.take_id();
        let tab = Tab {
            id,
            view,
            url: url.to_string(),
            title: String::new(),
            loading: true,
            can_go_back: false,
            can_go_forward: false,
            private,
        };
        let at = self.active_index().map_or(self.tabs.len(), |i| i + 1);
        self.tabs.insert(at, Slot::Awake(tab));
        if self.active.is_none() {
            self.active = Some(id);
        }
        id
    }

    /// Ajoute en fin de barre un onglet restauré, en sommeil (jamais privé),
    /// sans l'activer. Zoom invalide : 100 %.
    pub fn push_asleep(&mut self, url: &str, title: &str, zoom: f64) -> TabId {
        let id = self.take_id();
        let zoom = if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 };
        self.tabs.push(Slot::Asleep(Asleep { id, url: url.to_string(), title: title.to_string(), zoom }));
        id
    }

    /// Onglet en sommeil `id`, s'il l'est.
    pub fn asleep(&self, id: TabId) -> Option<&Asleep> {
        self.tabs.iter().find_map(|s| match s {
            Slot::Asleep(a) if a.id == id => Some(a),
            _ => None,
        })
    }

    /// Réveille `id` avec sa nouvelle vue (qui charge l'URL enregistrée).
    /// Rend la vue si `id` n'est pas en sommeil (l'appelant la libère).
    pub fn wake(&mut self, id: TabId, view: T) -> Result<(), T> {
        let Some(i) = self.index_of(id) else { return Err(view) };
        let Slot::Asleep(a) = &self.tabs[i] else { return Err(view) };
        let tab = Tab {
            id,
            view,
            url: a.url.clone(),
            title: a.title.clone(),
            loading: true,
            can_go_back: false,
            can_go_forward: false,
            private: false,
        };
        self.tabs[i] = Slot::Awake(tab);
        Ok(())
    }

    /// Active `id`. Renvoie l'ancien onglet actif si l'activation a changé
    /// quelque chose (`Some(None)` s'il n'y en avait pas), `None` si `id` est
    /// inconnu ou déjà actif.
    pub fn activate(&mut self, id: TabId) -> Option<Option<TabId>> {
        if self.active == Some(id) || self.index_of(id).is_none() {
            return None;
        }
        Some(self.active.replace(id))
    }

    /// Ferme `id` et rend sa vue (`None` aussi pour un onglet en sommeil).
    /// Si c'était l'actif, le voisin de droite (sinon de gauche) devient
    /// actif — à réveiller par l'appelant s'il dort.
    pub fn close(&mut self, id: TabId) -> Option<T> {
        let idx = self.index_of(id)?;
        let slot = self.tabs.remove(idx);
        if self.active == Some(id) {
            self.active = self
                .tabs
                .get(idx)
                .or_else(|| idx.checked_sub(1).and_then(|i| self.tabs.get(i)))
                .map(Slot::id);
        }
        match slot {
            Slot::Awake(tab) => Some(tab.view),
            Slot::Asleep(_) => None,
        }
    }

    /// Onglet suivant (ou précédent) de façon circulaire — Ctrl+Tab.
    pub fn neighbour(&self, forward: bool) -> Option<TabId> {
        let len = self.tabs.len();
        let i = self.active_index()?;
        let j = if forward { (i + 1) % len } else { (i + len - 1) % len };
        Some(self.tabs[j].id())
    }

    pub fn active_id(&self) -> Option<TabId> {
        self.active
    }

    /// Onglet actif éveillé.
    pub fn active(&self) -> Option<&Tab<T>> {
        self.active.and_then(|id| self.get(id))
    }

    /// Onglet éveillé `id` (`None` s'il dort ou n'existe pas).
    pub fn get(&self, id: TabId) -> Option<&Tab<T>> {
        self.iter().find(|t| t.id == id)
    }

    pub fn get_mut(&mut self, id: TabId) -> Option<&mut Tab<T>> {
        self.tabs.iter_mut().find_map(|s| match s {
            Slot::Awake(t) if t.id == id => Some(t),
            _ => None,
        })
    }

    /// Onglets éveillés, dans l'ordre de la barre.
    pub fn iter(&self) -> impl Iterator<Item = &Tab<T>> {
        self.tabs.iter().filter_map(|s| match s {
            Slot::Awake(t) => Some(t),
            Slot::Asleep(_) => None,
        })
    }

    /// Tous les onglets dans l'ordre de la barre, éveillés ou non.
    pub fn slots(&self) -> impl Iterator<Item = SlotRef<'_, T>> {
        self.tabs.iter().map(|s| match s {
            Slot::Awake(t) => SlotRef::Awake(t),
            Slot::Asleep(a) => SlotRef::Asleep(a),
        })
    }

    /// Existe-t-il (éveillé ou non) ?
    pub fn contains(&self, id: TabId) -> bool {
        self.index_of(id).is_some()
    }

    /// Nombre d'onglets (éveillés ou non).
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// Vue sérialisable de la barre d'onglets.
    pub fn snapshot(&self) -> Vec<TabView> {
        self.slots()
            .map(|s| {
                let id = s.id();
                let (loading, private) = match s {
                    SlotRef::Awake(t) => (t.loading, t.private),
                    SlotRef::Asleep(_) => (false, false),
                };
                TabView { id, title: s.title(), active: self.active == Some(id), loading, private }
            })
            .collect()
    }

    fn index_of(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|s| s.id() == id)
    }

    fn active_index(&self) -> Option<usize> {
        self.active.and_then(|id| self.index_of(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(t: &Tabs<()>) -> Vec<TabId> {
        t.iter().map(|t| t.id).collect()
    }

    #[test]
    fn first_tab_is_active() {
        let mut t = Tabs::new();
        assert!(t.is_empty() && t.active().is_none());
        assert_eq!(t.next_id(), 1);
        let a = t.open((), nav::NEWTAB_URL);
        assert_eq!(t.active_id(), Some(a));
        let b = t.open((), "https://b.example/");
        assert_eq!(t.active_id(), Some(a), "ouvrir n'active pas");
        assert_ne!(a, b);
        assert_eq!(t.iter().count(), 2);
    }

    #[test]
    fn opens_right_of_active() {
        let mut t = Tabs::new();
        let a = t.open((), "");
        let b = t.open((), "");
        t.activate(a);
        let c = t.open((), "");
        assert_eq!(ids(&t), vec![a, c, b]);
    }

    #[test]
    fn activate_reports_changes() {
        let mut t = Tabs::new();
        let a = t.open((), "");
        let b = t.open((), "");
        assert_eq!(t.activate(a), None, "déjà actif");
        assert_eq!(t.activate(42), None, "inconnu");
        assert_eq!(t.activate(b), Some(Some(a)));
        assert_eq!(t.active_id(), Some(b));
    }

    #[test]
    fn close_selects_neighbour() {
        let mut t = Tabs::new();
        let a = t.open((), "");
        let b = t.open((), "");
        let c = t.open((), "");
        // ordre : a, c, b (insertion à droite de l'actif a)
        t.activate(c);
        assert!(t.close(c).is_some());
        assert_eq!(t.active_id(), Some(b), "voisin de droite");
        assert!(t.close(b).is_some());
        assert_eq!(t.active_id(), Some(a), "puis de gauche");
        assert!(t.close(a).is_some());
        assert_eq!(t.active_id(), None);
        assert!(t.is_empty());
        assert!(t.close(a).is_none(), "double fermeture inoffensive");
    }

    #[test]
    fn close_inactive_keeps_active() {
        let mut t = Tabs::new();
        let a = t.open((), "");
        let b = t.open((), "");
        assert!(t.close(b).is_some());
        assert_eq!(t.active_id(), Some(a));
    }

    #[test]
    fn neighbour_cycles() {
        let mut t: Tabs<()> = Tabs::new();
        assert_eq!(t.neighbour(true), None);
        let a = t.open((), "");
        assert_eq!(t.neighbour(true), Some(a));
        let b = t.open((), "");
        assert_eq!(t.neighbour(true), Some(b));
        assert_eq!(t.neighbour(false), Some(b));
        t.activate(b);
        assert_eq!(t.neighbour(true), Some(a));
    }

    #[test]
    fn ids_are_never_reused() {
        let mut t = Tabs::new();
        let a = t.open((), "");
        t.close(a);
        let b = t.open((), "");
        assert_ne!(a, b);
        let c = t.push_asleep("https://c.org/", "", 1.0);
        assert!(c > b);
    }

    #[test]
    fn titles() {
        let mut t = Tabs::new();
        let a = t.open((), nav::NEWTAB_URL);
        assert_eq!(t.get(a).map(Tab::display_title).as_deref(), Some("Nouvel onglet"));
        let tab = t.get_mut(a).expect("onglet");
        tab.url = "https://rust-lang.org/".into();
        assert_eq!(tab.display_title(), "https://rust-lang.org/");
        tab.title = "  Rust  ".into();
        assert_eq!(tab.display_title(), "Rust");
        tab.title = "é".repeat(200);
        let shown = tab.display_title();
        assert_eq!(shown.chars().count(), TITLE_MAX + 1);
        assert!(shown.ends_with('…'));

        let snap = t.snapshot();
        assert_eq!(snap.len(), 1);
        assert!(snap[0].active && snap[0].loading && !snap[0].private);
    }

    #[test]
    fn asleep_tabs_are_invisible_until_woken() {
        let mut t: Tabs<&str> = Tabs::new();
        let a = t.push_asleep("https://a.org/", "A", 1.25);
        let b = t.push_asleep("https://b.org/", "", f64::NAN);
        assert_eq!(t.len(), 2);
        assert!(t.get(a).is_none() && t.iter().count() == 0, "aucune vue");
        assert!(t.contains(a) && t.asleep(a).is_some());
        assert_eq!(t.asleep(a).map(|s| s.zoom), Some(1.25));
        assert_eq!(t.asleep(b).map(|s| s.zoom), Some(1.0), "zoom invalide → 100 %");
        let snap = t.snapshot();
        assert_eq!(snap.iter().map(|v| v.title.as_str()).collect::<Vec<_>>(), ["A", "https://b.org/"]);
        assert!(snap.iter().all(|v| !v.loading && !v.private && !v.active));

        assert_eq!(t.wake(b, "vue b"), Ok(()));
        assert_eq!(t.wake(b, "encore"), Err("encore"), "déjà éveillé : vue rendue");
        assert_eq!(t.wake(99, "x"), Err("x"));
        assert!(t.asleep(b).is_none());
        let tb = t.get(b).expect("éveillé");
        assert_eq!((tb.url.as_str(), tb.view, tb.loading, tb.private), ("https://b.org/", "vue b", true, false));
        assert_eq!(t.activate(b), Some(None));
        assert_eq!(t.active().map(|x| x.id), Some(b));

        // Actif endormi (l'appelant doit le réveiller) ; le fermer ne rend rien.
        t.activate(a);
        assert!(t.active().is_none());
        assert_eq!(t.close(a), None);
        assert_eq!(t.active_id(), Some(b), "voisin choisi malgré tout");
        assert_eq!(t.close(b), Some("vue b"));
        assert!(t.is_empty());
    }

    #[test]
    fn neighbours_include_sleepers_and_private_flag() {
        let mut t: Tabs<()> = Tabs::new();
        let a = t.open((), "");
        let p = t.open_with((), "", true);
        let s = t.push_asleep("https://s.org/", "S", 1.0);
        assert_eq!(t.neighbour(true), Some(p));
        t.activate(p);
        assert_eq!(t.neighbour(true), Some(s));
        assert!(t.get(p).is_some_and(|x| x.private) && !t.get(a).is_some_and(|x| x.private));
        assert_eq!(t.snapshot().iter().map(|v| v.private).collect::<Vec<_>>(), [false, true, false]);
        let slots: Vec<(TabId, bool)> = t.slots().map(|x| (x.id(), x.private())).collect();
        assert_eq!(slots, [(a, false), (p, true), (s, false)]);
    }
}
