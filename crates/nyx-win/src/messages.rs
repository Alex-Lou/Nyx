//! Messages de Nyx — pur, testé sur l'hôte.
//!
//! Tout ce que Nyx dit à la personne passe par une bulle de verre de nuit
//! dans le chrome (`chrome/messages.js`) : une phrase sur ce qui s'est
//! passé, une phrase qui rassure ou dit quoi faire, un gros bouton ; le
//! détail technique reste replié sous « Détails pour les techs ».
//!
//! • [`Bubble`] : zone que la bulle occupe, annoncée par le chrome ; la
//!   coquille agrandit le chrome et le découpe à cette zone (comme pour le
//!   menu ⋮) ;
//! • scripts des bulles (plantage du lancement précédent, fermeture évitée,
//!   petite info avec détails) — JSON échappé par `ipc::js_literal` ;
//! • textes des boîtes natives de dernier recours (avant toute fenêtre :
//!   moteur web absent, démarrage impossible), dans le même ton.

use serde::Serialize;

use crate::ipc::js_literal;

/// Zone du chrome occupée par une bulle, en pixels CSS (= logiques).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bubble {
    /// Bulle modale : voile sur toute la fenêtre.
    Full,
    /// Bulle flottante (petite info) : ce rectangle seulement.
    Rect { x: f64, y: f64, w: f64, h: f64 },
}

impl Bubble {
    /// Zone annoncée par le chrome (`bubble`), bornée à la fenêtre
    /// `width` × `height`. `None` : plus aucune bulle.
    pub fn from_msg(full: bool, x: u32, y: u32, w: u32, h: u32, width: f64, height: f64) -> Option<Self> {
        if full {
            return Some(Self::Full);
        }
        let (x, y) = (f64::from(x).min(width), f64::from(y).min(height));
        let (w, h) = (f64::from(w).min(width - x), f64::from(h).min(height - y));
        (w >= 1.0 && h >= 1.0).then_some(Self::Rect { x, y, w, h })
    }

    /// Rectangle à garder visible dans une fenêtre `width` × `height`.
    pub fn rect(self, width: f64, height: f64) -> (f64, f64, f64, f64) {
        match self {
            Self::Full => (0.0, 0.0, width, height),
            Self::Rect { x, y, w, h } => (x, y, w, h),
        }
    }
}

/// Bulle « Nyx s'est fermé brusquement la dernière fois ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CrashView {
    /// Rapport du lancement précédent (sans adresse visitée).
    pub report: String,
    /// Des onglets ont été gardés en sommeil : « Rouvrir mes onglets ».
    pub sleeping: bool,
}

/// Script de la bulle de plantage.
pub fn crash_script(view: &CrashView) -> String {
    format!("window.nyxMessages&&window.nyxMessages.crash({})", js_literal(view))
}

/// Petite info en bulle : `title` (peut être vide), `text`, `details`
/// repliés (vide : aucun).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToastView<'a> {
    pub title: &'a str,
    pub text: &'a str,
    pub details: &'a str,
}

/// Script d'une petite info en bulle.
pub fn toast_script(view: &ToastView<'_>) -> String {
    format!("window.nyxMessages&&window.nyxMessages.toast({})", js_literal(view))
}

/// Bulle « Nyx a évité une fermeture » (panique rattrapée).
pub fn recovered_script(details: &str) -> String {
    format!("window.nyxMessages&&window.nyxMessages.recovered({})", js_literal(details))
}

/// Détails d'une panique rattrapée : version, message et emplacement (déjà
/// sans adresse), dernières étapes.
pub fn recovered_details(version: &str, what: &str, trail: &str) -> String {
    let what = if what.trim().is_empty() { "(cause inconnue)" } else { what.trim() };
    format!("version : {}\ncause : panique de Nyx, rattrapée\n  {what}\n{trail}", version.trim()).trim_end().to_owned()
}

