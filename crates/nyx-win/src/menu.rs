//! Menu « ⋮ » de la barre d'outils — modèle pur, testé sur l'hôte.
//!
//! Le chrome n'affiche que ce que Rust lui envoie ([`MenuView`]) et renvoie
//! une [`MenuCmd`] fermée. La géométrie (largeur, hauteurs de ligne) est
//! partagée avec `chrome.css` : la WebView du chrome est découpée (région
//! Win32) à la barre + au rectangle du menu, pour passer devant le contenu
//! sans le masquer ailleurs.

use serde::{Deserialize, Serialize};

use crate::nav;

/// Largeur logique du menu (px CSS, `#menu` dans chrome.css).
pub const WIDTH: f64 = 248.0;
/// Hauteur d'une entrée (`.menu-item`).
pub const ITEM_HEIGHT: f64 = 32.0;
/// Hauteur d'un séparateur (`.menu-sep`).
pub const SEPARATOR_HEIGHT: f64 = 9.0;
/// Marge intérieure verticale totale (haut + bas) du menu.
pub const PADDING: f64 = 12.0;
/// Marge droite du menu (aligné sous le bouton ⋮).
pub const RIGHT_MARGIN: f64 = 8.0;

/// Paliers de zoom (en %), comme Chromium.
pub const ZOOM_STEPS: [u16; 17] = [25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500];

/// Commande choisie dans le menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MenuCmd {
    ViewSource,
    Console,
    /// « Autoriser ce site » (NyxGuard) : bascule, puis rechargement.
    AllowSite,
    ZoomOut,
    ZoomReset,
    ZoomIn,
    Settings,
    /// Mise à jour disponible (entrée présente seulement dans ce cas).
    Update,
    /// « Envoyer à… » un appareil lié (`app::coffre`).
    SendTab,
    /// Onglets (`app::onglets`) : nouvel onglet privé, rouvrir le dernier
    /// onglet fermé, vue des onglets.
    NewPrivateTab,
    ReopenClosed,
    TabGrid,
    // ── Contenu (`app::contenu`) ──
    /// « Mode lecture » (aussi F9).
    Reader,
    /// « Ajouter à l'accueil » (raccourcis de la page Nouvel onglet).
    AddHome,
    /// « Ne pas assombrir ce site » / « Assombrir ce site ».
    DarkSite,
    /// « Aide et diagnostic » : page du journal de diagnostic.
    Diagnostic,
    // ── Vidéo (`app::bouclier`, `media`) ──
    /// « Vidéo en incrustation » (picture-in-picture).
    Pip,
}

impl MenuCmd {
    /// Le menu reste ouvert après la commande (réglage du zoom).
    pub fn keeps_open(self) -> bool {
        matches!(self, Self::ZoomOut | Self::ZoomReset | Self::ZoomIn)
    }
}

/// Entrée affichée.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuEntry {
    pub cmd: MenuCmd,
    pub label: std::borrow::Cow<'static, str>,
    pub enabled: bool,
}

/// Menu ouvert tel qu'envoyé au chrome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuView {
    /// Groupe « Onglets » tout en haut, suivi d'un séparateur (vide : absent).
    pub tabs: Vec<MenuEntry>,
    /// Entrées du haut (outils de la page).
    pub items: Vec<MenuEntry>,
    /// Ligne Zoom : −, valeur (réinitialiser), +.
    pub zoom: Vec<MenuEntry>,
    /// Valeur affichée, en %.
    pub zoom_percent: u16,
    /// Entrées sous le séparateur.
    pub footer: Vec<MenuEntry>,
}

/// Page dont on peut afficher le code / la console : http(s) hors pages
/// internes (déjà connues de Nyx), et rien sans onglet.
pub fn can_inspect(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://")) && !nav::is_internal(url)
}

/// NyxGuard sur la page de l'onglet actif.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GuardState {
    /// Éléments bloqués sur la page en cours.
    pub blocked: u32,
    /// Site autorisé (NyxGuard coupé sur ce site).
    pub allowed: bool,
}

/// Libellé de l'entrée NyxGuard (comme Android).
pub fn guard_label(state: GuardState) -> String {
    if state.allowed {
        "Réactiver NyxGuard sur ce site".to_owned()
    } else {
        format!("Autoriser ce site ({} bloquée{})", state.blocked, if state.blocked > 1 { "s" } else { "" })
    }
}

