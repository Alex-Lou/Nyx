//! Journal de diagnostic d'Android (`io.nyx.browser.NyxLog`) — helpers
//! purs testés sur l'hôte. Le masquage et la mise en forme sont ceux du PC
//! (`nyx_core::journal`) : une seule politique, aucune copie en Kotlin.

use nyx_core::journal::{self, Level, Record};

/// Ligne complète, déjà masquée (`level` : 0 erreur … 3 détail ; `home` :
/// dossier du stockage partagé, ou vide).
pub fn line(level: i32, area: &str, message: &str, unix_ms: i64, utc_offset_min: i32, home: &str) -> String {
    let home = Some(home).filter(|h| !h.trim().is_empty());
    Record::new(unix_ms, utc_offset_min, Level::from_index(level), area, message, home).line()
}

/// Lignes (séparées par `\n`) qui passent les filtres de la page du
/// journal (`level` : `erreur`, `avert`, `info`, `detail` ou vide).
pub fn filter(lines: &str, level: &str, area: &str, query: &str) -> String {
    let level = Level::parse(level);
    lines
        .lines()
        .filter(|l| !l.trim().is_empty() && journal::matches(l, level, Some(area), query))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Texte du fichier partagé : en-tête, note, lignes remasquées.
pub fn export(version: &str, when: &str, lines: &str) -> String {
    journal::export_text("Android", version, when, lines.lines().filter(|l| !l.trim().is_empty()))
}

/// Lignes lisibles d'une trace système (ANR, tombstone), séparées par `\n`.
pub fn trace(bytes: &[u8], max: i32) -> String {
    journal::trace_lines(bytes, max.clamp(0, 1000) as usize).join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_is_bounded() {
        assert_eq!(trace(b"a\nb\nc\n", 2), "a\nb");
        assert_eq!(trace(b"a\n", -3), "");
    }

    #[test]
    fn line_is_redacted_like_on_pc() {
        let l = line(1, "réseau", "échec https://bank.test/compte?token=1 password=x", 0, 0, "");
        assert_eq!(l, "1970-01-01 00:00:00.000 +00:00 AVERT  [réseau] échec https://bank.test password=[masqué]");
        let p = line(2, "téléchargements", "/storage/emulated/0/Download/a.pdf", 0, 0, "/storage/emulated/0");
        assert!(p.ends_with("[téléchargements] ~/Download/a.pdf"), "{p}");
        assert!(line(9, "x", "m", 0, 0, " ").contains(" DÉTAIL [x] m"));
    }

    #[test]
    fn filter_and_export() {
        let text = format!("{}\n{}\n\n", line(0, "coffre", "ouvert", 0, 0, ""), line(2, "onglets", "3 restaurés", 0, 0, ""));
        assert_eq!(filter(&text, "erreur", "", "").lines().count(), 1);
        assert_eq!(filter(&text, "", "onglets", "RESTAUR").lines().count(), 1);
        assert_eq!(filter(&text, "", "", "").lines().count(), 2);
        let out = export("0.15.0", "04/12/2026", &text);
        assert!(out.starts_with("Journal de diagnostic Nyx — Android 0.15.0"));
        assert!(out.contains(journal::EXPORT_NOTE) && out.contains("[coffre] ouvert"));
    }
}
