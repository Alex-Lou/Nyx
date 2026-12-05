//! Mises à jour intégrées (Windows) — modèle pur, testé sur l'hôte.
//!
//! Toute décision de confiance vient de `nyx_update` (manifeste signé
//! Ed25519, anti-retour arrière, SHA-256). Ici : état affiché (bandeau du
//! chrome, section « À propos » des Paramètres), commandes, chemins et
//! remplacement de l'exécutable. Le réseau vit dans `app::update` (Windows,
//! thread dédié), qui n'appelle rien tant que `nyx_update::enabled()` est
//! faux.
//!
//! Remplacement (« Redémarrer pour mettre à jour ») : l'exe téléchargé et
//! vérifié est copié à côté de l'exe courant (`Nyx.new.exe`), REVÉRIFIÉ,
//! puis l'exe courant est renommé `Nyx.old.exe` (Windows autorise le
//! renommage d'un exe en cours d'exécution, pas sa suppression) et le
//! nouveau prend sa place. Tout échec restaure l'état initial. Au lancement
//! suivant, `Nyx.old.exe` et le dossier de téléchargement sont supprimés.

use std::io;
use std::path::{Path, PathBuf};

use nyx_core::url::html_escape;
use nyx_update::{Asset, Manifest};
use serde::{Deserialize, Serialize};

/// Réglage local (jamais synchronisé, préfixe `local.`) : vérification
/// automatique (`"0"` = coupée ; absent = active).
pub const AUTO_KEY: &str = "local.update.auto";
/// Dernière vérification réussie (secondes Unix).
pub const LAST_KEY: &str = "local.update.last";
/// Exe remplacé, supprimé au lancement suivant.
pub const OLD_EXE: &str = "Nyx.old.exe";
/// Copie vérifiée posée à côté de l'exe courant avant l'échange.
pub const STAGED_EXE: &str = "Nyx.new.exe";

/// Événement des threads de mise à jour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Vérification terminée : `Ok(None)` = à jour.
    Checked { manual: bool, result: Result<Option<Manifest>, String> },
    /// Progression du téléchargement (0–100).
    Progress(u8),
    /// Téléchargement terminé ET vérifié (taille + SHA-256 du manifeste).
    Downloaded(Result<PathBuf, String>),
}

/// Bouton du bandeau.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateCmd {
    /// « Mettre à jour » / « Réessayer » : télécharger.
    Install,
    /// « Plus tard » : masquer le bandeau jusqu'au prochain lancement.
    Later,
    /// « Redémarrer pour mettre à jour ».
    Restart,
}

/// Action interne de la page Paramètres (`nyx://update/…`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateOp {
    Check,
    Install,
    Auto(bool),
}

impl UpdateOp {
    /// `update/check`, `update/install`, `update/auto?on=0|1`.
    pub fn parse(path: &str, query: &str) -> Option<Self> {
        match path {
            "update/check" => Some(Self::Check),
            "update/install" => Some(Self::Install),
            "update/auto" => match crate::nav::query_param(query, "on")? {
                "1" => Some(Self::Auto(true)),
                "0" => Some(Self::Auto(false)),
                _ => None,
            },
            _ => None,
        }
    }
}

/// Étape courante.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    Checking { manual: bool },
    Available(Manifest),
    Downloading(Manifest, u8),
    /// Téléchargé et vérifié, prêt à remplacer l'exe.
    Ready(Manifest, PathBuf),
    /// Échec du téléchargement / de la vérification / du remplacement.
    Failed(Manifest, String),
}

/// État des mises à jour de la coquille.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Updater {
    pub stage: Stage,
    /// « Plus tard » : bandeau masqué pour cette session.
    pub dismissed: bool,
    /// Dernière vérification réussie (secondes Unix).
    pub last_check: Option<u64>,
    /// Mise à jour automatique : l'exe a déjà été remplacé sur le disque ;
    /// la nouvelle version démarre au prochain lancement (ou tout de suite
    /// avec « Redémarrer »).
    pub applied: bool,
}

/// Étape affichée par le bandeau.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BannerStage {
    Available,
    Downloading,
    Ready,
    Failed,
}

/// Bandeau sous la barre d'outils.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Banner {
    pub version: String,
    pub stage: BannerStage,
    pub percent: u8,
    pub error: String,
}

impl Updater {
    /// Manifeste connu (mise à jour disponible), quelle que soit l'étape.
    pub fn manifest(&self) -> Option<&Manifest> {
        match &self.stage {
            Stage::Available(m) | Stage::Downloading(m, _) | Stage::Ready(m, _) | Stage::Failed(m, _) => Some(m),
            Stage::Idle | Stage::Checking { .. } => None,
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Checking { .. } | Stage::Downloading(..))
    }

