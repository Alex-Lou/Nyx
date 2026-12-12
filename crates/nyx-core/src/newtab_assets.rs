//! Scripts de la page Nouvel onglet (`assets/newtab/*.js`) : LISTE BLANCHE
//! partagée par les coquilles.
//!
//! La page (`assets/newtab.html`) charge ses fonds animés depuis
//! `/newtab/<nom>.js`. Seuls les noms ci-dessous sont servis, à l'octet près
//! (aucun chemin construit depuis la requête : pas de traversée possible) :
//!
//! * Windows (`nyx-win`, protocole `nyx`) : [`script`] ;
//! * GTK (page chargée par `load_html`) : [`inline_scripts`] recopie les
//!   scripts dans la page — aucun accès au disque ;
//! * Android (`NewTabPage.kt`, `WebViewAssetLoader`) : même liste en Kotlin,
//!   vérifiée par un test ci-dessous.
//!
//! Même règle pour l'animation d'ouverture (`assets/splash/`, cf.
//! [`crate::splash`]) : [`splash_file`] et ses vignettes [`SPLASH_THUMBS`].

macro_rules! scripts {
    ($($name:literal),* $(,)?) => {
        /// (nom, contenu), dans l'ordre de chargement de la page.
        pub const SCRIPTS: &[(&str, &str)] = &[
            $(($name, include_str!(concat!("../../../assets/newtab/", $name)))),*
        ];
    };
}

scripts!(
    "core.js",
    "gl-util.js",
    "stage3d.js",
    "theme-fluid.js",
    "theme-aurora.js",
    "theme-loom.js",
    "theme-rose.js",
    "theme-vortex.js",
    "theme-flux.js",
    "theme-sphere.js",
    "theme-tess.js",
    "theme-geode.js",
    "theme-topo.js",
    "theme-meduses.js",
    "theme-solaire.js",
    "theme-recif.js",
    "picker.js",
    "shortcuts.js",
);

/// Type MIME des scripts.
pub const MIME: &str = "text/javascript; charset=utf-8";

/// Préfixe d'URL des scripts (chemin absolu dans la page).
pub const PREFIX: &str = "/newtab/";

/// Script servi pour `path` (`/newtab/<nom>.js`, `/` initial facultatif),
/// `None` pour tout autre chemin.
pub fn script(path: &str) -> Option<&'static str> {
    let name = path.strip_prefix('/').unwrap_or(path).strip_prefix(&PREFIX[1..])?;
    SCRIPTS.iter().find(|(n, _)| *n == name).map(|(_, body)| *body)
}

// ── Animation d'ouverture (`assets/splash/`) ────────────────────────────

/// Script des trois scènes (chrome Windows, aperçu des Paramètres, page
/// Android).
pub const SPLASH_JS: &str = include_str!("../../../assets/splash/splash.js");
/// Page autonome (Android : calque de démarrage, aperçu), `{{TOKENS}}` à
/// remplacer par la palette.
pub const SPLASH_HTML: &str = include_str!("../../../assets/splash/splash.html");
/// Préfixe d'URL des fichiers servis.
pub const SPLASH_PREFIX: &str = "/splash/";
/// Fichiers servis sous [`SPLASH_PREFIX`] (Android : `SPLASH_FILES` de
/// `NewTabPage.kt`, même liste).
pub const SPLASH_FILES: &[&str] = &["splash.html", "splash.js"];
/// Vignettes du sélecteur (image finale de chaque scène, JPEG), lues
/// directement par les coquilles : jamais servies à une page web.
pub const SPLASH_THUMBS: &[(&str, &[u8])] = &[
    ("eclipse", include_bytes!("../../../assets/splash/thumb-eclipse.jpg")),
    ("constellation", include_bytes!("../../../assets/splash/thumb-constellation.jpg")),
    ("maree", include_bytes!("../../../assets/splash/thumb-maree.jpg")),
];

/// Fichier de l'animation d'ouverture servi pour `path`
/// (`/splash/<nom>`, `/` initial facultatif), `None` sinon.
pub fn splash_file(path: &str) -> Option<&'static str> {
    let name = path.strip_prefix('/').unwrap_or(path).strip_prefix(&SPLASH_PREFIX[1..])?;
    match name {
        "splash.js" => Some(SPLASH_JS),
        "splash.html" => Some(SPLASH_HTML),
        _ => None,
    }
}

