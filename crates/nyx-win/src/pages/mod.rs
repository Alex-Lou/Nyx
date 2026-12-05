//! Pages internes dynamiques (`nyx://settings`, `nyx://bookmarks`,
//! `nyx://history`, `nyx://motsdepasse`) — rendu pur, testé sur l'hôte.
//! Favoris et historique réutilisent les rendus partagés de
//! `nyx_core::pages` ; les réglages ont un gabarit Windows rangé en
//! catégories repliables (`nyx_core::reglages`), avec recherche.

/// Page « Mots de passe » (sites et noms d'utilisateur, sans secret).
pub mod passwords;
/// Briques des catégories (cadre, ancres, lignes, sélecteur du splash).
pub mod sections;

use std::collections::BTreeMap;

use nyx_core::import::browsers::Detected;
use nyx_core::pages::history::{self, Item};
use nyx_core::splash::Choice;
use nyx_core::state::settings::AppSettings;
use nyx_core::theme;
use nyx_core::url::html_escape;
use vault::HistoryEntry;

use crate::devices::{self, DevicesUi};
use crate::nav::HISTORY_CLEAR_URL;
use sections::{anchor, category};

const SETTINGS_TEMPLATE: &str = include_str!("settings.html");

/// Nombre de visites affichées.
pub const HISTORY_SHOWN: usize = 200;

/// Page historique (lien « Tout effacer » = action interne en navigation
/// principale, revalidée par `nav::decide`).
pub fn history_html(entries: &[HistoryEntry]) -> String {
    let items: Vec<Item> = entries
        .iter()
        .map(|e| Item {
            url: e.url.clone(),
            title: e.title.clone(),
            when: e.visited_at.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string(),
        })
        .collect();
    history::html(&items, HISTORY_CLEAR_URL)
}

/// Morceaux de la page des Paramètres déjà rendus par leurs modules
/// (valeurs échappées par eux), et l'état propre à cette page.
#[derive(Debug, Default)]
pub struct Parts<'a> {
    /// Importer depuis un autre navigateur : navigateurs détectés.
    pub browsers: &'a [Detected],
    pub has_master: bool,
    pub devices: Option<&'a DevicesUi>,
    /// Carte « mise à jour disponible » (`update::top_card`, vide sinon).
    pub update_card: &'a str,
    /// Section des mises à jour (`update::section_html`).
    pub updates: &'a str,
    /// Une mise à jour attend : « Mises à jour » ouverte d'office.
    pub update_pending: bool,
    /// Version courante (« À propos »).
    pub version: &'a str,
    /// Adresses + sauvegarde du coffre (`coffre::section_html`).
    pub coffre: &'a str,
    /// Lignes des onglets (`session::restore_row`, `session::remote_row`).
    pub restore: &'a str,
    pub remote: &'a str,
    /// Raccourcis de l'accueil + exceptions d'assombrissement.
    pub raccourcis: &'a str,
    /// NyxGuard (`bouclier::section_html`) et économie de données.
    pub nyxguard: &'a str,
    pub datasaver: &'a str,
    /// Journal de diagnostic (`diagnostic::settings_section`).
    pub journal: &'a str,
    /// Identifiants enregistrés (nombre).
    pub logins: usize,
    pub splash: Choice,
    /// Résumé de chaque catégorie (identifiant → texte), facultatif.
    pub summaries: BTreeMap<&'static str, String>,
}

