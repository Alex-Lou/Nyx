//! « Assombrir les sites sans thème sombre » — modèle pur, testé sur l'hôte.
//!
//! Réglage `dark_websites` des Paramètres (coupé par défaut), actif
//! seulement quand la palette Nyx est sombre ; exception par site (menu ⋮
//! « Ne pas assombrir ce site », hôte sans `www.`, [`MAX_SITES`] au plus,
//! clé `local.` du coffre : chiffrée, jamais synchronisée).
//!
//! WebView2 n'a pas d'assombrissement algorithmique (contrairement à la
//! WebView d'Android). Deux étages :
//!  1. indice `color-scheme` : le profil WebView2 préfère déjà le sombre
//!     (`PreferredColorScheme` posé par wry, thème sombre de Nyx) — les
//!     sites qui ont un thème sombre l'affichent d'eux-mêmes ;
//!  2. pour les pages restées claires, [`SCRIPT`] en début de document
//!     (cadre principal seulement) : feuille de style construite
//!     (`adoptedStyleSheets`, hors CSP de la page) avec
//!     `html{filter:invert(.9) hue-rotate(180deg)}` et images, vidéos,
//!     canvas, cadres et objets ré-inversés. Posée tout de suite (pas
//!     d'éclair blanc), puis retirée au `DOMContentLoaded` / `load` si la
//!     page déclare un `color-scheme` sombre ou a un fond (ou un texte)
//!     calculé sombre. Deux vérifications par page, aucun travail par image.
//!
//! Limites (assumées, documentées dans `docs/reader.md`) : une page sombre
//! sans déclaration peut s'éclaircir un instant avant le premier contrôle ;
//! images de fond CSS (hors attribut `style`), dégradés et emoji restent
//! inversés ; contenu des cadres affiché tel quel (clair) ; les couleurs
//! inversées ne sont pas celles d'un vrai thème sombre ; un site qui pose
//! lui-même `filter` sur `html` est perturbé (→ exception).

use std::sync::RwLock;

/// Exceptions gardées au plus (les plus anciennes oubliées d'abord).
pub const MAX_SITES: usize = 500;
/// Clé du coffre (propre à l'appareil) : un hôte par ligne.
pub const SKIP_KEY: &str = "local.dark_skip";
/// Palette de Nyx sous Windows : toujours sombre (pas de palette claire ni
/// WuOS ici). Gardé explicite pour suivre la règle d'Android.
pub const PALETTE_DARK: bool = true;

/// Script de début de document (idempotent : réévalué sans effet double).
pub const SCRIPT: &str = include_str!("darken.js");

/// Retire l'assombrissement de la page affichée (exception, réglage coupé).
pub const UNDO_SCRIPT: &str = "(function(){var d=document;if(!d.adoptedStyleSheets)return;\
d.adoptedStyleSheets=d.adoptedStyleSheets.filter(function(s){try{return !(s.cssRules[0]&&s.cssRules[0].cssText.indexOf('--nyx-dark')>=0)}catch(e){return true}});\
window.__nyxDarkOff=1})()";

/// Hôte retenu pour les exceptions (http(s), minuscules, sans `www.`).
pub fn host_of(url: &str) -> Option<String> {
    if !crate::menu::can_inspect(url) {
        return None;
    }
    nyx_core::home_shortcuts::icon_key(url)
}

/// Sites exclus, du plus ancien au plus récent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sites(Vec<String>);

impl Sites {
    /// Valeur du coffre (un hôte par ligne) ; lignes invalides ignorées.
    pub fn parse(raw: &str) -> Self {
        let mut out: Vec<String> = Vec::new();
        for line in raw.lines() {
            let h = line.trim().to_ascii_lowercase();
            let ok = !h.is_empty()
                && h.len() <= 253
                && h.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':' | b'[' | b']'));
            if ok && !out.contains(&h) {
                out.push(h);
            }
        }
        let extra = out.len().saturating_sub(MAX_SITES);
        out.drain(..extra);
        Self(out)
    }

    pub fn to_value(&self) -> String {
        self.0.join("\n")
    }

    pub fn contains(&self, host: &str) -> bool {
        self.0.iter().any(|h| h == host)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Bascule l'exception de `host` ; `true` = désormais exclu.
    pub fn toggle(&mut self, host: &str) -> bool {
        if let Some(i) = self.0.iter().position(|h| h == host) {
            self.0.remove(i);
            return false;
        }
        self.0.push(host.to_owned());
        if self.0.len() > MAX_SITES {
            self.0.remove(0);
        }
        true
    }
}

/// Réglage effectif, lu par les gestionnaires WebView2 (thread UI) à
/// chaque navigation principale.
#[derive(Debug, Clone, Default)]
pub struct Config {
    pub enabled: bool,
    pub sites: Sites,
}

impl Config {
    /// Assombrissement voulu pour `url` (page web, réglage actif, palette
    /// sombre, site non exclu).
    pub fn wanted(&self, url: &str) -> bool {
        self.enabled && PALETTE_DARK && host_of(url).is_some_and(|h| !self.sites.contains(&h))
    }

    /// État affiché dans le menu ⋮ : `None` si sans objet.
    pub fn menu_state(&self, url: &str) -> Option<bool> {
        let host = host_of(url)?;
        (self.enabled && PALETTE_DARK).then(|| !self.sites.contains(&host))
    }
}

