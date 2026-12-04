//! Économie de données — « images chargées au clic » (au toucher sur
//! Android). Politique pure, partagée : Windows l'applique telle quelle
//! (`nyx-win`, filtre `WebResourceRequested`) ; Android suit les mêmes
//! règles dans `DataSaver.kt`.
//!
//! Page « économe » : décidé à chaque navigation principale (réglage
//! actif). Alors les images reçoivent une réponse vide, sauf celles que
//! l'utilisateur a cliquées : `assets/datasaver/datasaver.js` (début de
//! document, tous les cadres) pose un cadre à la place de chaque image
//! refusée, un clic envoie `{t:'img', u, id}`, Nyx autorise CETTE adresse
//! pour l'onglet et répond `{t:'ok', id}`, la page recharge l'image.
//! Protocole du script : `{t:'hello'}` → `{t:'state', on}`.

use std::collections::HashSet;

use serde_json::json;

use crate::url;

/// Images autorisées au plus par page (au-delà, l'ensemble repart à zéro).
pub const MAX_ALLOWED: usize = 512;
/// Message du script lu au plus.
pub const MAX_MESSAGE: usize = 8192;
/// Adresse d'image acceptée au plus.
pub const MAX_URL: usize = 4096;

/// Requête d'image ? (`Sec-Fetch-Dest: image`, ou `Accept: image/…` sans
/// destination connue — règle d'Android.)
pub fn is_image(dest: &str, accept: &str) -> bool {
    dest.eq_ignore_ascii_case("image")
        || (dest.is_empty() && accept.get(..6).is_some_and(|a| a.eq_ignore_ascii_case("image/")))
}

fn is_http(u: &str) -> bool {
    matches!(url::scheme_of(u).as_deref(), Some("http" | "https"))
}

/// État d'un onglet : page économe ou non, images cliquées sur la page.
#[derive(Debug, Default)]
pub struct PageState {
    active: bool,
    allowed: HashSet<String>,
}

impl PageState {
    /// Nouvelle navigation principale : économe si le réglage est voulu.
    pub fn new_page(&mut self, wanted: bool) {
        self.active = wanted;
        self.allowed.clear();
    }

    /// Réglage coupé : les images demandées ensuite passent aussitôt.
    pub fn disable(&mut self) {
        self.active = false;
    }

    pub fn active(&self) -> bool {
        self.active
    }

    /// `true` : refuser cette requête (image http(s) d'une page économe,
    /// jamais cliquée).
    pub fn blocks(&self, target: &str, image: bool) -> bool {
        self.active && image && is_http(target) && !self.allowed.contains(target)
    }

    /// Message du script de page ; réponse à rendre au cadre émetteur.
    pub fn message(&mut self, data: &str) -> Option<String> {
        if data.len() > MAX_MESSAGE {
            return None;
        }
        let msg: serde_json::Value = serde_json::from_str(data).ok()?;
        match msg.get("t")?.as_str()? {
            "hello" => Some(json!({"t": "state", "on": self.active}).to_string()),
            "img" => {
                let u = msg.get("u")?.as_str()?;
                if u.len() > MAX_URL || !is_http(u) {
                    return None;
                }
                // Clic de l'utilisateur : n'autorise qu'un chargement que la
                // page aurait fait sans le réglage. Ensemble borné.
                if self.allowed.len() >= MAX_ALLOWED {
                    self.allowed.clear();
                }
                self.allowed.insert(u.to_owned());
                let id = msg.get("id").and_then(serde_json::Value::as_u64).unwrap_or(0);
                Some(json!({"t": "ok", "id": id}).to_string())
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_only_on_saving_pages() {
        let mut p = PageState::default();
        let img = "https://cdn.example/a.jpg";
        assert!(!p.blocks(img, true), "réglage coupé");
        p.new_page(true);
        assert!(p.active());
        assert!(p.blocks(img, true));
        assert!(!p.blocks("https://cdn.example/app.js", false), "pas une image");
        assert!(!p.blocks("data:image/png;base64,AA", true), "data: : aucun réseau");
        // Clic : cette adresse seulement.
        assert_eq!(p.message(&format!(r#"{{"t":"img","u":"{img}","id":7}}"#)).as_deref(), Some(r#"{"id":7,"t":"ok"}"#));
        assert!(!p.blocks(img, true));
        assert!(p.blocks("https://cdn.example/b.jpg", true));
        // Page suivante : tout recommence.
        p.new_page(true);
        assert!(p.blocks(img, true));
        p.disable();
        assert!(!p.blocks(img, true));
        p.new_page(false);
        assert!(!p.blocks(img, true));
    }

    #[test]
    fn script_protocol() {
        let mut p = PageState::default();
        assert_eq!(p.message(r#"{"t":"hello"}"#).as_deref(), Some(r#"{"on":false,"t":"state"}"#));
        p.new_page(true);
        assert_eq!(p.message(r#"{"t":"hello"}"#).as_deref(), Some(r#"{"on":true,"t":"state"}"#));
        assert_eq!(p.message(r#"{"t":"img","u":"javascript:alert(1)","id":1}"#), None);
        assert_eq!(p.message(&format!(r#"{{"t":"img","u":"https://a.example/{}","id":1}}"#, "x".repeat(MAX_URL))), None);
        assert_eq!(p.message("pas du json"), None);
        assert_eq!(p.message(r#"{"t":"eval"}"#), None);
        assert_eq!(p.message(&"x".repeat(MAX_MESSAGE + 1)), None);
        for i in 0..MAX_ALLOWED + 3 {
            p.message(&format!(r#"{{"t":"img","u":"https://a.example/{i}.png","id":{i}}}"#));
        }
        assert!(p.allowed.len() <= MAX_ALLOWED, "borné");
    }

    #[test]
    fn image_requests() {
        assert!(is_image("image", ""));
        assert!(is_image("IMAGE", "text/html"));
        assert!(is_image("", "image/avif,image/webp,*/*"));
        assert!(!is_image("script", "image/png"));
        assert!(!is_image("", "text/css"));
        assert!(!is_image("", ""));
    }
}