/// Page des Paramètres : barre de recherche, carte de mise à jour, puis
/// les catégories de `nyx_core::reglages` dans leur ordre.
pub fn settings_html(s: &AppSettings, p: &Parts<'_>) -> String {
    // Option du desktop sans interrupteur ici : renvoyée telle quelle,
    // sinon `apply_from_url` (case absente = false) l'effacerait.
    let keep = if s.reject_cookies { "<input type=\"hidden\" form=\"f\" name=\"rejectcookies\" value=\"true\">" } else { "" };
    let default_devices = DevicesUi::default();
    let bodies: [(&str, String); 9] = [
        ("maj", anchor("maj.auto maj.etat", p.updates)),
        (
            "apparence",
            [
                sections::splash_picker(p.splash),
                anchor("apparence.sombre", &crate::darken::settings_row(s.dark_websites)),
                anchor("apparence.raccourcis", p.raccourcis),
            ]
            .concat(),
        ),
        (
            "navigation",
            [
                sections::engine_row(s.search_engine.id()),
                sections::home_row(&s.home_url),
                anchor("navigation.onglets", p.restore),
                anchor("navigation.economie", p.datasaver),
            ]
            .concat(),
        ),
        (
            "confidentialite",
            [
                sections::adblock_row(s.adblock_enabled),
                anchor("confidentialite.niveau confidentialite.sites confidentialite.toujours", p.nyxguard),
                sections::third_party_row(s.block_third_party),
                sections::private_row(s.private_mode),
                anchor("confidentialite.suggestions", p.remote),
                anchor("confidentialite.pays", &countries_section()),
                keep.to_owned(),
            ]
            .concat(),
        ),
        (
            "coffre",
            [
                anchor("coffre.principal", &nyx_core::pages::master::section(p.has_master, "Windows")),
                sections::save_passwords_row(s.save_passwords),
                sections::passwords_row(p.logins),
                anchor("coffre.adresses coffre.sauvegarde", p.coffre),
                anchor("coffre.import", &import_section(p.browsers)),
            ]
            .concat(),
        ),
        ("appareils", anchor("appareils.lies", &devices::section_html(p.devices.unwrap_or(&default_devices)))),
        ("telechargements", sections::downloads_body()),
        ("aide", anchor("aide.journal", p.journal)),
        ("apropos", sections::about_body(p.version)),
    ];
    let categories: String = bodies
        .iter()
        .map(|(id, body)| {
            let summary = p.summaries.get(id).map_or("", String::as_str);
            category(id, summary, *id == "maj" && p.update_pending, body)
        })
        .collect();
    SETTINGS_TEMPLATE
        .replace("{{TOKENS}}", theme::ROOT)
        .replace("{{SPLASH_JS}}", nyx_core::newtab_assets::SPLASH_JS)
        .replace("{{UPDATE_CARD}}", p.update_card)
        .replace("{{CATEGORIES}}", &categories)
}

/// « Pays bloqués » : chaque case émet `nyx://guard/tld?t=…&on=0|1` (Nyx
/// revalide l'origine), appliquée tout de suite à tous les onglets.
fn countries_section() -> String {
    format!(
        "<section class=\"section\" id=\"pays\"><div class=\"section-head\">Pays bloqués</div><div class=\"divider\"></div>\
         <div class=\"row-text\"><div class=\"row-desc\">Les sites dont l'adresse se termine par un domaine coché sont bloqués \
         partout : pages, contenus intégrés, téléchargements, redirections, sans exception. Toujours bloqués : réseaux anonymes \
         et racines non officielles (.onion, .i2p, .loki, .bit…) et leurs passerelles web.</div>\
         <div class=\"row-desc warn\">Limite : seuls les noms sont filtrés. Un site de ces pays hébergé sous .com, ou joint par \
         son adresse IP, n'est pas détecté.</div></div>{}\
         <div class=\"row\"><div class=\"row-text\"></div>\
         <button type=\"button\" class=\"preset\" data-action=\"nyx://guard/tld-reset\">Revenir à la présélection</button></div></section>",
        countries_html(&nyx_core::guard_api::countries_json())
    )
}

/// « Importer » : autre navigateur (pastilles des navigateurs détectés),
/// capsule Linux, fichier CSV.
fn import_section(browsers: &[Detected]) -> String {
    format!(
        "<section class=\"section\" id=\"importer\"><div class=\"section-head\">Importer</div><div class=\"divider\"></div>\
         <div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">Importer depuis un autre navigateur</div>\
         <div class=\"row-desc\">Favoris, historique et mots de passe de Chrome, Brave, Edge, Opera, Vivaldi, Firefox… \
         Les mots de passe passent par un fichier exporté, guidé pas à pas.</div>\
         <div class=\"browsers\">{}</div></div>\
         <button type=\"button\" class=\"preset\" data-action=\"nyx://import/browsers\">Importer…</button></div>\
         <div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">Importer depuis la capsule Nyx (Linux)</div>\
         <div class=\"row-desc\">Mots de passe, favoris, historique et réglages du coffre WSL « NyxCapsule ». Le coffre source \
         n'est jamais modifié.</div></div>\
         <button type=\"button\" class=\"preset\" data-action=\"nyx://import/capsule\">Importer la capsule</button></div>\
         <div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">Mots de passe (fichier CSV)</div>\
         <div class=\"row-desc\">Export de Chrome, Brave, Edge, Opera, Vivaldi, Firefox, Safari, Bitwarden, 1Password ou KeePass : \
         le format est reconnu tout seul. Les identifiants déjà présents ne sont jamais remplacés.</div></div>\
         <button type=\"button\" class=\"preset\" data-action=\"nyx://import/passwords\">Choisir le fichier…</button></div></section>",
        crate::browser_import::settings_chips(browsers)
    )
}

