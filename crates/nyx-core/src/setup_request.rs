//! Demande de premier lancement laissée par l'installateur Windows
//! (`Nyx-Setup.exe`) et consommée une seule fois par Nyx.
//!
//! L'installateur ne lit jamais les données des autres navigateurs ni le
//! coffre : il écrit seulement les choix de l'écran « Tes options » qui
//! relèvent de Nyx lui-même, dans `%LOCALAPPDATA%\Nyx\premier-lancement.txt` :
//!
//! ```text
//! # Nyx-Setup : choix de l'installation, lus puis supprimés par Nyx.
//! maj_auto=0
//! import=chrome,edge
//! ```
//!
//! - `maj_auto` : mises à jour automatiques (`0` = coupées ; absent = on
//!   garde le réglage du coffre, actif par défaut) ;
//! - `import` : navigateurs du catalogue (`import::browsers`) dont Nyx
//!   propose l'import (favoris, historique, guide des mots de passe) dès
//!   que le coffre est ouvert.
//!
//! Format `clé=valeur` tolérant : lignes inconnues ignorées, identifiants
//! filtrés (jamais un chemin), taille bornée.

/// Nom du fichier, dans `%LOCALAPPDATA%\Nyx`.
pub const FILE_NAME: &str = "premier-lancement.txt";
/// Taille maximale lue (un fichier plus gros est ignoré).
pub const MAX_BYTES: u64 = 4096;
/// Navigateurs demandés gardés au plus.
pub const MAX_BROWSERS: usize = 16;

/// Choix transmis par l'installateur.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    /// `Some(false)` : couper les mises à jour automatiques.
    pub auto_update: Option<bool>,
    /// Identifiants du catalogue des navigateurs (`chrome`, `edge`…).
    pub import: Vec<String>,
}

impl Request {
    /// Rien à transmettre : l'installateur n'écrit alors aucun fichier.
    pub fn is_empty(&self) -> bool {
        self.auto_update.is_none() && self.import.is_empty()
    }

    /// Texte du fichier.
    pub fn render(&self) -> String {
        let mut out = String::from("# Nyx-Setup : choix de l'installation, lus puis supprimés par Nyx.\n");
        if let Some(on) = self.auto_update {
            out.push_str(if on { "maj_auto=1\n" } else { "maj_auto=0\n" });
        }
        if !self.import.is_empty() {
            out.push_str("import=");
            out.push_str(&self.import.join(","));
            out.push('\n');
        }
        out
    }

    /// Lecture tolérante (cf. module).
    pub fn parse(text: &str) -> Self {
        let mut req = Request::default();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            match key.trim() {
                "maj_auto" => match value.trim() {
                    "0" => req.auto_update = Some(false),
                    "1" => req.auto_update = Some(true),
                    _ => {}
                },
                "import" => {
                    for id in value.split(',').map(str::trim) {
                        if is_browser_id(id) && !req.import.iter().any(|x| x == id) && req.import.len() < MAX_BROWSERS {
                            req.import.push(id.to_owned());
                        }
                    }
                }
                _ => {}
            }
        }
        req
    }
}

/// Identifiant de navigateur acceptable : `[a-z0-9-]{1,32}`.
pub fn is_browser_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour() {
        let req = Request { auto_update: Some(false), import: vec!["chrome".into(), "opera-gx".into()] };
        assert_eq!(Request::parse(&req.render()), req);
        let on = Request { auto_update: Some(true), import: vec![] };
        assert_eq!(Request::parse(&on.render()), on);
        assert!(Request::default().is_empty());
        assert!(!on.is_empty());
        assert!(!Request::default().render().contains('='));
    }

    #[test]
    fn lecture_tolerante() {
        let req = Request::parse(
            "# commentaire\r\nmaj_auto = 0\r\ninconnu=1\nimport= chrome, ../x ,Edge,chrome,,firefox\nsans égal\n",
        );
        assert_eq!(req.auto_update, Some(false));
        assert_eq!(req.import, ["chrome", "firefox"]);
        assert_eq!(Request::parse("maj_auto=oui").auto_update, None);
        assert_eq!(Request::parse(""), Request::default());
    }

    #[test]
    fn identifiants_bornes() {
        assert!(is_browser_id("opera-gx") && is_browser_id("chrome"));
        for bad in ["", "Chrome", "a/b", "a\\b", "..", "é", &"x".repeat(33)] {
            assert!(!is_browser_id(bad), "{bad}");
        }
        let many: Vec<String> = (0..40).map(|i| format!("b{i}")).collect();
        assert_eq!(Request::parse(&format!("import={}", many.join(","))).import.len(), MAX_BROWSERS);
    }
}
