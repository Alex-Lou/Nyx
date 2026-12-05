//! Paramètres en catégories (Windows) : actions `nyx://reglages/…` de la
//! page, réponse de la recherche, page « Mots de passe », choix de
//! l'animation d'ouverture (fichier local). Pur, testé partout ; exécution
//! dans `app::reglages` et `app::splash`.
//!
//! La recherche elle-même (index, synonymes, identifiants) est dans
//! `nyx_core::reglages`, partagée avec Android.

use std::path::{Path, PathBuf};

use nyx_core::splash::Choice;
use nyx_core::url::form_decode;

use crate::nav::query_param;

/// Préfixe des actions (`nyx://reglages/…`).
pub const PREFIX: &str = "reglages/";
/// Page « Mots de passe » (identifiants du coffre, sans les secrets).
pub const PASSWORDS_PATH: &str = "motsdepasse";
pub const PASSWORDS_URL: &str = "https://nyx.localhost/motsdepasse";
/// Recherche tapée au plus (caractères) : au-delà, coupée.
pub const MAX_QUERY: usize = 120;

/// Action de la page des Paramètres.
#[derive(Clone, PartialEq, Eq)]
pub enum ReglagesOp {
    /// Recherche (`reglages/chercher?n=<numéro>&q=<texte>`) ; la réponse
    /// porte le numéro (réponses périmées ignorées par la page).
    Chercher { n: u32, q: String },
    /// « Valider » du sélecteur (`reglages/splash?v=eclipse`).
    Splash(Choice),
    /// Ouvrir la page « Mots de passe », sur un identifiant ou non
    /// (`reglages/motsdepasse?id=12`).
    MotsDePasse(Option<i64>),
    /// Ouvrir les téléchargements de WebView2.
    Telechargements,
}

/// Jamais le texte cherché dans les traces (balises de plantage, journal).
impl std::fmt::Debug for ReglagesOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Chercher { n, q } => write!(f, "Chercher(n={n}, {} car.)", q.chars().count()),
            Self::Splash(c) => write!(f, "Splash({})", c.id()),
            Self::MotsDePasse(id) => write!(f, "MotsDePasse({})", if id.is_some() { "un" } else { "liste" }),
            Self::Telechargements => f.write_str("Telechargements"),
        }
    }
}

impl ReglagesOp {
    /// `path` : chemin sans `/` initial (`reglages/chercher`).
    pub fn parse(path: &str, query: &str) -> Option<Self> {
        match path.strip_prefix(PREFIX)? {
            "chercher" => {
                let n = query_param(query, "n")?.parse().ok()?;
                let q: String = form_decode(query_param(query, "q").unwrap_or("")).chars().take(MAX_QUERY).collect();
                Some(Self::Chercher { n, q })
            }
            "splash" => Choice::parse(query_param(query, "v")?).map(Self::Splash),
            "motsdepasse" => Some(Self::MotsDePasse(query_param(query, "id").and_then(|v| v.parse().ok()))),
            "telechargements" => Some(Self::Telechargements),
            _ => None,
        }
    }
}

/// Script poussé à la page qui a cherché : `json` = `reglages::Results`.
pub fn results_script(n: u32, json: &str) -> String {
    format!("window.nyxReglages&&window.nyxReglages.results({n},{json})")
}

/// URL de la page « Mots de passe », sur l'identifiant `id`.
pub fn passwords_url(id: Option<i64>) -> String {
    match id {
        Some(id) => format!("{PASSWORDS_URL}#p{id}"),
        None => PASSWORDS_URL.to_owned(),
    }
}

// ── Animation d'ouverture : préférence locale (lue avant le coffre) ─────

/// `%LOCALAPPDATA%\Nyx\splash.txt` de cet utilisateur.
pub fn splash_file() -> Option<PathBuf> {
    crate::paths::splash_path(std::env::var("LOCALAPPDATA").ok().as_deref()).map(PathBuf::from)
}

/// Choix enregistré sur ce PC (Constellation par défaut).
pub fn saved_splash() -> Choice {
    read_splash(splash_file().as_deref())
}

/// Choix enregistré, Constellation si le fichier manque ou est illisible.
pub fn read_splash(path: Option<&Path>) -> Choice {
    path.and_then(|p| std::fs::read_to_string(p).ok()).map_or_else(Choice::default, |s| Choice::parse_or_default(&s))
}

