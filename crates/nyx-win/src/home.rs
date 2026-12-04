//! Raccourcis de la page Nouvel onglet côté Windows — pont pur, testé sur
//! l'hôte. Modèle et format : `nyx_core::home_shortcuts` (partagé avec
//! Android, réglage du coffre `home_shortcuts`, synchronisé).
//!
//! • La page (`assets/newtab/shortcuts.js`) poste `{"nyx":"home","t":…}`
//!   sur le canal natif de l'onglet ; chaque message n'est accepté que si
//!   WebView2 dit qu'il vient de la page Nouvel onglet ET que l'onglet
//!   l'affiche encore ([`source_ok`]).
//! • Nyx lui répond par [`push_script`] : la page reçoit la charge utile de
//!   `home_shortcuts::payload` (raccourcis, mode, récents) et rien d'autre.
//!   Le script vérifie l'origine et le chemin avant d'appeler la page : une
//!   page web arrivée entre-temps dans l'onglet ne reçoit rien.
//! • Icônes : favicon reçue par WebView2 en visitant le site (jamais
//!   téléchargée ailleurs), réduite à [`ICON_PX`] px, PNG de
//!   [`MAX_ICON_BYTES`] au plus, gardée dans le coffre sous une clé
//!   `local.` (chiffrée, jamais synchronisée), comme Android la garde sur
//!   l'appareil.

use base64::Engine as _;
use serde::Deserialize;

use nyx_core::home_shortcuts::{self as hs, Mode, Shortcut};

use crate::nav;

/// Mode d'affichage (réglage propre à l'appareil, comme Android).
pub const MODE_KEY: &str = "local.home_shortcuts_mode";
/// Icônes des raccourcis : `{hôte: PNG base64}` (propres à l'appareil).
pub const ICONS_KEY: &str = "local.home_shortcut_icons";
/// Côté des icônes gardées (px).
pub const ICON_PX: u32 = 48;
/// Taille maximale d'une icône gardée (PNG).
pub const MAX_ICON_BYTES: usize = 12 * 1024;
/// Favicon brute lue au plus (avant réduction).
pub const MAX_FAVICON_BYTES: usize = 256 * 1024;
/// Message de la page, au plus (un nom et une adresse).
pub const MAX_MESSAGE: usize = 4 * 1024;

/// Message de la page Nouvel onglet.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", deny_unknown_fields)]
pub enum HomeMsg {
    /// Page prête : envoyer la liste.
    Get { nyx: Tag },
    /// « + Ajouter » : adresse et nom saisis dans la page.
    Add {
        nyx: Tag,
        u: String,
        #[serde(default)]
        n: String,
    },
    Rename { nyx: Tag, i: usize, n: String },
    Move { nyx: Tag, i: usize, to: usize },
    Remove { nyx: Tag, i: usize },
}

/// Champ `"nyx":"home"` (marque du canal).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tag {
    Home,
}

/// Message de la page, ou `None` (autre canal, trop long, mal formé).
pub fn parse_message(raw: &str) -> Option<HomeMsg> {
    if raw.len() > MAX_MESSAGE || !raw.contains("\"home\"") {
        return None;
    }
    serde_json::from_str(raw).ok()
}

/// Émetteur légitime : la page Nouvel onglet (selon WebView2), affichée
/// par l'onglet.
pub fn source_ok(source: &str, tab_url: &str) -> bool {
    nav::is_newtab(source) && nav::is_newtab(tab_url)
}

/// Liste des raccourcis → nouvelle liste après le message (`None` : rien
/// à écrire). `Get` n'écrit jamais.
pub fn apply(list: &[Shortcut], msg: &HomeMsg) -> Result<Option<Vec<Shortcut>>, hs::AddResult> {
    Ok(match msg {
        HomeMsg::Get { .. } => None,
        HomeMsg::Add { u, n, .. } => match hs::add(list, u, n) {
            hs::AddResult::Added(next) => Some(next),
            other => return Err(other),
        },
        HomeMsg::Rename { i, n, .. } => hs::rename(list, *i, n),
        HomeMsg::Move { i, to, .. } => hs::move_item(list, *i, *to),
        HomeMsg::Remove { i, .. } => hs::remove(list, *i),
    })
}

/// Mode lu dans le coffre (défaut : bande discrète + panneau).
pub fn mode_of(raw: Option<&str>) -> Mode {
    raw.and_then(Mode::parse).unwrap_or_default()
}

