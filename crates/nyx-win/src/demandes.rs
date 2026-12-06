//! Demandes des sites posées par Nyx, jamais par Edge — pur, testé sur
//! l'hôte.
//!
//! • Autorisations (`PermissionRequested`) : caméra, micro, position,
//!   notifications, lecture du presse-papiers, téléchargements multiples,
//!   fichiers → question de Nyx sous la barre (« Autoriser » / « Refuser »),
//!   jamais la bulle d'Edge. Réponse retenue pour l'origine le temps de la
//!   session (onglets normaux), jamais écrite dans le profil WebView2 :
//!   rien n'est accordé pour toujours dans le dos de la personne. Capteurs,
//!   MIDI, polices locales, gestion des fenêtres : refusés sans question
//!   (`content::permission`) ; lecture automatique et contenus protégés :
//!   comportement du moteur, sans aucune bulle.
//! • Identifiant demandé par un site (authentification HTTP « basique ») :
//!   question de Nyx avec deux champs, jamais la fenêtre de connexion
//!   d'Edge.
//! • Application externe (`mailto:`, `ms-…` lancés depuis un cadre) :
//!   toujours refusée par Nyx, comme depuis la page elle-même
//!   (`nyx_core::security`), avec une petite info au lieu de la boîte
//!   « Ouvrir cette application ? » d'Edge.
//! • Notifications d'un site autorisé : petite info de Nyx, jamais la
//!   notification « Microsoft Edge WebView2 » de Windows.

/// Autorisation qui donne lieu à une question de Nyx.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ask {
    Camera,
    Microphone,
    Geolocation,
    Notifications,
    ClipboardRead,
    Downloads,
    Files,
}

/// `COREWEBVIEW2_PERMISSION_KIND` → question de Nyx ; `None` : décision
/// du moteur ou de `content::permission`, sans bulle.
pub fn ask_of(kind: i32) -> Option<Ask> {
    Some(match kind {
        1 => Ask::Microphone,
        2 => Ask::Camera,
        3 => Ask::Geolocation,
        4 => Ask::Notifications,
        6 => Ask::ClipboardRead,
        7 => Ask::Downloads,
        8 => Ask::Files,
        _ => return None,
    })
}

/// Domaine montré (jamais le chemin) ; « Ce site » s'il n'y en a pas.
fn shown_host(uri: &str) -> String {
    nyx_core::url::host_of(uri).map(|h| h.into_owned()).filter(|h| !h.is_empty()).unwrap_or_else(|| "Ce site".into())
}

/// Question d'une autorisation.
pub fn permission_text(ask: Ask, uri: &str) -> String {
    let what = match ask {
        Ask::Camera => "utiliser ta caméra",
        Ask::Microphone => "utiliser ton micro",
        Ask::Geolocation => "connaître ta position",
        Ask::Notifications => "t'envoyer des notifications",
        Ask::ClipboardRead => "lire ce que tu as copié",
        Ask::Downloads => "télécharger plusieurs fichiers",
        Ask::Files => "modifier des fichiers de ton PC",
    };
    format!("{} veut {what}.", shown_host(uri))
}

/// Libellés des boutons d'une autorisation.
pub const ALLOW: &str = "Autoriser";
pub const DENY: &str = "Refuser";

/// Question de l'identifiant demandé par un site.
pub fn login_text(uri: &str) -> String {
    format!("{} demande un identifiant et un mot de passe.", shown_host(uri))
}

/// Libellé du bouton de connexion.
pub const SIGN_IN: &str = "Se connecter";
/// Identifiant / mot de passe envoyés au site au plus (caractères).
pub const MAX_LOGIN: usize = 1024;

/// Petite info quand un site voulait ouvrir une application du PC.
pub fn external_text(origin: &str) -> String {
    format!("{} voulait ouvrir une application de ton PC : Nyx l'en a empêché.", shown_host(origin))
}

/// Notification d'un site : `(titre, texte)` bornés pour la petite info.
pub fn notification(origin: &str, title: &str, body: &str) -> (String, String) {
    let clip = |s: &str, n: usize| -> String {
        let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
        if one.chars().count() > n { format!("{}…", one.chars().take(n).collect::<String>()) } else { one }
    };
    let title = clip(title, 80);
    let body = clip(body, 200);
    let host = shown_host(origin);
    let title = if title.is_empty() { host } else { format!("{host} · {title}") };
    (title, body)
}

/// Origine retenue pour la mémoire de session (`None` : rien à retenir).
pub fn memory_key(uri: &str) -> Option<String> {
    nyx_core::url::origin_of(uri).filter(|o| !o.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_only_for_what_matters() {
        assert_eq!(ask_of(2), Some(Ask::Camera));
        assert_eq!(ask_of(1), Some(Ask::Microphone));
        assert_eq!(ask_of(3), Some(Ask::Geolocation));
        assert_eq!(ask_of(4), Some(Ask::Notifications));
        assert_eq!(ask_of(6), Some(Ask::ClipboardRead));
        assert_eq!(ask_of(7), Some(Ask::Downloads));
        assert_eq!(ask_of(8), Some(Ask::Files));
        // Inconnu (contenus protégés), capteurs, lecture auto, polices,
        // MIDI, fenêtres : jamais de bulle.
        for k in [0, 5, 9, 10, 11, 12, 99] {
            assert_eq!(ask_of(k), None, "{k}");
        }
    }

    #[test]
    fn texts_show_the_domain_only() {
        assert_eq!(permission_text(Ask::Camera, "https://visio.example/salle/42?x=1"), "visio.example veut utiliser ta caméra.");
        assert_eq!(permission_text(Ask::Notifications, ""), "Ce site veut t'envoyer des notifications.");
        assert_eq!(login_text("https://nas.example/admin"), "nas.example demande un identifiant et un mot de passe.");
        assert!(external_text("https://a.example").starts_with("a.example voulait ouvrir une application"));
        assert_eq!(memory_key("https://visio.example/salle").as_deref(), Some("https://visio.example"));
        assert_eq!(memory_key("pas une adresse"), None);
    }

    #[test]
    fn notifications_are_bounded() {
        let (t, b) = notification("https://chat.example", "Nouveau\nmessage", &"x".repeat(500));
        assert_eq!(t, "chat.example · Nouveau message");
        assert_eq!(b.chars().count(), 201);
        assert_eq!(notification("https://chat.example", "", "Salut").0, "chat.example");
    }
}