/// Construit le menu pour l'onglet actif (`url` vide = aucun onglet) ;
/// `update` : libellé de l'entrée « Mettre à jour Nyx (vX) », si disponible ;
/// `guard` : NyxGuard sur cette page.
pub fn view(url: &str, zoom: f64, update: Option<String>, guard: GuardState) -> MenuView {
    let percent = zoom_percent(zoom);
    let inspect = can_inspect(url);
    let tab = !url.is_empty();
    let entry = |cmd, label: &'static str, enabled| MenuEntry { cmd, label: label.into(), enabled };
    let mut footer = vec![entry(MenuCmd::Settings, "Paramètres", true)];
    if let Some(label) = update {
        footer.push(MenuEntry { cmd: MenuCmd::Update, label: label.into(), enabled: true });
    }
    MenuView {
        tabs: Vec::new(),
        items: vec![
            entry(MenuCmd::ViewSource, "Voir le code source", inspect),
            entry(MenuCmd::Console, "Console (lecture seule)", inspect),
            MenuEntry { cmd: MenuCmd::AllowSite, label: guard_label(guard).into(), enabled: inspect },
            entry(MenuCmd::SendTab, "Envoyer à…", inspect),
        ],
        zoom: vec![
            entry(MenuCmd::ZoomOut, "−", tab && percent > ZOOM_STEPS[0]),
            entry(MenuCmd::ZoomReset, "100 %", tab && percent != 100),
            entry(MenuCmd::ZoomIn, "+", tab && percent < ZOOM_STEPS[ZOOM_STEPS.len() - 1]),
        ],
        zoom_percent: percent,
        footer,
    }
}

/// Groupe « Onglets » du menu (`can_reopen` : un onglet fermé peut revenir).
pub fn with_tab_entries(mut view: MenuView, can_reopen: bool) -> MenuView {
    let entry = |cmd, label: &'static str, enabled| MenuEntry { cmd, label: label.into(), enabled };
    view.tabs = vec![
        entry(MenuCmd::NewPrivateTab, "Nouvel onglet privé", true),
        entry(MenuCmd::ReopenClosed, "Rouvrir l'onglet fermé", can_reopen),
        entry(MenuCmd::TabGrid, "Vue des onglets", true),
    ];
    view
}

/// Entrée « Aide et diagnostic » du pied (après « Paramètres »).
pub fn help_entry() -> MenuEntry {
    MenuEntry { cmd: MenuCmd::Diagnostic, label: "Aide et diagnostic".into(), enabled: true }
}

// ── Contenu : mode lecture, accueil, sites assombris ────────────────────

/// Entrées « contenu » ajoutées après les outils de la page. `dark` :
/// `None` = assombrissement inactif (entrée absente), `Some(true)` = ce
/// site est assombri, `Some(false)` = exception « Ne pas assombrir ».
pub fn content_entries(url: &str, dark: Option<bool>) -> Vec<MenuEntry> {
    let web = can_inspect(url);
    let mut out = vec![
        MenuEntry { cmd: MenuCmd::Reader, label: "Mode lecture".into(), enabled: web },
        MenuEntry { cmd: MenuCmd::AddHome, label: "Ajouter à l'accueil".into(), enabled: web },
    ];
    if let (true, Some(on)) = (web, dark) {
        let label = if on { "Ne pas assombrir ce site" } else { "Assombrir ce site" };
        out.push(MenuEntry { cmd: MenuCmd::DarkSite, label: label.into(), enabled: true });
    }
    out
}

// ── Vidéo ───────────────────────────────────────────────────────────────

/// Entrée « Vidéo en incrustation » (pages web seulement).
pub fn media_entries(url: &str) -> Vec<MenuEntry> {
    vec![MenuEntry { cmd: MenuCmd::Pip, label: "Vidéo en incrustation".into(), enabled: can_inspect(url) }]
}

/// Hauteur logique du menu : [onglets + séparateur] + entrées + ligne zoom
/// + séparateur + pied.
pub fn height(view: &MenuView) -> f64 {
    let rows = view.tabs.len() + view.items.len() + 1 + view.footer.len();
    let seps = if view.tabs.is_empty() { 1.0 } else { 2.0 };
    PADDING + rows as f64 * ITEM_HEIGHT + seps * SEPARATOR_HEIGHT
}

/// Rectangle logique `(x, y, w, h)` du menu dans une fenêtre de largeur
/// `window_width`, sous la barre (`top`).
pub fn rect(view: &MenuView, window_width: f64, top: f64) -> (f64, f64, f64, f64) {
    let w = WIDTH.min(window_width);
    ((window_width - w - RIGHT_MARGIN).max(0.0), top, w, height(view))
}

/// Facteur WebView2 → pourcentage affiché (arrondi).
pub fn zoom_percent(factor: f64) -> u16 {
    if !factor.is_finite() || factor <= 0.0 {
        return 100;
    }
    (factor * 100.0).round().clamp(1.0, 1000.0) as u16
}