/// Script qui remet la charge utile à la page Nouvel onglet affichée — et
/// seulement à elle (origine + chemin vérifiés dans la page).
pub fn push_script(payload: &str) -> String {
    format!(
        "(function(){{if(location.origin!=='https://nyx.localhost'||!/^\\/(newtab\\/?)?$/.test(location.pathname))return;\
         if(typeof window.nyxHome==='function')window.nyxHome({});}})()",
        crate::ipc::js_literal(payload)
    )
}

/// Icônes gardées : `{hôte: base64}` → paires, PNG bornés seulement.
pub fn decode_icons(raw: &str) -> Vec<(String, Vec<u8>)> {
    let map: std::collections::BTreeMap<String, String> = serde_json::from_str(raw).unwrap_or_default();
    map.into_iter()
        .filter_map(|(host, b64)| {
            let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
            (is_png(&bytes) && bytes.len() <= MAX_ICON_BYTES).then_some((host, bytes))
        })
        .collect()
}

/// Paires → valeur du coffre, en ne gardant que les hôtes de `list`.
pub fn encode_icons(icons: &[(String, Vec<u8>)], list: &[Shortcut]) -> String {
    let keep: Vec<String> = list.iter().filter_map(|s| hs::icon_key(&s.url)).collect();
    let map: std::collections::BTreeMap<&str, String> = icons
        .iter()
        .filter(|(h, _)| keep.contains(h))
        .map(|(h, b)| (h.as_str(), base64::engine::general_purpose::STANDARD.encode(b)))
        .collect();
    serde_json::to_string(&map).unwrap_or_else(|_| "{}".into())
}

/// URI `data:` d'une icône (la page n'accepte que `img-src data:`).
pub fn data_uri(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png))
}

fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

/// Favicon brute (PNG rendu par WebView2) → icône de [`ICON_PX`] px,
/// [`MAX_ICON_BYTES`] au plus ; `None` si illisible ou trop lourde.
pub fn shrink_icon(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() > MAX_FAVICON_BYTES || !is_png(raw) {
        return None;
    }
    let img = image::load_from_memory_with_format(raw, image::ImageFormat::Png).ok()?;
    if img.width() == 0 || img.height() == 0 || img.width() > 1024 || img.height() > 1024 {
        return None;
    }
    let small = img.resize_exact(ICON_PX, ICON_PX, image::imageops::FilterType::Triangle).into_rgba8();
    let mut out = std::io::Cursor::new(Vec::new());
    small.write_to(&mut out, image::ImageFormat::Png).ok()?;
    let out = out.into_inner();
    (out.len() <= MAX_ICON_BYTES).then_some(out)
}

