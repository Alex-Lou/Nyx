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