/// Nouveau facteur après la commande (`None` : pas une commande de zoom).
/// Palier suivant / précédent par rapport à la valeur courante (même si
/// elle n'est pas un palier, p. ex. après Ctrl+molette).
pub fn zoom_after(cmd: MenuCmd, factor: f64) -> Option<f64> {
    let current = zoom_percent(factor);
    let next = match cmd {
        MenuCmd::ZoomReset => 100,
        MenuCmd::ZoomIn => ZOOM_STEPS.iter().copied().find(|&s| s > current).unwrap_or(ZOOM_STEPS[ZOOM_STEPS.len() - 1]),
        MenuCmd::ZoomOut => ZOOM_STEPS.iter().rev().copied().find(|&s| s < current).unwrap_or(ZOOM_STEPS[0]),
        _ => return None,
    };
    Some(f64::from(next) / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_follow_the_page() {
        let web = view("https://example.com/a", 1.0, None, GuardState::default());
        assert!(web.items.iter().all(|e| e.enabled));
        assert_eq!(web.items[0].label, "Voir le code source");
        assert_eq!(web.items[1].label, "Console (lecture seule)");
        assert_eq!(web.footer, vec![MenuEntry { cmd: MenuCmd::Settings, label: "Paramètres".into(), enabled: true }]);
        let upd = view("https://example.com/a", 1.0, Some("Mettre à jour Nyx (v0.4.0)".into()), GuardState::default());
        assert_eq!(upd.footer.len(), 2);
        assert_eq!((upd.footer[1].cmd, upd.footer[1].label.as_ref()), (MenuCmd::Update, "Mettre à jour Nyx (v0.4.0)"));
        assert_eq!(height(&upd), height(&web) + ITEM_HEIGHT);
        // 100 % : seul le bouton « 100 % » est inactif.
        assert_eq!(web.zoom.iter().map(|e| e.enabled).collect::<Vec<_>>(), [true, false, true]);
        assert_eq!(web.zoom_percent, 100);

        for url in [nav::NEWTAB_URL, nav::SETTINGS_URL, "about:blank", "file:///C:/x.html", "data:text/html,x"] {
            assert!(view(url, 1.0, None, GuardState::default()).items.iter().all(|e| !e.enabled), "{url}");
        }
        let none = view("", 1.0, None, GuardState::default());
        assert!(none.zoom.iter().all(|e| !e.enabled));
        assert!(none.footer[0].enabled, "Paramètres toujours accessible");
        assert!(can_inspect("HTTP://LAN.local/"));
        // NyxGuard : compteur de la page, ou site déjà autorisé.
        assert_eq!(web.items[2].label, "Autoriser ce site (0 bloquée)");
        let g = |blocked, allowed| view("https://example.com/a", 1.0, None, GuardState { blocked, allowed });
        assert_eq!(g(12, false).items[2].label, "Autoriser ce site (12 bloquées)");
        assert_eq!((g(3, true).items[2].cmd, g(3, true).items[2].label.as_ref()), (MenuCmd::AllowSite, "Réactiver NyxGuard sur ce site"));
        assert!(!can_inspect("https://nyx.localhost/source?tab=1"));
    }

    #[test]
    fn zoom_bounds_disable_buttons() {
        let min = view("https://a.b/", 0.25, None, GuardState::default());
        assert_eq!(min.zoom.iter().map(|e| e.enabled).collect::<Vec<_>>(), [false, true, true]);
        let max = view("https://a.b/", 5.0, None, GuardState::default());
        assert_eq!(max.zoom.iter().map(|e| e.enabled).collect::<Vec<_>>(), [true, true, false]);
    }

    #[test]
    fn zoom_steps() {
        assert_eq!(zoom_after(MenuCmd::ZoomIn, 1.0), Some(1.1));
        assert_eq!(zoom_after(MenuCmd::ZoomOut, 1.0), Some(0.9));
        assert_eq!(zoom_after(MenuCmd::ZoomReset, 2.5), Some(1.0));
        // Valeur hors palier (Ctrl+molette) : palier voisin.
        assert_eq!(zoom_after(MenuCmd::ZoomIn, 1.04), Some(1.1));
        assert_eq!(zoom_after(MenuCmd::ZoomOut, 1.04), Some(1.0));
        // Bornes.
        assert_eq!(zoom_after(MenuCmd::ZoomIn, 5.0), Some(5.0));
        assert_eq!(zoom_after(MenuCmd::ZoomOut, 0.25), Some(0.25));
        assert_eq!(zoom_after(MenuCmd::Settings, 1.0), None);
        assert_eq!(zoom_percent(f64::NAN), 100);
        assert_eq!(zoom_percent(0.0), 100);
        assert_eq!(zoom_percent(1.249_999), 125);
        assert!(MenuCmd::ZoomIn.keeps_open() && !MenuCmd::ViewSource.keeps_open() && !MenuCmd::AllowSite.keeps_open());
        assert_eq!(serde_json::from_str::<MenuCmd>(r#""allowSite""#).ok(), Some(MenuCmd::AllowSite));
    }

    #[test]
    fn content_entries_follow_the_page() {
        let web = content_entries("https://exemple.fr/a", None);
        assert_eq!(web.iter().map(|e| (e.cmd, e.enabled)).collect::<Vec<_>>(), [(MenuCmd::Reader, true), (MenuCmd::AddHome, true)]);
        assert_eq!(content_entries("https://exemple.fr/a", Some(true))[2].label, "Ne pas assombrir ce site");
        assert_eq!(content_entries("https://exemple.fr/a", Some(false))[2].label, "Assombrir ce site");
        for url in ["", nav::NEWTAB_URL, "https://nyx.localhost/lecture?a=x", "about:blank"] {
            let e = content_entries(url, Some(true));
            assert_eq!(e.len(), 2, "{url}");
            assert!(e.iter().all(|e| !e.enabled), "{url}");
        }
        assert_eq!(serde_json::from_str::<MenuCmd>(r#""addHome""#).ok(), Some(MenuCmd::AddHome));
        assert!(!MenuCmd::Reader.keeps_open() && !MenuCmd::DarkSite.keeps_open());
        let mut v = view("https://a.b/", 1.0, None, GuardState::default());
        let base = height(&v);
        v.items.extend(content_entries("https://a.b/", Some(true)));
        assert_eq!(height(&v), base + 3.0 * ITEM_HEIGHT);
    }

    #[test]
    fn media_entry_follows_the_page() {
        let web = media_entries("https://video.example/watch");
        assert_eq!((web[0].cmd, web[0].label.as_ref(), web[0].enabled), (MenuCmd::Pip, "Vidéo en incrustation", true));
        assert!(!media_entries(nav::NEWTAB_URL)[0].enabled && !media_entries("")[0].enabled);
        assert_eq!(serde_json::from_str::<MenuCmd>(r#""pip""#).ok(), Some(MenuCmd::Pip));
        assert!(!MenuCmd::Pip.keeps_open());
    }

    #[test]
    fn geometry_matches_css() {
        let v = view("https://a.b/", 1.0, None, GuardState::default());
        // 4 entrées (dont « Envoyer à… ») + zoom + Paramètres.
        assert_eq!(height(&v), 12.0 + 6.0 * 32.0 + 9.0);
        assert_eq!(rect(&v, 1000.0, 80.0), (1000.0 - 248.0 - 8.0, 80.0, 248.0, height(&v)));
        assert_eq!(rect(&v, 100.0, 80.0).0, 0.0, "fenêtre étroite");
        let css = crate::chrome::CSS;
        for rule in ["width: 248px", "height: 32px", "height: 9px", "padding: 6px 0", "right: 8px"] {
            assert!(css.contains(rule), "chrome.css doit contenir « {rule} »");
        }
    }

    #[test]
    fn tab_group_on_top() {
        let base = view("https://a.b/", 1.0, None, GuardState::default());
        assert!(base.tabs.is_empty());
        let v = with_tab_entries(base.clone(), false);
        let cmds: Vec<MenuCmd> = v.tabs.iter().map(|e| e.cmd).collect();
        assert_eq!(cmds, [MenuCmd::NewPrivateTab, MenuCmd::ReopenClosed, MenuCmd::TabGrid]);
        assert_eq!(v.tabs[0].label, "Nouvel onglet privé");
        assert_eq!(v.tabs[1].label, "Rouvrir l'onglet fermé");
        assert!(!v.tabs[1].enabled && with_tab_entries(base.clone(), true).tabs[1].enabled);
        assert_eq!(height(&v), height(&base) + 3.0 * ITEM_HEIGHT + SEPARATOR_HEIGHT);
        assert_eq!(serde_json::from_str::<MenuCmd>(r#""reopenClosed""#).ok(), Some(MenuCmd::ReopenClosed));
        assert!(!MenuCmd::TabGrid.keeps_open());
    }

    #[test]
    fn parses_and_serializes() {
        assert_eq!(serde_json::from_str::<MenuCmd>(r#""viewSource""#).ok(), Some(MenuCmd::ViewSource));
        assert!(serde_json::from_str::<MenuCmd>(r#""installApp""#).is_err());
        assert_eq!(serde_json::from_str::<MenuCmd>(r#""diagnostic""#).ok(), Some(MenuCmd::Diagnostic));
        assert!(!help_entry().cmd.keeps_open() && help_entry().label == "Aide et diagnostic");
        let js = crate::ipc::js_literal(&view("https://a.b/", 1.0, None, GuardState::default()));
        assert!(js.contains(r#""zoomPercent":100"#) && js.contains(r#""cmd":"zoomIn""#), "{js}");
    }
}