/// Rapport lisible : l'horodatage Unix devient une date en français
/// (« quand : 6 déc. 2026, 13:42 »), le reste est gardé tel quel.
pub fn readable_report(report: &str) -> String {
    report
        .lines()
        .map(|line| match line.strip_prefix("horodatage (unix) : ").and_then(|v| v.trim().parse::<i64>().ok()) {
            Some(secs) => format!("quand : {}", date_fr(secs)),
            None => line.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// « 6 déc. 2026, 13:42 » (heure locale).
fn date_fr(secs: i64) -> String {
    use chrono::{Datelike, TimeZone, Timelike};
    const MONTHS: [&str; 12] =
        ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
    match chrono::Local.timestamp_opt(secs, 0).single() {
        Some(t) => format!(
            "{} {} {}, {:02}:{:02}",
            t.day(),
            MONTHS[t.month0() as usize % 12],
            t.year(),
            t.hour(),
            t.minute()
        ),
        None => format!("{secs} (unix)"),
    }
}

// ── Boîtes natives de dernier recours (aucune fenêtre possible) ─────────

/// Page officielle de Microsoft : installateur du moteur web WebView2.
pub const WEBVIEW2_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

/// Moteur web absent (Oui = ouvrir la page de Microsoft).
pub const WEBVIEW2_MISSING: &str = "Il manque une pièce à Windows : le moteur web WebView2.\n\n\
     Nyx en a besoin pour afficher les pages. Il s'installe en une minute, gratuitement, depuis Microsoft.\n\n\
     Ouvrir la page de Microsoft pour l'installer ?";

/// Démarrage impossible pour une autre raison ; `err` en fin, pour les techs.
pub fn startup_failed_text(err: &str) -> String {
    format!(
        "Nyx n'a pas pu s'ouvrir.\n\n\
         Tes onglets, favoris et mots de passe ne sont pas touchés. Redémarre l'ordinateur puis relance Nyx. \
         Si ça recommence, envoie la ligne ci-dessous à Cybwu.\n\n\
         Pour les techs : {err}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bubble_is_bounded_to_the_window() {
        assert_eq!(Bubble::from_msg(true, 0, 0, 0, 0, 800.0, 600.0), Some(Bubble::Full));
        assert_eq!(Bubble::from_msg(false, 0, 0, 0, 0, 800.0, 600.0), None);
        assert_eq!(
            Bubble::from_msg(false, 300, 92, 480, 70, 800.0, 600.0),
            Some(Bubble::Rect { x: 300.0, y: 92.0, w: 480.0, h: 70.0 })
        );
        // Débordement : rogné à la fenêtre ; hors fenêtre : rien.
        assert_eq!(
            Bubble::from_msg(false, 700, 500, 4000, 4000, 800.0, 600.0),
            Some(Bubble::Rect { x: 700.0, y: 500.0, w: 100.0, h: 100.0 })
        );
        assert_eq!(Bubble::from_msg(false, 9000, 10, 50, 50, 800.0, 600.0), None);
        assert_eq!(Bubble::Full.rect(800.0, 600.0), (0.0, 0.0, 800.0, 600.0));
    }

    #[test]
    fn scripts_are_escaped() {
        let js = crash_script(&CrashView { report: "</script>\u{2028}".into(), sleeping: true });
        assert!(js.starts_with("window.nyxMessages&&window.nyxMessages.crash({"), "{js}");
        assert!(!js.contains('<') && !js.contains('\u{2028}') && js.contains(r#""sleeping":true"#), "{js}");
        let js = toast_script(&ToastView { title: "", text: "a\"b", details: "<x>" });
        assert!(js.starts_with("window.nyxMessages&&window.nyxMessages.toast({") && !js.contains('<'), "{js}");
        assert!(js.contains(r#""title":"","text":"a\"b","details":""#), "{js}");
        assert_eq!(recovered_script("x"), r#"window.nyxMessages&&window.nyxMessages.recovered("x")"#);
    }

    #[test]
    fn recovered_details_read_well() {
        let d = recovered_details("v0.18.3\n", "boom (src/a.rs:1:2)", "dernières étapes :\n  History { tab: 1 }\n");
        assert!(d.starts_with("version : v0.18.3\ncause : panique de Nyx, rattrapée\n  boom (src/a.rs:1:2)"), "{d}");
        assert!(d.ends_with("History { tab: 1 }"), "{d}");
        assert!(recovered_details("v1", " ", "").contains("(cause inconnue)"));
    }

    #[test]
    fn report_dates_are_readable() {
        // 15 juin 2024, 12:00 UTC : même jour, même mois partout.
        let r = readable_report("=== Nyx a planté (panique) ===\nversion : v1\nhorodatage (unix) : 1718452800\nfil : main");
        assert!(r.contains("quand : 15 juin 2024, "), "{r}");
        assert!(!r.contains("horodatage") && r.contains("fil : main") && r.starts_with("=== Nyx"), "{r}");
        assert_eq!(readable_report("horodatage (unix) : abc"), "horodatage (unix) : abc");
    }

    #[test]
    fn native_boxes_speak_simply() {
        assert!(WEBVIEW2_MISSING.starts_with("Il manque une pièce à Windows"));
        assert!(!WEBVIEW2_MISSING.contains("0x"));
        let t = startup_failed_text("WebView2 : 0x80070002");
        assert!(t.starts_with("Nyx n'a pas pu s'ouvrir.") && t.ends_with("Pour les techs : WebView2 : 0x80070002"), "{t}");
        assert!(WEBVIEW2_URL.starts_with("https://go.microsoft.com/"));
    }
}
