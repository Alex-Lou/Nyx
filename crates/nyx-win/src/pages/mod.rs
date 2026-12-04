//! Pages internes dynamiques (`nyx://settings`, `nyx://bookmarks`,
//! `nyx://history`) — rendu pur, testé sur l'hôte. Favoris et historique
//! réutilisent les rendus partagés de `nyx_core::pages` ; les réglages ont un
//! gabarit Windows (options réellement implémentées ici + imports).

use nyx_core::import::chrome::ChromeProfile;
use nyx_core::pages::history::{self, Item};
use nyx_core::state::settings::AppSettings;
use nyx_core::theme;
use nyx_core::url::{form_encode, html_escape};
use vault::HistoryEntry;

use crate::devices::{self, DevicesUi};
use crate::import_chrome;
use crate::nav::HISTORY_CLEAR_URL;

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

/// Page réglages avec les valeurs courantes, les profils Chrome détectés,
/// l'état du mot de passe principal (`has_master`), les appareils liés et
/// la section « À propos » (`about`, déjà rendue par `update::section_html`).
pub fn settings_html(
    s: &AppSettings,
    profiles: &[ChromeProfile],
    has_master: bool,
    devices: &DevicesUi,
    about: &str,
    coffre: &str,
    onglets: &str,
) -> String {
    let chk = |on: bool| if on { " checked" } else { "" };
    let engine = s.search_engine.id();
    // Options du desktop sans interrupteur ici : renvoyées telles quelles,
    // sinon `apply_from_url` (case absente = false) les effacerait.
    let mut keep = String::new();
    for (name, on) in [("dark", s.dark_websites), ("rejectcookies", s.reject_cookies)] {
        if on {
            keep.push_str(&format!("<input type=\"hidden\" name=\"{name}\" value=\"true\">"));
        }
    }
    let chrome = if profiles.is_empty() {
        "<span class=\"none\">Aucun profil Chrome détecté</span>".to_string()
    } else {
        profiles
            .iter()
            .map(|p| {
                let action = format!("nyx://import/chrome?profile={}", form_encode(&import_chrome::dir_name(p)));
                format!(
                    "<button type=\"button\" class=\"preset\" data-action=\"{}\">{}</button>",
                    html_escape(&action),
                    html_escape(&p.label)
                )
            })
            .collect()
    };
    SETTINGS_TEMPLATE
        .replace("{{TOKENS}}", theme::ROOT)
        .replace("{{ENGINE_DDG}}", chk(engine == "ddg"))
        .replace("{{ENGINE_BRAVE}}", chk(engine == "brave"))
        .replace("{{ENGINE_ECOSIA}}", chk(engine == "ecosia"))
        .replace("{{HOME_URL}}", &html_escape(&s.home_url))
        .replace("{{ADBLOCK}}", chk(s.adblock_enabled))
        .replace("{{BLOCKAUTH}}", chk(s.block_third_party))
        .replace("{{SAVEPW}}", chk(s.save_passwords))
        .replace("{{PRIVATE}}", chk(s.private_mode))
        .replace("{{KEEP}}", &keep)
        .replace("{{CHROME_PROFILES}}", &chrome)
        .replace("{{MASTER}}", &nyx_core::pages::master::section(has_master, "Windows"))
        .replace("{{DEVICES}}", &devices::section_html(devices))
        .replace("{{COFFRE}}", coffre)
        .replace("{{ONGLETS}}", onglets)
        .replace("{{ABOUT}}", about)
        .replace("{{COUNTRIES}}", &countries_html(&nyx_core::guard_api::countries_json()))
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
        let onglets = crate::session::settings_section(crate::session::Prefs::default());
        let html = settings_html(&s, &[], false, &DevicesUi::default(), "<section id=\"about\"></section>", "", &onglets);
        assert!(!html.contains("{{"), "placeholders");
        assert!(html.contains("id=\"onglets\"") && html.contains("nyx://onglets/restore?on="), "section Onglets");
        assert!(html.contains("value=\"ddg\" checked"));
        assert!(html.contains("name=\"adblock\" value=\"true\" checked"));
        assert!(!html.contains("name=\"savepw\" value=\"true\" checked"));
        assert!(html.contains("<input type=\"hidden\" name=\"dark\" value=\"true\">"));
        assert!(!html.contains("\"><script>"));
        assert!(html.contains("Aucun profil Chrome"));
        assert!(html.contains("nyx://import/capsule"));
        assert!(html.contains("data-action=\"nyx://import/passwords\""));
        assert!(html.contains("Protection : session Windows"));
        assert!(html.contains("data-action=\"nyx://master/set\""));
        assert!(html.contains("Appareils liés") && html.contains("data-action=\"nyx://devices/pair\""));
        assert!(html.contains("<section id=\"about\"></section>"));
        assert!(html.contains("[data-toggle]"), "interrupteurs hors formulaire");
        assert!(html.contains("id=\"pays\"") && html.contains("data-tld=\"xn--p1ai\" checked>.рф"), "pays bloqués");
        assert!(html.contains("data-action=\"nyx://guard/tld-reset\""));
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
    fn chrome_profiles_are_escaped_buttons() {
        let p = ChromeProfile {
            label: "<i>Profile 1</i> (Chrome)".into(),
            dir: PathBuf::from("/u").join("Profile 1"),
            has_bookmarks: true,
            has_history: true,
        };
        let html = settings_html(&AppSettings::default(), &[p], true, &DevicesUi::default(), "", "", "");
        assert!(html.contains("data-action=\"nyx://import/chrome?profile=Profile+1\""), "{html}");
        assert!(html.contains("&lt;i&gt;Profile 1"));
        assert!(html.contains("data-action=\"nyx://master/remove\""));
    }

    #[test]
    fn history_links_to_internal_clear() {
        let html = history_html(&[]);
        assert!(html.contains("href=\"https://nyx.localhost/history/clear\""));
    }
}
