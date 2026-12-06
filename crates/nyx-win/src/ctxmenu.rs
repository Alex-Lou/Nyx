//! Menu du clic droit dans une page — modèle pur, testé sur l'hôte.
//!
//! Le menu contextuel d'Edge n'apparaît jamais : `webview2` intercepte
//! `ContextMenuRequested` (le menu par défaut est marqué « traité », sa
//! réponse est retenue par un report WebView2), puis Nyx affiche le sien
//! dans le chrome, au même style que le menu ⋮ (chrome agrandi et découpé
//! au rectangle du menu, comme pour ⋮).
//!
//! Entrées selon ce qui est sous la souris ([`Target`]) :
//! • lien : « Ouvrir le lien dans un nouvel onglet », « Copier le lien » ;
//! • image : « Enregistrer l'image… », « Copier l'image » ;
//! • texte sélectionné : « Copier », « Rechercher « … » » ;
//! • champ de saisie : « Couper », « Copier », « Coller », « Tout
//!   sélectionner » ;
//! • ailleurs : « Précédent », « Suivant », « Actualiser ».
//!
//! Les commandes d'édition (copier, coller, enregistrer l'image…) sont
//! celles du moteur, exécutées par leur identifiant (`SetSelectedCommandId`,
//! [`CtxCmd::engine_name`]) : aucune lecture du presse-papiers par Nyx.
//! Une entrée n'est proposée que si le moteur l'a lui-même prévue (et
//! active : « Coller » grisé quand le presse-papiers est vide). Ouvrir le
//! lien, rechercher, précédent / suivant / actualiser : actions de Nyx.
//! « Inspecter » : jamais (outils de développement coupés en production).

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

/// Largeur logique du menu (px CSS, `#ctx` dans chrome.css).
pub const WIDTH: f64 = 248.0;
/// Hauteur d'une entrée, d'un séparateur, marge intérieure verticale
/// totale : mêmes valeurs que le menu ⋮ (`crate::menu`).
pub const ITEM_HEIGHT: f64 = crate::menu::ITEM_HEIGHT;
pub const SEPARATOR_HEIGHT: f64 = crate::menu::SEPARATOR_HEIGHT;
pub const PADDING: f64 = crate::menu::PADDING;
/// Écart minimal entre le menu et le bord de la fenêtre.
pub const EDGE: f64 = 4.0;
/// Texte sélectionné montré au plus (caractères) dans « Rechercher ».
const SEARCH_SHOWN: usize = 24;
/// Texte sélectionné envoyé au moteur de recherche au plus (caractères).
const SEARCH_MAX: usize = 400;

/// Commande du menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CtxCmd {
    OpenLinkTab,
    CopyLink,
    SaveImage,
    CopyImage,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Search,
    Back,
    Forward,
    Reload,
}

impl CtxCmd {
    /// Commande du moteur à exécuter (nom WebView2 de l'entrée de son menu
    /// par défaut), `None` : action de Nyx.
    pub fn engine_name(self) -> Option<&'static str> {
        Some(match self {
            Self::CopyLink => "copyLinkLocation",
            Self::SaveImage => "saveImageAs",
            Self::CopyImage => "copyImage",
            Self::Cut => "cut",
            Self::Copy => "copy",
            Self::Paste => "paste",
            Self::SelectAll => "selectAll",
            Self::OpenLinkTab | Self::Search | Self::Back | Self::Forward | Self::Reload => return None,
        })
    }
}

/// Ce qui est sous la souris (lu dans `ICoreWebView2ContextMenuTarget`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Target {
    /// Lien (http/https seulement, sinon vide).
    pub link: String,
    /// Image sous la souris.
    pub image: bool,
    /// Texte sélectionné (vide sinon).
    pub selection: String,
    /// Champ de saisie.
    pub editable: bool,
}

/// Entrée du menu par défaut du moteur : `(nom, active)`.
pub type EngineItem = (String, bool);

/// Entrée affichée.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CtxEntry {
    pub cmd: CtxCmd,
    pub label: Cow<'static, str>,
    pub enabled: bool,
    /// Séparateur avant l'entrée.
    pub sep: bool,
}