/// Enregistre le choix (dossier créé au besoin).
pub fn write_splash(path: &Path, choice: Choice) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, choice.id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_actions() {
        assert_eq!(
            ReglagesOp::parse("reglages/chercher", "n=7&q=mot%20de%20passe"),
            Some(ReglagesOp::Chercher { n: 7, q: "mot de passe".into() })
        );
        assert_eq!(ReglagesOp::parse("reglages/chercher", "q=x"), None, "numéro obligatoire");
        assert_eq!(ReglagesOp::parse("reglages/splash", "v=maree"), Some(ReglagesOp::Splash(Choice::Maree)));
        assert_eq!(ReglagesOp::parse("reglages/splash", "v=aucune"), Some(ReglagesOp::Splash(Choice::Aucune)));
        assert_eq!(ReglagesOp::parse("reglages/splash", "v=autre"), None);
        assert_eq!(ReglagesOp::parse("reglages/motsdepasse", "id=12"), Some(ReglagesOp::MotsDePasse(Some(12))));
        assert_eq!(ReglagesOp::parse("reglages/motsdepasse", ""), Some(ReglagesOp::MotsDePasse(None)));
        assert_eq!(ReglagesOp::parse("reglages/telechargements", ""), Some(ReglagesOp::Telechargements));
        assert_eq!(ReglagesOp::parse("reglages/rien", ""), None);
        assert_eq!(ReglagesOp::parse("coffre/chercher", "n=1&q=x"), None);
        let long = format!("n=1&q={}", "a".repeat(500));
        let Some(ReglagesOp::Chercher { q, .. }) = ReglagesOp::parse("reglages/chercher", &long) else { panic!() };
        assert_eq!(q.len(), MAX_QUERY);
    }

    #[test]
    fn query_never_in_debug() {
        let op = ReglagesOp::Chercher { n: 3, q: "github ada".into() };
        let dbg = format!("{op:?}");
        assert!(!dbg.contains("github") && dbg.contains("10 car."), "{dbg}");
    }

    #[test]
    fn script_and_urls() {
        assert_eq!(results_script(4, "{}"), "window.nyxReglages&&window.nyxReglages.results(4,{})");
        assert_eq!(passwords_url(Some(9)), "https://nyx.localhost/motsdepasse#p9");
        assert_eq!(passwords_url(None), PASSWORDS_URL);
    }

    /// Réponses de la vraie recherche (`nyx_core::reglages`, Windows) pour
    /// le banc Playwright `tests/chrome/reglages.mjs` : écrites dans
    /// `NYX_REGLAGES_OUT` si la variable existe.
    #[test]
    fn results_for_harness() {
        use nyx_core::reglages::{search, Login, WINDOWS};
        let logins = vec![
            Login { id: 7, domain: "github.com".into(), username: "ada@exemple.fr".into() },
            Login { id: 9, domain: "www.impots.gouv.fr".into(), username: "1234567".into() },
            Login { id: 12, domain: "mastodon.social".into(), username: "ada".into() },
        ];
        let open: serde_json::Map<String, serde_json::Value> = ["mot", "mdp github", "pub", "sombre", "marée", "zzzz"]
            .iter()
            .map(|q| (q.to_string(), serde_json::to_value(search(q, WINDOWS, Some(&logins))).expect("json")))
            .collect();
        let locked = serde_json::to_value(search("mot", WINDOWS, None)).expect("json");
        assert_eq!(open["mot"]["passwords"].as_array().map(Vec::len), Some(3));
        assert_eq!(locked["locked"], true);
        let all = serde_json::json!({ "open": open, "locked": locked });
        if let Some(path) = std::env::var_os("NYX_REGLAGES_OUT") {
            std::fs::write(path, all.to_string()).expect("réponses écrites");
        }
    }

    #[test]
    fn splash_file_round_trip() {
        let dir = std::env::temp_dir().join(format!("nyx_splash_{}", std::process::id()));
        let path = dir.join("Nyx").join("splash.txt");
        assert_eq!(read_splash(Some(&path)), Choice::Constellation, "absent : défaut");
        assert_eq!(read_splash(None), Choice::Constellation);
        write_splash(&path, Choice::Aucune).expect("écrit");
        assert_eq!(read_splash(Some(&path)), Choice::Aucune);
        std::fs::write(&path, "???").expect("écrit");
        assert_eq!(read_splash(Some(&path)), Choice::Constellation, "illisible : défaut");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