static CONFIG: RwLock<Option<Config>> = RwLock::new(None);

/// Remplace le réglage effectif (déverrouillage, Paramètres, exception).
pub fn set_config(config: Config) {
    if let Ok(mut c) = CONFIG.write() {
        *c = Some(config);
    }
}

/// Réglage effectif (coupé tant que le coffre n'a rien dit).
pub fn config() -> Config {
    CONFIG.read().ok().and_then(|c| c.clone()).unwrap_or_default()
}

/// Script à poser en début de document pour une navigation vers `url`.
pub fn script_for(url: &str) -> Option<String> {
    config().wanted(url).then(|| SCRIPT.to_owned())
}

/// Texte du toast après une bascule.
pub fn toggled_text(host: &str, skipped: bool) -> String {
    if skipped {
        format!("{host} ne sera plus assombri")
    } else {
        format!("{host} sera de nouveau assombri")
    }
}

/// Ligne « Assombrir les sites sans thème sombre » des Paramètres (case
/// `dark` du formulaire des réglages, `form="f"`).
pub fn settings_row(enabled: bool) -> String {
    let checked = if enabled { " checked" } else { "" };
    format!(
        "<div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">Assombrir les sites sans thème sombre</div>\
         <div class=\"row-desc\">Les pages claires sont inversées en sombre (images et vidéos gardent leurs couleurs). \
         Les sites qui ont leur propre thème sombre ne sont pas retouchés. Exception pour un site : menu ⋮ › « Ne pas assombrir ce site ».</div>\
         <div class=\"row-desc\">Approximation : WebView2 n'a pas d'assombrissement natif ; certaines pages peuvent mal le supporter.</div></div>\
         <label class=\"toggle\"><input type=\"checkbox\" form=\"f\" name=\"dark\" value=\"true\"{checked}><span class=\"slider\"></span></label></div>"
    )
}

/// « Oublier les exceptions » (hors formulaire), vide sans exception.
pub fn forget_row(skipped: usize) -> String {
    let label = match skipped {
        0 => return String::new(),
        1 => "Oublier l'exception (1 site)".to_owned(),
        n => format!("Oublier les exceptions ({n} sites)"),
    };
    format!(
        "<div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">Sites jamais assombris</div>\
         <div class=\"row-desc\">Exceptions choisies depuis le menu ⋮, propres à ce PC.</div></div>\
         <button type=\"button\" class=\"preset\" data-action=\"nyx://confort/assombrir/oublier\">{label}</button></div>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_parse_toggle_and_bound() {
        let mut s = Sites::parse("Exemple.fr\n\n<script>\nexemple.fr\nlan.local:8080\n");
        assert_eq!(s.to_value(), "exemple.fr\nlan.local:8080");
        assert!(!s.toggle("exemple.fr") && !s.contains("exemple.fr"));
        assert!(s.toggle("b.fr") && s.contains("b.fr"));
        let many: String = (0..MAX_SITES + 20).map(|i| format!("s{i}.fr\n")).collect();
        let mut big = Sites::parse(&many);
        assert_eq!(big.len(), MAX_SITES);
        assert!(!big.contains("s0.fr") && big.contains(&format!("s{}.fr", MAX_SITES + 19)), "les plus anciens partent");
        assert!(big.toggle("neuf.fr"));
        assert_eq!(big.len(), MAX_SITES);
        assert!(!big.contains("s20.fr"));
    }

    #[test]
    fn wanted_follows_setting_site_and_page() {
        let mut c = Config::default();
        assert!(!c.wanted("https://exemple.fr/"), "coupé par défaut");
        assert_eq!(c.menu_state("https://exemple.fr/"), None);
        c.enabled = true;
        assert!(c.wanted("https://www.exemple.fr/a"));
        assert_eq!(c.menu_state("https://exemple.fr/"), Some(true));
        c.sites.toggle("exemple.fr");
        assert!(!c.wanted("https://www.exemple.fr/a"));
        assert_eq!(c.menu_state("https://exemple.fr/"), Some(false));
        for url in ["", crate::nav::NEWTAB_URL, "https://nyx.localhost/lecture?a=1", "about:blank", "file:///C:/a.html"] {
            assert!(!c.wanted(url), "{url}");
            assert_eq!(c.menu_state(url), None, "{url}");
        }
    }

    #[test]
    fn global_config_and_script() {
        set_config(Config { enabled: true, sites: Sites::parse("skip.fr") });
        assert!(script_for("https://a.fr/").is_some());
        assert!(script_for("https://skip.fr/").is_none());
        set_config(Config::default());
        assert!(script_for("https://a.fr/").is_none());
        assert!(SCRIPT.contains("adoptedStyleSheets") && SCRIPT.contains("--nyx-dark"));
        assert!(SCRIPT.contains("invert(.9) hue-rotate(180deg)"));
        assert!(UNDO_SCRIPT.contains("--nyx-dark"));
        assert_eq!(toggled_text("a.fr", true), "a.fr ne sera plus assombri");
    }

    #[test]
    fn settings_rows_render() {
        assert!(settings_row(false).contains("name=\"dark\" value=\"true\"><span"));
        assert!(settings_row(true).contains("value=\"true\" checked"));
        assert_eq!(forget_row(0), "");
        assert!(forget_row(3).contains("Oublier les exceptions (3 sites)"));
        assert!(forget_row(1).contains("(1 site)"));
    }
}