/// Section « Pays bloqués » : régions repliables (`<details>`), un drapeau
/// par pays et une case par domaine national (`data-tld`, action
/// `nyx://guard/tld`). `json` : `guard_api::countries_json`.
pub fn countries_html(json: &str) -> String {
    let regions: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
    let text = |v: &serde_json::Value, k: &str| html_escape(v.get(k).and_then(|x| x.as_str()).unwrap_or(""));
    let mut out = String::new();
    for region in &regions {
        let countries = region.get("countries").and_then(|c| c.as_array()).cloned().unwrap_or_default();
        let on = |c: &serde_json::Value| {
            c.get("tlds").and_then(|t| t.as_array()).map_or(0, |t| t.iter().filter(|x| x["on"] == true).count())
        };
        let blocked: usize = countries.iter().map(on).sum();
        out.push_str(&format!(
            "<details class=\"region\"><summary>{} <span class=\"count\">({blocked} bloqués)</span></summary>",
            text(region, "region")
        ));
        for c in &countries {
            out.push_str(&format!(
                "<div class=\"country\"><span class=\"cname\">{} {}</span><span class=\"tlds\">",
                text(c, "flag"),
                text(c, "name")
            ));
            for t in c.get("tlds").and_then(|t| t.as_array()).into_iter().flatten() {
                let checked = if t["on"] == true { " checked" } else { "" };
                out.push_str(&format!(
                    "<label class=\"tld\"><input type=\"checkbox\" data-tld=\"{}\"{checked}>{}</label>",
                    text(t, "tld"),
                    text(t, "label")
                ));
            }
            out.push_str("</span></div>");
        }
        out.push_str("</details>");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn settings_reflect_values() {
        let s = AppSettings {
            home_url: "https://x.org/?a=\"><script>".into(),
            save_passwords: false,
            dark_websites: true,
            ..AppSettings::default()
        };
        let restore = crate::session::restore_row(crate::session::Prefs::default());
        let parts = Parts { restore: &restore, updates: "<section id=\"about\"></section>", ..Parts::default() };
        let html = settings_html(&s, &parts);
        assert!(!html.contains("{{"), "placeholders");
        assert!(html.contains("nyx://onglets/restore?on="), "ligne des onglets");
        assert!(html.contains("value=\"ddg\" checked"));
        assert!(html.contains("name=\"adblock\" value=\"true\" checked"));
        assert!(!html.contains("name=\"savepw\" value=\"true\" checked"));
        // Assombrissement : vraie case du formulaire (caché, champs reliés par form="f").
        assert!(html.contains("<input type=\"checkbox\" form=\"f\" name=\"dark\" value=\"true\" checked>"));
        assert!(!html.contains("type=\"hidden\" name=\"dark\""));
        assert!(html.contains("<form id=\"f\" hidden></form>"));
        assert!(!html.contains("\"><script>"));
        assert!(html.contains("Aucun navigateur détecté"));
        assert!(html.contains("data-action=\"nyx://import/browsers\""));
        assert!(html.contains("nyx://import/capsule"));
        assert!(html.contains("data-action=\"nyx://import/passwords\""));
        assert!(html.contains("Protection : session Windows"));
        assert!(html.contains("data-action=\"nyx://master/set\""));
        assert!(html.contains("Appareils liés") && html.contains("data-action=\"nyx://devices/pair\""));
        assert!(html.contains("<section id=\"about\"></section>"));
        assert!(html.contains("[data-toggle]"), "interrupteurs hors formulaire");
        assert!(html.contains("id=\"pays\"") && html.contains("data-tld=\"xn--p1ai\" checked>.рф"), "pays bloqués");
        assert!(html.contains("data-action=\"nyx://guard/tld-reset\""));
        // Script du splash recopié en ligne (aperçu) ; CSP : aucun script externe.
        assert!(html.contains("window.NyxSplash") && !html.contains("<script src="));
    }

    /// Catégories dans l'ordre de l'index, « Mises à jour » en tête,
    /// ouverte quand une mise à jour attend ; recherche en haut.
    #[test]
    fn categories_in_order() {
        let parts = Parts { update_card: "<div id=\"update-card\"></div>", update_pending: true, ..Parts::default() };
        let html = settings_html(&AppSettings::default(), &parts);
        let mut at = 0;
        for c in nyx_core::reglages::CATEGORIES {
            let pos = html.find(&format!("id=\"cat-{}\"", c.id)).unwrap_or_else(|| panic!("{}", c.id));
            assert!(pos > at, "ordre : {}", c.id);
            at = pos;
        }
        assert!(html.contains("<section class=\"cat open\" id=\"cat-maj\""));
        assert_eq!(html.matches("class=\"cat open\"").count(), 1);
        let search = html.find("id=\"q\"").expect("recherche");
        assert!(search < html.find("id=\"update-card\"").unwrap() && html.find("id=\"update-card\"").unwrap() < html.find("id=\"cat-maj\"").unwrap());
        let closed = settings_html(&AppSettings::default(), &Parts::default());
        assert!(!closed.contains("class=\"cat open\""));
        // Ancres de recherche : chaque réglage Windows est relié.
        for e in nyx_core::reglages::ENTRIES.iter().filter(|e| e.on & nyx_core::reglages::WINDOWS != 0) {
            let tagged = html.split("data-s=\"").skip(1).any(|t| t.split('"').next().unwrap().split(' ').any(|id| id == e.id));
            assert!(tagged, "{} sans ancre", e.id);
        }
    }

    #[test]
    fn countries_are_escaped_and_grouped() {
        let json = r#"[{"region":"Europe","countries":[{"iso":"ru","name":"<b>Russie</b>","flag":"🇷🇺","tlds":[{"tld":"ru","label":".ru","on":true},{"tld":"su","label":".su","on":false}]}]}]"#;
        let html = countries_html(json);
        assert!(html.contains("<summary>Europe <span class=\"count\">(1 bloqués)</span></summary>"), "{html}");
        assert!(html.contains("&lt;b&gt;Russie"));
        assert!(html.contains("data-tld=\"ru\" checked>.ru") && html.contains("data-tld=\"su\">.su"));
        assert_eq!(countries_html("pas du json"), "");
    }

    #[test]
    fn detected_browsers_are_chips() {
        let kind = nyx_core::import::browsers::kind("opera-gx").expect("kind");
        let d = [Detected { kind, profiles: Vec::new(), exe: Some(PathBuf::from("/x/opera.exe")) }];
        let html = settings_html(&AppSettings::default(), &Parts { browsers: &d, has_master: true, ..Parts::default() });
        assert!(html.contains("<span class=\"bdot\" style=\"background:#fa1e4e\">GX</span>Opera GX"), "{html}");
        assert!(!html.contains("Aucun navigateur détecté"));
        assert!(html.contains("data-action=\"nyx://master/remove\""));
    }

    /// Page complète (toutes les sections remplies) pour le banc
    /// Playwright `tests/chrome/run.mjs` : écrite dans `NYX_SETTINGS_OUT`
    /// si la variable existe.
    #[test]
    fn settings_page_for_harness() {
        use crate::bouclier::{datasaver_row, section_html, ListsStatus, Prefs, Section};
        use nyx_core::filter_lists::Level;
        let status = ListsStatus { updating: false, updated_at: 1_780_000_000, failed: vec!["urlhaus".into()] };
        let https = vec!["vieux-site.example".to_owned()];
        let guard = section_html(&Section {
            prefs: Prefs { level: Level::Standard, datasaver: false, total: 18_342 },
            status: &status,
            page_blocked: 23,
            allow: "lemonde.fr\nvideo.example\n",
            https: &https,
        });
        let tabs = crate::session::Prefs::default();
        let (restore, remote) = (crate::session::restore_row(tabs), crate::session::remote_row(tabs));
        let updater = crate::update::Updater::default();
        let updates = crate::update::section_html(&updater, true, true, Some("05/12/2026 09:12"));
        let raccourcis = crate::home::settings_section(nyx_core::home_shortcuts::Mode::Discret, 5, &crate::darken::forget_row(2));
        let coffre = crate::coffre::section_html(&[], true);
        let journal = crate::diagnostic::settings_section(None);
        let datasaver = datasaver_row(false);
        let summaries = BTreeMap::from([
            ("maj", "Nyx v0.15.4 · vérification automatique".to_owned()),
            ("apparence", "Constellation · sites assombris".to_owned()),
            ("navigation", "DuckDuckGo · onglets rouverts".to_owned()),
            ("confidentialite", "NyxGuard : Standard · 18\u{202f}342 bloquées".to_owned()),
            ("coffre", "Sans mot de passe principal · 12 identifiants".to_owned()),
            ("appareils", "Aucun appareil lié".to_owned()),
            ("telechargements", "Programmes vérifiés".to_owned()),
            ("aide", "Journal : mode normal".to_owned()),
            ("apropos", "Nyx v0.15.4 · une lumière plus douce".to_owned()),
        ]);
        let parts = Parts {
            updates: &updates,
            version: "v0.15.4",
            coffre: &coffre,
            restore: &restore,
            remote: &remote,
            raccourcis: &raccourcis,
            nyxguard: &guard,
            datasaver: &datasaver,
            journal: &journal,
            logins: 12,
            summaries,
            ..Parts::default()
        };
        let html = settings_html(&AppSettings::default(), &parts);
        assert!(html.contains("id=\"nyxguard\"") && html.find("id=\"nyxguard\"") < html.find("id=\"pays\""));
        assert!(!html.contains("{{"));
        if let Some(path) = std::env::var_os("NYX_SETTINGS_OUT") {
            std::fs::write(path, html).expect("page des Paramètres écrite");
        }
    }

    #[test]
    fn history_links_to_internal_clear() {
        let html = history_html(&[]);
        assert!(html.contains("href=\"https://nyx.localhost/history/clear\""));
    }
}