/// Section « Raccourcis de l'accueil » des Paramètres (hors formulaire des
/// réglages : chaque choix émet `nyx://confort/raccourcis?mode=…`) ;
/// `extra` : lignes ajoutées en fin de section.
pub fn settings_section(mode: Mode, count: usize, extra: &str) -> String {
    let chips: String = Mode::ALL
        .iter()
        .map(|m| {
            let checked = if *m == mode { " checked" } else { "" };
            format!(
                "<label><input type=\"radio\" name=\"scmode\" data-scmode=\"{}\"{checked}><span class=\"chip\">{}</span></label>",
                m.id(),
                m.label()
            )
        })
        .collect();
    format!(
        "<section class=\"section\" id=\"raccourcis\">\
         <div class=\"section-head\">Raccourcis de l'accueil</div><div class=\"divider\"></div>\
         <div class=\"stack\"><div class=\"row-text\"><div class=\"row-label\">Affichage sur la page Nouvel onglet</div>\
         <div class=\"row-desc\">{} raccourcis au plus ({count} pour l'instant), gardés dans le coffre et synchronisés avec \
         le téléphone. Clic droit sur un raccourci : renommer, déplacer, retirer ; menu ⋮ › « Ajouter à l'accueil ».</div></div>\
         <div class=\"chips\">{chips}</div></div>{extra}</section>",
        hs::MAX
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_page_messages() {
        assert_eq!(parse_message(r#"{"nyx":"home","t":"get"}"#), Some(HomeMsg::Get { nyx: Tag::Home }));
        assert_eq!(
            parse_message(r#"{"nyx":"home","t":"move","i":0,"to":3}"#),
            Some(HomeMsg::Move { nyx: Tag::Home, i: 0, to: 3 })
        );
        assert_eq!(
            parse_message(r#"{"nyx":"home","t":"add","u":"https://a.fr"}"#),
            Some(HomeMsg::Add { nyx: Tag::Home, u: "https://a.fr".into(), n: String::new() })
        );
        for bad in [
            "",
            r#"{"nyx":"action","url":"nyx://apply"}"#,
            r#"{"nyx":"home"}"#,
            r#"{"nyx":"home","t":"remove"}"#,
            r#"{"nyx":"home","t":"remove","i":-1}"#,
            r#"{"nyx":"home","t":"get","vault":"all"}"#,
            r#"{"nyx":"other","t":"get","x":"home"}"#,
            r#"{"t":"get"}"#,
        ] {
            assert_eq!(parse_message(bad), None, "{bad}");
        }
        let big = format!(r#"{{"nyx":"home","t":"add","u":"{}"}}"#, "a".repeat(MAX_MESSAGE));
        assert_eq!(parse_message(&big), None);
    }

    #[test]
    fn only_the_newtab_page_may_talk() {
        assert!(source_ok(nav::NEWTAB_URL, nav::NEWTAB_URL));
        assert!(source_ok("https://nyx.localhost/", "https://nyx.localhost/newtab"));
        for (src, tab) in [
            ("https://evil.example/", nav::NEWTAB_URL),
            (nav::NEWTAB_URL, "https://evil.example/"),
            ("https://nyx.localhost/settings", "https://nyx.localhost/settings"),
            ("https://nyx.localhost/nyxguard/blocked?u=x", "https://nyx.localhost/nyxguard/blocked?u=x"),
            ("https://nyx.localhost/lecture?a=1", "https://nyx.localhost/lecture?a=1"),
        ] {
            assert!(!source_ok(src, tab), "{src} {tab}");
        }
    }

    #[test]
    fn applies_edits() {
        let list = hs::decode(r#"{"s":[{"t":"A","u":"https://a.fr"},{"t":"B","u":"https://b.fr"}]}"#);
        assert_eq!(apply(&list, &HomeMsg::Get { nyx: Tag::Home }), Ok(None));
        let moved = apply(&list, &HomeMsg::Move { nyx: Tag::Home, i: 1, to: 0 }).unwrap().unwrap();
        assert_eq!(moved[0].title, "B");
        assert_eq!(apply(&list, &HomeMsg::Remove { nyx: Tag::Home, i: 7 }), Ok(None));
        assert_eq!(
            apply(&list, &HomeMsg::Add { nyx: Tag::Home, u: "https://a.fr/".into(), n: String::new() }),
            Err(hs::AddResult::Exists)
        );
        let added = apply(&list, &HomeMsg::Add { nyx: Tag::Home, u: "https://c.fr".into(), n: "C".into() }).unwrap().unwrap();
        assert_eq!(added.len(), 3);
        assert_eq!(mode_of(None), Mode::Discret);
        assert_eq!(mode_of(Some("off")), Mode::Off);
        assert_eq!(mode_of(Some("x")), Mode::Discret);
    }

    #[test]
    fn push_script_checks_the_page() {
        let js = push_script(r#"{"t":"list","items":[{"t":"</script><x>"}]}"#);
        assert!(js.contains("location.origin!=='https://nyx.localhost'"));
        assert!(js.contains("window.nyxHome(\"{"), "{js}");
        assert!(!js.contains("</script>"), "{js}");
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 90, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn icons_are_small_pngs_kept_per_shortcut() {
        let raw = png(256, 256);
        let small = shrink_icon(&raw).expect("icône");
        let back = image::load_from_memory(&small).unwrap();
        assert_eq!((back.width(), back.height()), (ICON_PX, ICON_PX));
        assert!(small.len() <= MAX_ICON_BYTES);
        assert_eq!(shrink_icon(b"GIF89a...."), None);
        assert_eq!(shrink_icon(&png(2000, 10)), None);
        assert_eq!(shrink_icon(&[]), None);

        let list = hs::decode(r#"{"s":[{"t":"A","u":"https://www.a.fr"}]}"#);
        let stored = encode_icons(&[("a.fr".into(), small.clone()), ("b.fr".into(), small.clone())], &list);
        assert!(stored.contains("\"a.fr\"") && !stored.contains("b.fr"), "seuls les raccourcis gardent une icône");
        assert_eq!(decode_icons(&stored), vec![("a.fr".to_string(), small.clone())]);
        assert!(decode_icons(r#"{"a.fr":"PHNjcmlwdD4="}"#).is_empty(), "pas un PNG");
        assert!(decode_icons("n'importe quoi").is_empty());
        assert!(data_uri(&small).starts_with("data:image/png;base64,iVBORw0KGgo"));
    }

    #[test]
    fn settings_section_lists_modes() {
        let html = settings_section(Mode::Focus, 3, "<p>x</p>");
        assert!(html.ends_with("<p>x</p></section>"));
        assert!(html.contains("data-scmode=\"focus\" checked"));
        assert!(html.contains("Bande discrète + panneau") && html.contains("Masqués"));
        assert!(html.contains("(3 pour l'instant)"));
    }
}
