//! Vidéo et son sous Windows — pur, testé sur l'hôte.
//!
//! • Arguments du runtime ([`BROWSER_ARGS`]) : lecture automatique avec le
//!   son seulement après une interaction avec la page (comme Android,
//!   `mediaPlaybackRequiresUserGesture`) ; touches multimédia du clavier et
//!   commandes multimédia de Windows (SMTC, Media Session API) gérées par
//!   Chromium.
//! • Plein écran HTML : `webview2` relaie `ContainsFullScreenElementChanged`,
//!   `app::guard` retire le chrome et passe la fenêtre en plein écran ;
//!   Échap en sort ([`EXIT_FULLSCREEN`]).
//! • Son en arrière-plan : rien ne suspend un onglet (aucun `TrySuspend`),
//!   fenêtre réduite comprise.
//!
//! « Vidéo en incrustation » (picture-in-picture) : WebView2 (Chromium)
//! prend en charge l'API standard
//! `HTMLVideoElement.requestPictureInPicture()` : fenêtre flottante
//! toujours au premier plan, gérée par le runtime. Nyx n'ajoute qu'une
//! commande (menu ⋮) qui exécute [`SCRIPT`] dans le cadre principal de
//! l'onglet ; [`CHECK`] relit le résultat peu après (la demande est
//! asynchrone) pour un message bref. Vidéo dans une iframe d'un autre
//! site : hors d'atteinte (son propre bouton d'incrustation reste
//! utilisable).

use std::time::Duration;

/// Arguments communs à TOUTES les WebView (même dossier de données ⇒
/// arguments identiques obligatoires). wry désactive SmartScreen par
/// défaut : on le réactive en ne reprenant que ses autres retraits.
/// `HardwareMediaKeyHandling` : touches multimédia et SMTC (Windows) ;
/// `document-user-activation-required` : son automatique seulement après
/// une interaction avec la page (une vidéo muette peut démarrer seule).
/// `EncryptedClientHello`, `UseDnsHttpsSvcb*` : nom du site caché dans la
/// connexion, comme Chrome (cf. `crate::dns`, même liste).
pub const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI \
                                --enable-features=HardwareMediaKeyHandling,EncryptedClientHello,UseDnsHttpsSvcb,UseDnsHttpsSvcbAlpn \
                                --autoplay-policy=document-user-activation-required";

/// Échap pendant le plein écran d'une vidéo (exécuté dans l'onglet).
pub const EXIT_FULLSCREEN: &str = "document.fullscreenElement&&document.exitFullscreen().catch(function(){})";

/// Script exécuté dans la page (rend `exit`, `unsupported`, `none`,
/// `asked` ou `error`).
pub const SCRIPT: &str = include_str!("pip.js");
/// État après la demande : `on`, `armed` (un clic dans la page la lancera)
/// ou `off`.
pub const CHECK: &str = "(function(){return document.pictureInPictureElement?'on':(window.__nyxPipArmed?'armed':'off')})()";
/// Délai avant [`CHECK`].
pub const CHECK_AFTER: Duration = Duration::from_millis(700);

/// Résultat d'ExecuteScript (JSON) → mot rendu par le script.
pub fn word(json: &str) -> String {
    serde_json::from_str::<String>(json).unwrap_or_default()
}

/// Message après [`SCRIPT`] ; `None` : demande en cours, relire avec [`CHECK`].
pub fn after_request(word: &str) -> Option<&'static str> {
    Some(match word {
        "asked" => return None,
        "exit" => "Incrustation fermée",
        "none" => "Aucune vidéo à incruster sur cette page",
        "unsupported" => "Incrustation indisponible sur cette page",
        _ => "Incrustation impossible",
    })
}

/// Message après [`CHECK`].
pub fn after_check(word: &str) -> &'static str {
    match word {
        "on" => "Vidéo en incrustation",
        "armed" => "Cliquez dans la page pour lancer l'incrustation",
        _ => "La page a refusé l'incrustation",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_messages() {
        assert_eq!(word("\"asked\""), "asked");
        assert_eq!(word("null"), "");
        assert_eq!(word("{}"), "");
        assert_eq!(after_request("asked"), None);
        assert_eq!(after_request("none"), Some("Aucune vidéo à incruster sur cette page"));
        assert_eq!(after_request(""), Some("Incrustation impossible"));
        assert_eq!(after_check("on"), "Vidéo en incrustation");
        assert_eq!(after_check("armed"), "Cliquez dans la page pour lancer l'incrustation");
        assert_eq!(after_check("off"), "La page a refusé l'incrustation");
    }

    #[test]
    fn runtime_arguments() {
        let args: Vec<&str> = BROWSER_ARGS.split_whitespace().collect();
        assert_eq!(
            args,
            [
                "--disable-features=msWebOOUI,msPdfOOUI",
                "--enable-features=HardwareMediaKeyHandling,EncryptedClientHello,UseDnsHttpsSvcb,UseDnsHttpsSvcbAlpn",
                "--autoplay-policy=document-user-activation-required",
            ]
        );
        assert!(!BROWSER_ARGS.contains("msSmartScreenProtection"), "SmartScreen actif");
        assert!(!BROWSER_ARGS.contains("MediaSession"), "Media Session jamais coupée");
    }

    #[test]
    fn script_is_an_expression_using_the_standard_api() {
        let s = SCRIPT.trim_end();
        assert!(s.ends_with("})()"), "ExecuteScript rend la valeur de la dernière expression");
        assert!(SCRIPT.contains("requestPictureInPicture()") && SCRIPT.contains("e.isTrusted"));
        assert!(SCRIPT.contains("removeAttribute('disablepictureinpicture')"));
        assert!(CHECK.starts_with("(function(){") && CHECK.ends_with("})()"));
    }
}