/// Remplace chaque `<script defer src="/newtab/<nom>.js"></script>` connu par
/// le script en ligne (page GTK : servie par `load_html`, sans serveur).
/// Les balises inconnues sont retirées.
pub fn inline_scripts(html: &str) -> String {
    const OPEN: &str = "<script defer src=\"";
    const CLOSE: &str = "\"></script>";
    let mut out = String::with_capacity(html.len() + SCRIPTS.iter().map(|(_, b)| b.len()).sum::<usize>());
    let mut rest = html;
    while let Some(at) = rest.find(OPEN) {
        out.push_str(&rest[..at]);
        let tail = &rest[at + OPEN.len()..];
        let Some(end) = tail.find(CLOSE) else {
            out.push_str(&rest[at..]);
            return out;
        };
        if let Some(body) = script(&tail[..end]) {
            out.push_str("<script>");
            out.push_str(body);
            out.push_str("</script>");
        }
        rest = &tail[end + CLOSE.len()..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    const PAGE: &str = include_str!("../../../assets/newtab.html");
    const ANDROID: &str = include_str!("../../../android/app/src/main/java/io/nyx/browser/NewTabPage.kt");

    fn names() -> BTreeSet<&'static str> {
        SCRIPTS.iter().map(|(n, _)| *n).collect()
    }

    #[test]
    fn whitelist_matches_files_on_disk() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/newtab");
        let disk: BTreeSet<String> = std::fs::read_dir(dir)
            .expect("assets/newtab")
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.ends_with(".js"))
            .collect();
        let listed: BTreeSet<String> = names().into_iter().map(String::from).collect();
        assert_eq!(disk, listed, "assets/newtab/*.js ≠ liste blanche");
    }

    #[test]
    fn page_loads_exactly_the_whitelist_in_order() {
        let srcs: Vec<&str> = PAGE
            .split("<script defer src=\"/newtab/")
            .skip(1)
            .map(|s| s.split('"').next().unwrap())
            .collect();
        let order: Vec<&str> = SCRIPTS.iter().map(|(n, _)| *n).collect();
        assert_eq!(srcs, order);
        // Scripts externes autorisés par la CSP de la page ('self'), rien d'autre.
        assert!(PAGE.contains("script-src 'self' 'unsafe-inline';"));
    }

    #[test]
    fn android_whitelist_is_the_same() {
        let start = ANDROID.find("NEWTAB_SCRIPTS = setOf(").expect("liste Kotlin") + "NEWTAB_SCRIPTS = setOf(".len();
        let list = &ANDROID[start..start + ANDROID[start..].find(')').unwrap()];
        let kotlin: BTreeSet<&str> = list.split(',').map(|s| s.trim().trim_matches('"')).filter(|s| !s.is_empty()).collect();
        assert_eq!(kotlin, names());
    }

    #[test]
    fn serves_only_known_names() {
        assert!(script("/newtab/core.js").is_some_and(|b| b.contains("NyxNT")));
        assert!(script("newtab/picker.js").is_some());
        for bad in [
            "/newtab/../newtab.html",
            "/newtab/../../Cargo.toml",
            "/newtab/%2e%2e/newtab.html",
            "/newtab/core.js/",
            "/newtab/core.js?x",
            "/newtab//core.js",
            "/newtab/CORE.JS",
            "/newtab/",
            "/newtab",
            "/core.js",
            "/other/core.js",
            "newtab/newtab/core.js",
            "",
        ] {
            assert_eq!(script(bad), None, "{bad}");
        }
    }

    #[test]
    fn splash_whitelist() {
        assert!(splash_file("/splash/splash.js").is_some_and(|b| b.contains("NyxSplash")));
        assert!(splash_file("splash/splash.html").is_some_and(|b| b.contains("{{TOKENS}}")));
        for bad in [
            "/splash/../newtab.html",
            "/splash/splash.js/",
            "/splash/SPLASH.JS",
            "/splash/thumb-eclipse.jpg",
            "/splash//splash.js",
            "/splash/",
            "/splash.js",
            "/newtab/splash.js",
            "",
        ] {
            assert_eq!(splash_file(bad), None, "{bad}");
        }
        // Fichiers sur le disque = liste servie + vignettes.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/splash");
        let disk: BTreeSet<String> = std::fs::read_dir(dir)
            .expect("assets/splash")
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .collect();
        let mut listed: BTreeSet<String> = SPLASH_FILES.iter().map(|s| s.to_string()).collect();
        listed.extend(SPLASH_THUMBS.iter().map(|(n, _)| format!("thumb-{n}.jpg")));
        assert_eq!(disk, listed, "assets/splash ≠ liste blanche");
        for (name, jpg) in SPLASH_THUMBS {
            assert!(jpg.starts_with(&[0xFF, 0xD8]) && jpg.len() < 40_000, "{name} : JPEG léger");
        }
        // Page : seul splash.js, servi par la même liste.
        assert!(SPLASH_HTML.contains("<script src=\"/splash/splash.js\"></script>"));
        assert!(SPLASH_HTML.contains("script-src 'self'"));
        assert!(!SPLASH_JS.to_ascii_lowercase().contains("</script"), "recopiable en ligne");
        // Android : même liste.
        let start = ANDROID.find("SPLASH_FILES = setOf(").expect("liste Kotlin") + "SPLASH_FILES = setOf(".len();
        let list = &ANDROID[start..start + ANDROID[start..].find(')').unwrap()];
        let kotlin: BTreeSet<&str> = list.split(',').map(|s| s.trim().trim_matches('"')).filter(|s| !s.is_empty()).collect();
        assert_eq!(kotlin, SPLASH_FILES.iter().copied().collect::<BTreeSet<_>>());
    }

    #[test]
    fn scripts_can_be_inlined() {
        for (name, body) in SCRIPTS {
            assert!(!body.to_ascii_lowercase().contains("</script"), "{name} : fermerait la balise en ligne");
            assert!(!body.contains("<!--"), "{name}");
        }
        let html = inline_scripts(PAGE);
        assert!(!html.contains("src=\"/newtab/"), "toutes les balises remplacées");
        for (_, body) in SCRIPTS {
            assert!(html.contains(body));
        }
        assert_eq!(
            inline_scripts("a<script defer src=\"/newtab/evil.js\"></script>b<script defer src=\"x"),
            "ab<script defer src=\"x"
        );
    }
}
