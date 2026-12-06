//! Raccourcis clavier globaux — mapping pur touche virtuelle → action.
//!
//! Les touches arrivent de l'événement WebView2 `AcceleratorKeyPressed`
//! (chrome ET contenu) : une page web ne peut ni les voir ni les simuler.

/// Action déclenchée par un raccourci.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    NewTab,
    CloseTab,
    FocusUrl,
    NextTab,
    PrevTab,
    /// Ctrl+Maj+N : nouvel onglet privé.
    NewPrivateTab,
    /// Ctrl+Maj+T : rouvrir le dernier onglet fermé.
    ReopenClosed,
    /// Ctrl+Maj+A : vue des onglets (grille).
    TabGrid,
    /// Ctrl+J : page des téléchargements de Nyx (jamais le panneau d'Edge).
    Downloads,
    /// F9 : mode lecture (comme Edge / Firefox).
    Reader,
    /// Échap : sortie du plein écran d'une vidéo. Jamais retenue : la page
    /// (et WebView2) la reçoivent aussi.
    Escape,
}

impl Shortcut {
    /// La touche est retenue par Nyx (la page ne la voit pas).
    pub fn handled(self) -> bool {
        self != Self::Escape
    }
}

// Codes de touches virtuelles Win32 (`VK_*`).
const VK_TAB: u32 = 0x09;
const VK_ESCAPE: u32 = 0x1B;
const VK_PRIOR: u32 = 0x21; // Page préc.
const VK_NEXT: u32 = 0x22; // Page suiv.
const VK_F6: u32 = 0x75;
const VK_A: u32 = 0x41;
const VK_F9: u32 = 0x78;
const VK_J: u32 = 0x4A;
const VK_L: u32 = 0x4C;
const VK_N: u32 = 0x4E;
const VK_T: u32 = 0x54;
const VK_W: u32 = 0x57;

/// Raccourci correspondant à `vk` avec l'état des modificateurs, s'il y en a.
/// Alt n'est jamais combiné ici (Alt+← / Alt+→ restent gérés par WebView2).
pub fn shortcut(vk: u32, ctrl: bool, shift: bool) -> Option<Shortcut> {
    match (vk, ctrl, shift) {
        (VK_T, true, false) => Some(Shortcut::NewTab),
        (VK_W, true, false) => Some(Shortcut::CloseTab),
        (VK_L, true, false) | (VK_F6, false, false) => Some(Shortcut::FocusUrl),
        (VK_TAB, true, false) | (VK_NEXT, true, false) => Some(Shortcut::NextTab),
        (VK_TAB, true, true) | (VK_PRIOR, true, false) => Some(Shortcut::PrevTab),
        (VK_N, true, true) => Some(Shortcut::NewPrivateTab),
        (VK_T, true, true) => Some(Shortcut::ReopenClosed),
        (VK_A, true, true) => Some(Shortcut::TabGrid),
        (VK_J, true, false) => Some(Shortcut::Downloads),
        (VK_F9, false, false) => Some(Shortcut::Reader),
        (VK_ESCAPE, false, false) => Some(Shortcut::Escape),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_common_shortcuts() {
        assert_eq!(shortcut(VK_T, true, false), Some(Shortcut::NewTab));
        assert_eq!(shortcut(VK_W, true, false), Some(Shortcut::CloseTab));
        assert_eq!(shortcut(VK_L, true, false), Some(Shortcut::FocusUrl));
        assert_eq!(shortcut(VK_F6, false, false), Some(Shortcut::FocusUrl));
        assert_eq!(shortcut(VK_TAB, true, false), Some(Shortcut::NextTab));
        assert_eq!(shortcut(VK_TAB, true, true), Some(Shortcut::PrevTab));
        assert_eq!(shortcut(VK_NEXT, true, false), Some(Shortcut::NextTab));
        assert_eq!(shortcut(VK_PRIOR, true, false), Some(Shortcut::PrevTab));
        assert_eq!(shortcut(VK_N, true, true), Some(Shortcut::NewPrivateTab));
        assert_eq!(shortcut(VK_T, true, true), Some(Shortcut::ReopenClosed));
        assert_eq!(shortcut(VK_A, true, true), Some(Shortcut::TabGrid));
        assert_eq!(shortcut(VK_F9, false, false), Some(Shortcut::Reader));
        assert_eq!(shortcut(VK_J, true, false), Some(Shortcut::Downloads));
        assert_eq!(shortcut(VK_J, false, false), None);
        assert_eq!(shortcut(VK_F9, true, false), None);
        assert_eq!(shortcut(VK_ESCAPE, false, false), Some(Shortcut::Escape));
        assert!(!Shortcut::Escape.handled() && Shortcut::NewTab.handled());
    }

    #[test]
    fn leaves_other_keys_to_the_page() {
        assert_eq!(shortcut(VK_T, false, false), None, "simple frappe");
        assert_eq!(shortcut(VK_N, true, false), None, "Ctrl+N : laissé à la page");
        assert_eq!(shortcut(VK_A, true, false), None, "Ctrl+A : tout sélectionner");
        assert_eq!(shortcut(VK_TAB, false, false), None);
        assert_eq!(shortcut(0x43, true, false), None, "Ctrl+C");
    }
}
