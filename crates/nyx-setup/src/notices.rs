//! Textes des boîtes de Windows de l'installateur — dernier recours, quand
//! sa propre fenêtre (page `ui/setup.html`) ne peut pas s'ouvrir ou avant
//! qu'elle existe. Même ton que les bulles de Nyx : une phrase sur ce qui
//! s'est passé, une phrase qui dit quoi faire, le détail technique en fin
//! (« Pour les techs : … »), jamais en tête. Pur, testé partout.

/// Ajoute le détail technique en fin de message (rien s'il est vide).
fn with_tech(text: &str, detail: &str) -> String {
    let detail = detail.trim();
    if detail.is_empty() {
        text.to_owned()
    } else {
        format!("{text}\n\nPour les techs : {detail}")
    }
}

/// Ligne de commande non comprise.
pub fn bad_arguments(detail: &str) -> String {
    with_tech(
        "Cette façon de lancer l'installation n'est pas comprise.\n\nLance simplement Nyx-Setup.exe d'un double-clic.",
        detail,
    )
}

/// `%LOCALAPPDATA%` absent.
pub fn no_local_app_data() -> String {
    with_tech(
        "Nyx ne trouve pas le dossier de ton compte Windows où s'installer.\n\n\
         Redémarre l'ordinateur, puis relance l'installation.",
        "%LOCALAPPDATA% introuvable",
    )
}

/// Fenêtre impossible à l'installation : installer quand même ? (Oui / Non)
pub fn window_failed_ask(detail: &str) -> String {
    with_tech(
        "La fenêtre de l'installation ne peut pas s'ouvrir : il manque sans doute une pièce à Windows, \
         le moteur web WebView2.\n\n\
         Nyx peut s'installer quand même, avec les réglages habituels. On y va ?",
        detail,
    )
}

/// Fenêtre impossible (désinstallation, ou installation refusée).
pub fn window_failed(detail: &str) -> String {
    with_tech("La fenêtre de l'installation ne peut pas s'ouvrir.\n\nRedémarre l'ordinateur, puis réessaie.", detail)
}

/// Installé sans fenêtre.
pub const INSTALLED: &str = "Nyx est installé. Tu le trouveras dans le menu Démarrer et sur le Bureau.\n\n\
     S'il manque le moteur web de Windows (WebView2), Nyx te proposera de l'installer en l'ouvrant.";

/// Échec sans fenêtre (`uninstall` : désinstallation).
pub fn failed(uninstall: bool, detail: &str) -> String {
    let text = if uninstall {
        "La désinstallation n'a pas pu aller au bout. Tes données ne sont pas touchées : réessaie dans un instant."
    } else {
        "L'installation n'a pas pu aller au bout. Rien n'est abîmé : réessaie dans un instant."
    };
    with_tech(text, detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_comes_last() {
        let t = bad_arguments("option inconnue : --x");
        assert!(t.starts_with("Cette façon") && t.ends_with("Pour les techs : option inconnue : --x"), "{t}");
        assert!(!window_failed("  ").contains("Pour les techs"));
        assert!(window_failed_ask("WebView2 : 0x80070002").ends_with("Pour les techs : WebView2 : 0x80070002"));
        assert!(failed(true, "e").starts_with("La désinstallation") && failed(false, "e").starts_with("L'installation"));
        assert!(no_local_app_data().ends_with("%LOCALAPPDATA% introuvable"));
        // Rien de technique en tête.
        for t in [bad_arguments("x"), no_local_app_data(), window_failed_ask("x"), window_failed("x"), failed(false, "x"), INSTALLED.into()] {
            let head = t.split("Pour les techs").next().unwrap_or_default();
            assert!(!head.contains("0x") && !head.contains('%'), "{t}");
        }
    }
}