    /// Bandeau à afficher (`None` : rien de disponible ou « Plus tard »).
    pub fn banner(&self) -> Option<Banner> {
        if self.dismissed {
            return None;
        }
        let (m, stage, percent, error) = match &self.stage {
            Stage::Available(m) => (m, BannerStage::Available, 0, ""),
            Stage::Downloading(m, p) => (m, BannerStage::Downloading, *p, ""),
            Stage::Ready(m, _) => (m, BannerStage::Ready, 100, ""),
            Stage::Failed(m, e) => (m, BannerStage::Failed, 0, e.as_str()),
            Stage::Idle | Stage::Checking { .. } => return None,
        };
        Some(Banner { version: m.version.clone(), stage, percent: percent.min(100), error: error.to_string() })
    }

    /// Libellé de l'entrée du menu ⋮ (`None` : aucune mise à jour connue).
    pub fn menu_label(&self) -> Option<String> {
        self.manifest().map(|m| format!("Mettre à jour Nyx ({})", m.version))
    }
}

/// Pourcentage entier (0–100) d'un téléchargement.
pub fn percent(received: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    (u128::from(received.min(total)) * 100 / u128::from(total)) as u8
}

/// Réglage `local.update.auto` → vérification automatique ? (défaut : oui).
pub fn auto_enabled(stored: Option<&str>) -> bool {
    stored.map(str::trim) != Some("0")
}

// ── Chemins ─────────────────────────────────────────────────────────────

/// `%LOCALAPPDATA%\Nyx\update`. `None` si `LOCALAPPDATA` est absent ou vide.
pub fn update_dir(localappdata: Option<&str>) -> Option<PathBuf> {
    localappdata.filter(|d| !d.trim().is_empty()).map(|d| PathBuf::from(d).join("Nyx").join("update"))
}

/// `<dossier>\Nyx-vX.Y.Z.exe` (le tag est vérifié : `vX.Y.Z` seulement).
pub fn download_path(dir: &Path, manifest: &Manifest) -> Option<PathBuf> {
    let version = manifest.parsed_version()?;
    Some(dir.join(format!("Nyx-{version}.exe")))
}

// ── Remplacement de l'exécutable ────────────────────────────────────────

/// Échec du remplacement.
#[derive(Debug)]
pub enum SwapError {
    /// Dossier de l'exe non inscriptible (Program Files…) : rien n'a changé.
    NotWritable,
    /// Copie posée près de l'exe corrompue (fichier modifié entre-temps).
    Verify(nyx_update::Error),
    /// Autre erreur d'E/S ; l'état initial a été restauré.
    Io(io::Error),
}

impl std::fmt::Display for SwapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotWritable => f.write_str("le dossier de Nyx n'est pas modifiable"),
            Self::Verify(e) => write!(f, "{e}"),
            Self::Io(e) => write!(f, "remplacement impossible : {e}"),
        }
    }
}

fn io_err(e: io::Error) -> SwapError {
    if e.kind() == io::ErrorKind::PermissionDenied {
        SwapError::NotWritable
    } else {
        SwapError::Io(e)
    }
}

/// Remplace `current` par `download` (déjà vérifié) : copie près de l'exe,
/// revérification (taille + SHA-256), `current` → `Nyx.old.exe`, copie →
/// `current`. Tout échec laisse `current` en place.
pub fn swap_exe(current: &Path, download: &Path, asset: &Asset) -> Result<(), SwapError> {
    let staged = current.with_file_name(STAGED_EXE);
    let old = current.with_file_name(OLD_EXE);
    let _ = std::fs::remove_file(&staged);
    std::fs::copy(download, &staged).map_err(|e| {
        let _ = std::fs::remove_file(&staged);
        io_err(e)
    })?;
    // Jamais exécuter ce qui n'a pas été vérifié À CET EMPLACEMENT.
    if let Err(e) = nyx_update::verify_file(&staged, asset) {
        let _ = std::fs::remove_file(&staged);
        return Err(SwapError::Verify(e));
    }
    // Reste d'une mise à jour précédente (normalement nettoyé au lancement).
    match std::fs::remove_file(&old) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            let _ = std::fs::remove_file(&staged);
            return Err(io_err(e));
        }
        _ => {}
    }
    if let Err(e) = std::fs::rename(current, &old) {
        let _ = std::fs::remove_file(&staged);
        return Err(io_err(e));
    }
    if let Err(e) = std::fs::rename(&staged, current) {
        // Restauration : l'exe d'origine reprend sa place.
        let _ = std::fs::rename(&old, current);
        let _ = std::fs::remove_file(&staged);
        return Err(io_err(e));
    }
    Ok(())
}

