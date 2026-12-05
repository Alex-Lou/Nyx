//! Pont minimal entre la page (`ui/setup.html`) et Rust.
//!
//! Page → Rust : `window.ipc.postMessage(JSON)` ([`In`], champs inconnus
//! refusés, taille bornée). Rust → page : `window.nyxSetup.recv(objet)`
//! ([`Out`], JSON sérialisé puis passé tel quel à `evaluate_script`).

use serde::{Deserialize, Serialize};

use crate::browsers::Browser;
use crate::plan::Options;

/// Taille maximale d'un message de la page.
pub const MAX_MESSAGE: usize = 4096;

/// Page de l'installateur (servie par `nyxsetup://localhost/`).
pub const PAGE: &str = include_str!("ui/setup.html");

/// Adresse de la page (protocole `nyxsetup`, schéma https côté WebView2).
pub const ORIGIN: &str = "https://nyxsetup.localhost/";

/// URL de la page elle-même (navigation et IPC n'acceptent qu'elle).
pub fn is_page(url: &str) -> bool {
    url.strip_prefix(ORIGIN).is_some_and(|rest| matches!(rest, "" | "index.html"))
}

/// Contenu servi pour ce chemin (`/` ou `/index.html`), sinon rien.
pub fn page_for(path: &str) -> Option<&'static str> {
    matches!(path, "" | "/" | "/index.html").then_some(PAGE)
}

/// Politique de contenu de la page : rien hors de la page elle-même.
pub const CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase", deny_unknown_fields)]
pub enum In {
    /// Page prête : Rust répond par [`Out::Init`].
    Ready,
    /// Barre de titre saisie : déplacer la fenêtre.
    Drag,
    /// ✕, Annuler, Fermer.
    Close,
    Install { options: Options },
    #[serde(rename_all = "camelCase")]
    Uninstall { keep_data: bool },
    /// « Ouvrir Nyx ».
    Launch,
}

impl In {
    pub fn parse(body: &str) -> Option<Self> {
        if body.len() > MAX_MESSAGE {
            return None;
        }
        serde_json::from_str(body).ok()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Out {
    #[serde(rename_all = "camelCase")]
    Init {
        /// `install` ou `uninstall`.
        mode: &'static str,
        version: String,
        size_mo: u64,
        upgrade: bool,
        browsers: Vec<Browser>,
        /// Erreur bloquante (installateur sans charge utile…).
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Progress { value: f32, step: String },
    Done,
    Error { message: String },
    /// Fenêtre réduite (`false`) ou de retour : la scène s'arrête / reprend.
    Visible { on: bool },
}

impl Out {
    /// Script passé à la page.
    pub fn script(&self) -> String {
        let json = serde_json::to_string(self).unwrap_or_else(|_| "null".into());
        format!("window.nyxSetup&&window.nyxSetup.recv({json})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_de_la_page() {
        assert_eq!(In::parse(r#"{"cmd":"ready"}"#), Some(In::Ready));
        assert_eq!(In::parse(r#"{"cmd":"drag"}"#), Some(In::Drag));
        assert_eq!(In::parse(r#"{"cmd":"uninstall","keepData":false}"#), Some(In::Uninstall { keep_data: false }));
        let install = In::parse(
            r#"{"cmd":"install","options":{"desktop":true,"startMenu":false,"autostart":false,"autoUpdate":true,"import":["chrome"]}}"#,
        );
        let Some(In::Install { options }) = install else { panic!("install") };
        assert!(!options.start_menu && options.import == ["chrome"]);
        for bad in [
            "",
            "{}",
            r#"{"cmd":"rm"}"#,
            r#"{"cmd":"uninstall","keepData":true,"x":1}"#,
            r#"{"cmd":"uninstall"}"#,
            r#"{"cmd":"install","options":{}}"#,
        ] {
            assert_eq!(In::parse(bad), None, "{bad}");
        }
        assert_eq!(In::parse(&format!(r#"{{"cmd":"ready","pad":"{}"}}"#, "x".repeat(MAX_MESSAGE))), None);
    }

    #[test]
    fn messages_vers_la_page() {
        let init = Out::Init {
            mode: "install",
            version: "0.18.0".into(),
            size_mo: 12,
            upgrade: false,
            browsers: vec![Browser { id: "edge", name: "Edge" }],
            error: None,
        };
        let v: serde_json::Value = serde_json::to_value(&init).expect("json");
        assert_eq!(
            v,
            serde_json::json!({"type":"init","mode":"install","version":"0.18.0","sizeMo":12,"upgrade":false,
                "browsers":[{"id":"edge","name":"Edge"}]})
        );
        let p = Out::Progress { value: 0.5, step: "a\"b');x(".into() }.script();
        let json = p
            .strip_prefix("window.nyxSetup&&window.nyxSetup.recv(")
            .and_then(|s| s.strip_suffix(')'))
            .expect("appel");
        let back: serde_json::Value = serde_json::from_str(json).expect("JSON valide, chaîne échappée");
        assert_eq!(back, serde_json::json!({"type":"progress","value":0.5,"step":"a\"b');x("}));
        assert_eq!(serde_json::to_value(Out::Done).expect("d"), serde_json::json!({"type":"done"}));
        assert_eq!(serde_json::to_value(Out::Visible { on: false }).expect("v"), serde_json::json!({"type":"visible","on":false}));
    }

    #[test]
    fn origine_unique() {
        assert!(is_page(ORIGIN) && is_page("https://nyxsetup.localhost/index.html"));
        for bad in [
            "https://nyxsetup.localhost.evil.com/",
            "https://nyxsetup.localhost/autre",
            "http://nyxsetup.localhost/",
            "about:blank",
            "https://example.com/",
        ] {
            assert!(!is_page(bad), "{bad}");
        }
        assert!(page_for("/").is_some() && page_for("/index.html").is_some());
        assert!(page_for("/../secret").is_none() && page_for("/x.js").is_none());
    }

    #[test]
    fn page_autonome() {
        // Aucune ressource extérieure (l'installateur n'utilise pas le réseau).
        for needle in ["http://", "https://", "fonts.googleapis", "<link"] {
            assert!(!PAGE.contains(needle), "{needle}");
        }
        assert!(PAGE.contains("window.nyxSetup={recv"));
        assert!(PAGE.contains("prefers-reduced-motion"));
    }
}