/// Menu ouvert tel qu'envoyé au chrome (position en px CSS du chrome).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CtxView {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub items: Vec<CtxEntry>,
}

impl Eq for CtxView {}

/// Adresse de lien gardée : web seulement (ni `javascript:`, ni `file:`).
pub fn web_link(uri: &str) -> String {
    let web = matches!(nyx_core::url::scheme_of(uri).as_deref(), Some("http" | "https"));
    if web { uri.to_owned() } else { String::new() }
}

/// « Rechercher « début de la sélection… » ».
fn search_label(selection: &str) -> String {
    let one_line = selection.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut shown: String = one_line.chars().take(SEARCH_SHOWN).collect();
    if one_line.chars().count() > SEARCH_SHOWN {
        shown.push('…');
    }
    format!("Rechercher « {shown} »")
}

/// Texte à chercher (une ligne, borné), vide : rien à chercher.
pub fn search_text(selection: &str) -> String {
    selection.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(SEARCH_MAX).collect()
}

/// Entrées du menu pour `target`. `engine` : entrées que le moteur a
/// prévues ; une commande du moteur absente n'est pas proposée.
/// `(back, forward)` : historique de l'onglet.
pub fn entries(target: &Target, engine: &[EngineItem], back: bool, forward: bool) -> Vec<CtxEntry> {
    let mut b = Builder { out: Vec::new(), engine, fresh: true };
    if !target.link.is_empty() {
        b.group();
        b.add(CtxCmd::OpenLinkTab, Cow::Borrowed("Ouvrir le lien dans un nouvel onglet"), true);
        b.engine(CtxCmd::CopyLink, "Copier le lien");
    }
    if target.image {
        b.group();
        b.engine(CtxCmd::SaveImage, "Enregistrer l'image…");
        b.engine(CtxCmd::CopyImage, "Copier l'image");
    }
    let search = search_text(&target.selection);
    if target.editable {
        b.group();
        b.engine(CtxCmd::Cut, "Couper");
        b.engine(CtxCmd::Copy, "Copier");
        b.engine(CtxCmd::Paste, "Coller");
        b.engine(CtxCmd::SelectAll, "Tout sélectionner");
    } else if !search.is_empty() {
        b.group();
        b.engine(CtxCmd::Copy, "Copier");
        b.add(CtxCmd::Search, Cow::Owned(search_label(&search)), true);
    }
    if b.out.is_empty() {
        b.group();
        b.add(CtxCmd::Back, Cow::Borrowed("Précédent"), back);
        b.add(CtxCmd::Forward, Cow::Borrowed("Suivant"), forward);
        b.add(CtxCmd::Reload, Cow::Borrowed("Actualiser"), true);
    }
    b.out
}

/// Construction des entrées, groupes séparés par un trait.
struct Builder<'a> {
    out: Vec<CtxEntry>,
    engine: &'a [EngineItem],
    /// Prochaine entrée = début d'un groupe.
    fresh: bool,
}

impl Builder<'_> {
    fn group(&mut self) {
        self.fresh = true;
    }

    fn add(&mut self, cmd: CtxCmd, label: Cow<'static, str>, enabled: bool) {
        let sep = self.fresh && !self.out.is_empty();
        self.fresh = false;
        self.out.push(CtxEntry { cmd, label, enabled, sep });
    }

    /// Commande du moteur, seulement s'il l'a prévue (grisée si inactive).
    fn engine(&mut self, cmd: CtxCmd, label: &'static str) {
        let Some(name) = cmd.engine_name() else { return };
        if let Some((_, on)) = self.engine.iter().find(|(n, _)| n == name) {
            let on = *on;
            self.add(cmd, Cow::Borrowed(label), on);
        }
    }
}

/// Hauteur du menu.
pub fn height(items: &[CtxEntry]) -> f64 {
    let seps = items.iter().filter(|e| e.sep).count() as f64;
    PADDING + items.len() as f64 * ITEM_HEIGHT + seps * SEPARATOR_HEIGHT
}