/// Nettoyage au lancement : `Nyx.old.exe` (s'il n'est plus verrouillé) et
/// le dossier de téléchargement. `true` si l'ancien exe a disparu.
pub fn cleanup(current: &Path, update_dir: Option<&Path>) -> bool {
    let old = current.with_file_name(OLD_EXE);
    let _ = std::fs::remove_file(current.with_file_name(STAGED_EXE));
    if let Some(dir) = update_dir {
        let _ = std::fs::remove_dir_all(dir);
    }
    match std::fs::remove_file(&old) {
        Ok(()) => true,
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    }
}

// ── Section « À propos » des Paramètres ─────────────────────────────────

/// Section HTML (Paramètres › Mises à jour ; valeurs échappées).
/// `enabled` : clé publique compilée ; `auto` : vérification automatique ;
/// `last_check` : déjà formatée. La version est dans « À propos ».
pub fn section_html(updater: &Updater, enabled: bool, auto: bool, last_check: Option<&str>) -> String {
    let mut rows = String::new();
    if !enabled {
        rows.push_str(&format!(
            "<div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">Mises à jour</div>\
             <div class=\"row-desc\">Mises à jour intégrées indisponibles dans cette version (clé de \
             signature absente). Les nouvelles versions sont sur la page officielle.</div></div>\
             <a class=\"preset\" href=\"{}\">Page de téléchargement</a></div>",
            html_escape(nyx_update::DOWNLOAD_PAGE)
        ));
        return wrap(&rows);
    }
    rows.push_str(&format!(
        "<div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">Vérifier les mises à jour</div>\
         <div class=\"row-desc\">Une fois par jour au plus. Seules les versions signées par la clé de Nyx \
         sont acceptées.</div></div>\
         <label class=\"toggle\"><input type=\"checkbox\" data-toggle=\"nyx://update/auto?on=\"{}>\
         <span class=\"slider\"></span></label></div>",
        if auto { " checked" } else { "" }
    ));
    let (status, button) = match &updater.stage {
        Stage::Checking { .. } => ("Vérification en cours…".to_string(), None),
        Stage::Downloading(m, p) => (format!("Téléchargement de Nyx {} : {p} %", m.version), None),
        Stage::Ready(m, _) => (
            format!("Nyx {} est prêt : redémarrez depuis le bandeau en haut de la fenêtre.", m.version),
            None,
        ),
        Stage::Available(m) | Stage::Failed(m, _) => {
            (format!("Nyx {} est disponible.", m.version), Some(("nyx://update/install", "Mettre à jour")))
        }
        Stage::Idle => (
            last_check.map_or_else(
                || "Aucune vérification pour l'instant.".to_string(),
                |t| format!("Nyx est à jour (dernière vérification : {t})."),
            ),
            Some(("nyx://update/check", "Vérifier maintenant")),
        ),
    };
    let button = button.map_or_else(String::new, |(action, label)| {
        format!("<button type=\"button\" class=\"preset\" data-action=\"{action}\">{label}</button>")
    });
    rows.push_str(&format!(
        "<div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">État</div>\
         <div class=\"row-desc\">{}</div></div>{button}</div>",
        html_escape(&status)
    ));
    wrap(&rows)
}

fn wrap(rows: &str) -> String {
    format!("<section class=\"section\" id=\"about\">{rows}</section>")
}

/// Carte « Nyx vX est disponible » en haut des Paramètres, hors des
/// catégories (vide sans mise à jour en attente). Mêmes actions que la
/// section (`nyx://update/install`).
pub fn top_card(updater: &Updater, enabled: bool) -> String {
    if !enabled {
        return String::new();
    }
    let (text, button) = match &updater.stage {
        Stage::Available(m) => (format!("Nyx {} est disponible.", m.version), true),
        Stage::Failed(m, _) => (format!("Nyx {} : la dernière tentative a échoué.", m.version), true),
        Stage::Downloading(m, p) => (format!("Téléchargement de Nyx {} : {p} %", m.version), false),
        Stage::Ready(m, _) => (format!("Nyx {} est prêt : redémarrez depuis le bandeau.", m.version), false),
        Stage::Idle | Stage::Checking { .. } => return String::new(),
    };
    let button = if button {
        "<button type=\"button\" class=\"preset accent\" data-action=\"nyx://update/install\">Mettre à jour</button>"
    } else {
        ""
    };
    format!(
        "<div class=\"update-card\" id=\"update-card\" role=\"status\"><span class=\"uc-dot\" aria-hidden=\"true\"></span>\
         <span class=\"uc-text\">{}</span>{button}</div>",
        html_escape(&text)
    )
}

