use crate::pages::tokens;
use nyx_core::newtab_assets;

const HTML: &str = include_str!("../../../../assets/newtab.html");

/// Page Nouvel onglet : jetons substitués et scripts des fonds animés
/// (liste blanche `nyx_core::newtab_assets`) recopiés en ligne — la page est
/// chargée par `load_html`, sans serveur pour `/newtab/*.js`.
/// Rendue une fois (contenu constant).
pub fn html() -> String {
    static PAGE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    PAGE.get_or_init(|| newtab_assets::inline_scripts(&HTML.replace("{{TOKENS}}", tokens::ROOT))).clone()
}

#[cfg(test)]
mod tests {
    #[test]
    fn scripts_inlined() {
        let h = super::html();
        assert!(!h.contains("{{TOKENS}}") && !h.contains("src=\"/newtab/"));
        assert!(h.contains("NyxNT.register") && h.contains("picker-bubble"));
    }
}