/// Position du menu (px CSS) pour un clic en `(x, y)` dans une fenêtre
/// `width` × `height` : à droite et sous le pointeur, retourné vers la
/// gauche / le haut s'il déborderait, toujours dans la fenêtre.
pub fn place(x: f64, y: f64, h: f64, width: f64, height: f64) -> (f64, f64) {
    let w = WIDTH.min(width);
    let x = if x + w + EDGE > width { x - w } else { x };
    let y = if y + h + EDGE > height { y - h } else { y };
    let clamp = |v: f64, max: f64| v.min(max).max(0.0);
    (clamp(x, width - w), clamp(y, height - h))
}

/// Rectangle du menu ouvert (région du chrome), px CSS.
pub fn rect(view: &CtxView, width: f64) -> (f64, f64, f64, f64) {
    (view.x, view.y, WIDTH.min(width), height(&view.items))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(names: &[&str]) -> Vec<EngineItem> {
        names.iter().map(|n| ((*n).to_owned(), true)).collect()
    }

    const ALL: &[&str] = &["back", "forward", "reload", "copyLinkLocation", "openLinkInNewWindow", "saveImageAs", "copyImage", "cut", "copy", "paste", "selectAll", "inspectElement", "print", "saveAs", "createQrCode"];

    fn cmds(e: &[CtxEntry]) -> Vec<CtxCmd> {
        e.iter().map(|e| e.cmd).collect()
    }

    #[test]
    fn link_image_selection_and_field() {
        let link = Target { link: "https://a.example/x".into(), ..Default::default() };
        let e = entries(&link, &engine(ALL), true, false);
        assert_eq!(cmds(&e), [CtxCmd::OpenLinkTab, CtxCmd::CopyLink]);
        assert_eq!(e[0].label, "Ouvrir le lien dans un nouvel onglet");
        assert!(!e[0].sep && !e[1].sep);

        let img = Target { link: "https://a.example/".into(), image: true, ..Default::default() };
        let e = entries(&img, &engine(ALL), false, false);
        assert_eq!(cmds(&e), [CtxCmd::OpenLinkTab, CtxCmd::CopyLink, CtxCmd::SaveImage, CtxCmd::CopyImage]);
        assert!(e[2].sep && !e[3].sep, "séparateur entre lien et image");

        let sel = Target { selection: "  Bonjour\n le   monde entier, et bien plus encore ".into(), ..Default::default() };
        let e = entries(&sel, &engine(ALL), false, false);
        assert_eq!(cmds(&e), [CtxCmd::Copy, CtxCmd::Search]);
        assert_eq!(e[1].label, "Rechercher « Bonjour le monde entier,… »");
        assert_eq!(search_text(&sel.selection), "Bonjour le monde entier, et bien plus encore");

        let field = Target { editable: true, selection: "x".into(), ..Default::default() };
        let mut eng = engine(ALL);
        eng.iter_mut().find(|(n, _)| n == "paste").unwrap().1 = false;
        let e = entries(&field, &eng, false, false);
        assert_eq!(cmds(&e), [CtxCmd::Cut, CtxCmd::Copy, CtxCmd::Paste, CtxCmd::SelectAll]);
        assert!(!e[2].enabled, "Coller grisé : presse-papiers vide");
    }

    #[test]
    fn page_background_and_missing_engine_items() {
        let e = entries(&Target::default(), &engine(ALL), true, false);
        assert_eq!(cmds(&e), [CtxCmd::Back, CtxCmd::Forward, CtxCmd::Reload]);
        assert!(e[0].enabled && !e[1].enabled && e[2].enabled);
        // Le moteur n'a rien prévu : seules les actions de Nyx restent.
        let link = Target { link: "https://a.example/".into(), image: true, ..Default::default() };
        assert_eq!(cmds(&entries(&link, &[], false, false)), [CtxCmd::OpenLinkTab]);
        let field = Target { editable: true, ..Default::default() };
        assert_eq!(cmds(&entries(&field, &[], false, false)), [CtxCmd::Back, CtxCmd::Forward, CtxCmd::Reload]);
        // Jamais « Inspecter », « Imprimer », QR code… d'Edge.
        for t in [Target::default(), link, field] {
            for entry in entries(&t, &engine(ALL), true, true) {
                assert!(!entry.label.contains("Inspecter") && !entry.label.contains("Imprimer"));
            }
        }
    }

    #[test]
    fn only_web_links_are_kept() {
        assert_eq!(web_link("https://a.example/"), "https://a.example/");
        assert_eq!(web_link("http://a.example/"), "http://a.example/");
        for bad in ["javascript:alert(1)", "file:///C:/x", "data:text/html,x", "nyx://settings", ""] {
            assert_eq!(web_link(bad), "", "{bad}");
        }
    }

    #[test]
    fn engine_names_match_webview2() {
        assert_eq!(CtxCmd::Copy.engine_name(), Some("copy"));
        assert_eq!(CtxCmd::Paste.engine_name(), Some("paste"));
        assert_eq!(CtxCmd::CopyLink.engine_name(), Some("copyLinkLocation"));
        assert_eq!(CtxCmd::SaveImage.engine_name(), Some("saveImageAs"));
        assert_eq!(CtxCmd::OpenLinkTab.engine_name(), None);
        let cmd: CtxCmd = serde_json::from_str("\"openLinkTab\"").unwrap();
        assert_eq!(cmd, CtxCmd::OpenLinkTab);
    }

    /// Menus pour le banc Playwright `tests/chrome/ctxmenu.mjs` : écrits
    /// dans le dossier `NYX_CTXMENU_OUT` si la variable existe
    /// (`<nom>.json` : vue + hauteur calculée par Rust).
    #[test]
    fn views_for_harness() {
        let mut field_engine = engine(ALL);
        field_engine.iter_mut().find(|(n, _)| n == "paste").unwrap().1 = false;
        type Case = (&'static str, Target, Vec<EngineItem>, (f64, f64));
        let cases: [Case; 5] = [
            ("lien", Target { link: "https://a.example/".into(), ..Default::default() }, engine(ALL), (300.0, 200.0)),
            ("image-lien", Target { link: "https://a.example/".into(), image: true, ..Default::default() }, engine(ALL), (500.0, 300.0)),
            ("selection", Target { selection: "Nyx, le navigateur de la nuit étoilée".into(), ..Default::default() }, engine(ALL), (640.0, 400.0)),
            ("champ", Target { editable: true, ..Default::default() }, field_engine, (200.0, 500.0)),
            ("page-coin", Target::default(), engine(ALL), (1270.0, 790.0)),
        ];
        for (i, (name, target, eng, (x, y))) in cases.into_iter().enumerate() {
            let items = entries(&target, &eng, true, false);
            let h = height(&items);
            let (x, y) = place(x, y, h, 1280.0, 800.0);
            let view = CtxView { id: i as u32 + 1, x, y, items };
            let json = serde_json::json!({ "view": view, "h": h, "w": WIDTH });
            if let Some(dir) = std::env::var_os("NYX_CTXMENU_OUT") {
                let path = std::path::PathBuf::from(dir).join(format!("{name}.json"));
                std::fs::write(path, json.to_string()).expect("menu écrit");
            }
        }
    }

    #[test]
    fn placement_stays_in_the_window() {
        let h = height(&entries(&Target::default(), &[], false, false));
        assert_eq!(h, PADDING + 3.0 * ITEM_HEIGHT);
        assert_eq!(place(100.0, 200.0, h, 1280.0, 800.0), (100.0, 200.0));
        // Bord droit / bas : retourné.
        assert_eq!(place(1200.0, 780.0, h, 1280.0, 800.0), (1200.0 - WIDTH, 780.0 - h));
        // Fenêtre minuscule : collé en haut à gauche.
        assert_eq!(place(10.0, 10.0, 500.0, 200.0, 300.0), (0.0, 0.0));
        let view = CtxView { id: 1, x: 5.0, y: 6.0, items: entries(&Target::default(), &[], false, false) };
        assert_eq!(rect(&view, 1280.0), (5.0, 6.0, WIDTH, h));
    }
}