/// Résumé de la catégorie « Mises à jour » (`current` : version courante).
pub fn summary(updater: &Updater, enabled: bool, auto: bool, current: &str) -> String {
    match &updater.stage {
        _ if !enabled => format!("Nyx {current} · mises à jour par la page officielle"),
        Stage::Available(m) | Stage::Failed(m, _) => format!("Nyx {} disponible", m.version),
        Stage::Downloading(m, p) => format!("Téléchargement de Nyx {} · {p} %", m.version),
        Stage::Ready(m, _) => format!("Nyx {} prêt à redémarrer", m.version),
        Stage::Checking { .. } => "Vérification en cours…".to_owned(),
        Stage::Idle if auto => format!("Nyx {current} · vérification automatique"),
        Stage::Idle => format!("Nyx {current} · vérification manuelle"),
    }
}

/// Une mise à jour attend : la catégorie s'ouvre d'elle-même.
pub fn pending(updater: &Updater) -> bool {
    matches!(updater.stage, Stage::Available(_) | Stage::Failed(..) | Stage::Downloading(..) | Stage::Ready(..))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA_A: &str = "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb";

    fn manifest(tag: &str) -> Manifest {
        let asset = |name: &str| Asset {
            url: format!("{}{tag}/{name}", nyx_update::RELEASE_PREFIX),
            sha256: SHA_A.into(),
            size: 1,
        };
        Manifest {
            schema: 1,
            version: tag.into(),
            version_code: nyx_update::Version::parse_tag(tag).map_or(0, nyx_update::Version::code),
            published_at: "2026-11-30T12:00:00Z".into(),
            notes: String::new(),
            android: asset("Nyx.apk"),
            windows: asset("Nyx.exe"),
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-win-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        dir
    }

    #[test]
    fn ops_and_commands() {
        assert_eq!(UpdateOp::parse("update/check", ""), Some(UpdateOp::Check));
        assert_eq!(UpdateOp::parse("update/install", ""), Some(UpdateOp::Install));
        assert_eq!(UpdateOp::parse("update/auto", "on=1"), Some(UpdateOp::Auto(true)));
        assert_eq!(UpdateOp::parse("update/auto", "on=0"), Some(UpdateOp::Auto(false)));
        for (p, q) in [("update/auto", ""), ("update/auto", "on=yes"), ("update", ""), ("update/run", "")] {
            assert_eq!(UpdateOp::parse(p, q), None, "{p}?{q}");
        }
        assert_eq!(serde_json::from_str::<UpdateCmd>(r#""restart""#).ok(), Some(UpdateCmd::Restart));
        assert!(serde_json::from_str::<UpdateCmd>(r#""exec""#).is_err());
        assert!(auto_enabled(None) && auto_enabled(Some("1")) && !auto_enabled(Some("0")));
    }

    #[test]
    fn banner_follows_stage() {
        let mut u = Updater::default();
        assert_eq!(u.banner(), None);
        assert_eq!(u.menu_label(), None);
        u.stage = Stage::Checking { manual: true };
        assert!(u.busy() && u.banner().is_none());
        u.stage = Stage::Available(manifest("v0.4.0"));
        let b = u.banner().expect("bandeau");
        assert_eq!((b.version.as_str(), b.stage), ("v0.4.0", BannerStage::Available));
        assert_eq!(u.menu_label().as_deref(), Some("Mettre à jour Nyx (v0.4.0)"));
        u.stage = Stage::Downloading(manifest("v0.4.0"), 42);
        assert_eq!(u.banner().map(|b| (b.stage, b.percent)), Some((BannerStage::Downloading, 42)));
        u.stage = Stage::Failed(manifest("v0.4.0"), "x".into());
        assert_eq!(u.banner().map(|b| b.error), Some("x".into()));
        u.dismissed = true;
        assert_eq!(u.banner(), None);
        assert!(u.menu_label().is_some(), "toujours accessible depuis le menu ⋮");
        let js = crate::ipc::js_literal(&Banner {
            version: "v1.0.0".into(),
            stage: BannerStage::Ready,
            percent: 100,
            error: String::new(),
        });
        assert_eq!(js, r#"{"version":"v1.0.0","stage":"ready","percent":100,"error":""}"#);
    }

    #[test]
    fn percents_and_paths() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(50, 200), 25);
        assert_eq!(percent(500, 200), 100);
        assert_eq!(percent(u64::MAX, u64::MAX), 100);
        assert_eq!(update_dir(None), None);
        assert_eq!(update_dir(Some(" ")), None);
        let dir = update_dir(Some("L")).expect("dir");
        assert!(dir.ends_with(Path::new("Nyx").join("update")));
        assert_eq!(download_path(&dir, &manifest("v1.2.3")), Some(dir.join("Nyx-v1.2.3.exe")));
        let mut bad = manifest("v1.2.3");
        bad.version = "../x".into();
        assert_eq!(download_path(&dir, &bad), None);
    }

    #[test]
    fn swap_replaces_and_cleans_up() {
        let dir = temp_dir("swap");
        let current = dir.join("Nyx.exe");
        let download = dir.join("dl.exe");
        std::fs::write(&current, b"old").expect("w");
        std::fs::write(&download, b"a").expect("w");
        let m = manifest("v9.0.0");
        swap_exe(&current, &download, &m.windows).expect("swap");
        assert_eq!(std::fs::read(&current).expect("r"), b"a");
        assert_eq!(std::fs::read(dir.join(OLD_EXE)).expect("r"), b"old");
        assert!(!dir.join(STAGED_EXE).exists());
        // Lancement suivant : ancien exe + dossier de téléchargement effacés.
        let dl_dir = dir.join("update");
        std::fs::create_dir_all(&dl_dir).expect("dir");
        std::fs::write(dl_dir.join("Nyx-v9.0.0.exe"), b"a").expect("w");
        assert!(cleanup(&current, Some(&dl_dir)));
        assert!(!dir.join(OLD_EXE).exists() && !dl_dir.exists());
        assert!(cleanup(&current, None), "rien à nettoyer");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn swap_refuses_unverified_file() {
        let dir = temp_dir("tamper");
        let current = dir.join("Nyx.exe");
        let download = dir.join("dl.exe");
        std::fs::write(&current, b"old").expect("w");
        // Fichier modifié après la vérification du téléchargement.
        std::fs::write(&download, b"b").expect("w");
        let m = manifest("v9.0.0");
        assert!(matches!(swap_exe(&current, &download, &m.windows), Err(SwapError::Verify(_))));
        assert_eq!(std::fs::read(&current).expect("r"), b"old", "exe courant intact");
        assert!(!dir.join(STAGED_EXE).exists() && !dir.join(OLD_EXE).exists());
        // Téléchargement absent : erreur, rien ne bouge.
        assert!(swap_exe(&current, &dir.join("absent"), &m.windows).is_err());
        assert_eq!(std::fs::read(&current).expect("r"), b"old");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn about_section() {
        let off = section_html(&Updater::default(), false, true, None);
        assert!(off.contains("indisponibles") && !off.contains("Version"));
        assert!(off.contains(nyx_update::DOWNLOAD_PAGE) && !off.contains("data-toggle"));

        let idle = section_html(&Updater::default(), true, true, Some("30/11 12:00"));
        assert!(idle.contains("data-toggle=\"nyx://update/auto?on=\" checked"));
        assert!(idle.contains("data-action=\"nyx://update/check\"") && idle.contains("30/11 12:00"));
        let manual = section_html(&Updater::default(), true, false, None);
        assert!(!manual.contains(" checked") && manual.contains("Aucune vérification"));

        let u = Updater { stage: Stage::Available(manifest("v0.4.0")), ..Updater::default() };
        let avail = section_html(&u, true, true, None);
        assert!(avail.contains("data-action=\"nyx://update/install\"") && avail.contains("v0.4.0"));
        // Carte du haut : seulement quand une version attend.
        assert_eq!(top_card(&Updater::default(), true), "");
        assert_eq!(top_card(&u, false), "");
        let card = top_card(&u, true);
        assert!(card.contains("Nyx v0.4.0 est disponible.") && card.contains("data-action=\"nyx://update/install\""));
        assert!(pending(&u) && !pending(&Updater::default()));
        assert_eq!(summary(&u, true, true, "<b>"), "Nyx v0.4.0 disponible");
        assert_eq!(summary(&Updater::default(), true, true, "v0.3.2"), "Nyx v0.3.2 · vérification automatique");
        assert!(summary(&Updater::default(), false, true, "v0.3.2").contains("page officielle"));
    }
}
