//! Contenu (parité avec Android) : mode lecture, raccourcis de l'accueil,
//! sites assombris. Exécution sur le thread UI seulement ; la logique est
//! dans les modules purs `reader`, `home`, `darken`, `confort` et
//! `nyx_core::{reader_prepare, home_shortcuts}`.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use nyx_core::home_shortcuts::{self as hs, Shortcut};
use nyx_core::reader_prepare::{self, Prepared};

use super::{App, UserEvent};
use crate::confort::ConfortOp;
use crate::darken::{self, Sites};
use crate::home::{self, HomeMsg};
use crate::menu::{self, MenuCmd, MenuEntry};
use crate::protocol::{self, Asset};
use crate::tabs::TabId;
use crate::{nav, reader};

use super::Responder;

/// Au-delà, une extraction sans réponse est considérée perdue.
const READER_TIMEOUT: Duration = Duration::from_secs(20);
/// Visites lues pour proposer des sites récents.
const RECENT_SCAN: usize = 30;

const READER_NONE: &str = "Pas d'article à mettre en lecture sur cette page";
const READER_FAILED: &str = "Mode lecture indisponible sur cette page";

/// Événements du contenu (callbacks WebView2, fil de travail).
#[derive(Debug)]
pub enum Event {
    /// Résultat brut (JSON d'`ExecuteScript`) du script d'extraction.
    ReaderExtracted { tab: TabId, url: String, json: String },
    /// Article nettoyé (fil de travail) ; `None` : rien de lisible.
    ReaderReady { tab: TabId, url: String, article: Option<Box<Prepared>> },
    /// Message de la page Nouvel onglet (`source` : URL selon WebView2).
    Home { tab: TabId, source: String, msg: HomeMsg },
    /// La favicon de l'onglet a changé (WebView2).
    FaviconChanged { tab: TabId },
    /// Favicon PNG (bornée) de la page `url` de l'onglet.
    Favicon { tab: TabId, url: String, png: Vec<u8> },
}

/// État du contenu (mémoire seulement).
#[derive(Debug, Default)]
pub struct State {
    /// Articles ouverts en mode lecture.
    reader: reader::Store,
    /// Extraction en cours depuis.
    reader_busy: Option<Instant>,
    /// Hôtes dont la favicon a déjà été examinée depuis le lancement.
    icon_seen: HashSet<String>,
    /// Exceptions d'assombrissement en navigation privée (jamais écrites).
    session_sites: Sites,
    /// Dernier réglage d'assombrissement appliqué aux onglets.
    dark_applied: Option<(bool, String)>,
}

impl App {
    pub(super) fn on_contenu(&mut self, event: Event) {
        match event {
            Event::ReaderExtracted { tab, url, json } => self.on_reader_extracted(tab, url, json),
            Event::ReaderReady { tab, url, article } => self.on_reader_ready(tab, &url, article),
            Event::Home { tab, source, msg } => self.on_home_message(tab, &source, msg),
            Event::FaviconChanged { tab } => self.capture_icon(tab),
            Event::Favicon { tab, url, png } => self.on_favicon(tab, &url, &png),
        }
    }

    /// Entrées du menu ⋮ pour la page `url`.
    pub(super) fn contenu_menu_entries(&self, url: &str) -> Vec<MenuEntry> {
        menu::content_entries(url, self.darken_config().menu_state(url))
    }

    pub(super) fn on_contenu_menu(&mut self, item: MenuCmd) {
        match item {
            MenuCmd::Reader => self.open_reader(),
            MenuCmd::AddHome => self.add_active_to_home(),
            MenuCmd::DarkSite => self.toggle_dark_site(),
            _ => {}
        }
    }

    /// Coffre ouvert : réglages du contenu appliqués avant le premier onglet.
    pub(super) fn contenu_unlocked(&mut self) {
        self.refresh_darkening();
    }

    /// Paramètres enregistrés ou réglages reçus d'un appareil lié.
    pub(super) fn contenu_settings_changed(&mut self) {
        self.refresh_darkening();
        self.push_home(None);
    }

    /// Chargement terminé : assombrissement rattrapé si le script de début
    /// de document n'a pas pu être posé à temps (premier chargement d'un
    /// onglet). Idempotent.
    pub(super) fn contenu_after_load(&self, id: TabId) {
        let Some(tab) = self.tabs.get(id) else { return };
        if self.darken_config().wanted(&tab.url) {
            let _ = tab.view.evaluate_script(darken::SCRIPT);
        }
    }

    // ── Mode lecture ────────────────────────────────────────────────────

    pub(super) fn open_reader(&mut self) {
        if self.vault.is_none() || self.overlay.is_some() {
            return;
        }
        let Some(tab) = self.tabs.active() else { return };
        let url = tab.view.url().unwrap_or_else(|_| tab.url.clone());
        if !reader::can_read(&url) {
            return self.toast(READER_NONE);
        }
        if self.contenu.reader_busy.is_some_and(|t| t.elapsed() < READER_TIMEOUT) {
            return;
        }
        let (id, proxy, page) = (tab.id, self.proxy.clone(), url.clone());
        let sent = tab.view.evaluate_script_with_callback(&reader::SCRIPT, move |json| {
            let event = Event::ReaderExtracted { tab: id, url: page.clone(), json };
            let _ = proxy.send_event(UserEvent::Contenu(event));
        });
        if sent.is_err() {
            return self.toast(READER_FAILED);
        }
        self.contenu.reader_busy = Some(Instant::now());
    }

    /// Adresse actuelle de l'onglet (lue chez WebView2), si l'onglet vit.
    fn live_url(&self, id: TabId) -> Option<String> {
        self.tabs.get(id).map(|t| t.view.url().unwrap_or_else(|_| t.url.clone()))
    }

    fn on_reader_extracted(&mut self, tab: TabId, url: String, json: String) {
        // Onglet fermé ou parti ailleurs : le résultat ne correspond plus.
        if self.live_url(tab).as_deref() != Some(url.as_str()) {
            self.contenu.reader_busy = None;
            return;
        }
        if json.is_empty() || json == "null" {
            self.contenu.reader_busy = None;
            return self.toast(READER_NONE);
        }
        let proxy = self.proxy.clone();
        let work = move || {
            let article = reader_prepare::prepare_article(&json, &url).map(Box::new);
            let _ = proxy.send_event(UserEvent::Contenu(Event::ReaderReady { tab, url, article }));
        };
        if std::thread::Builder::new().name("nyx-lecture".into()).spawn(work).is_err() {
            self.contenu.reader_busy = None;
            self.toast(READER_FAILED);
        }
    }

    fn on_reader_ready(&mut self, tab: TabId, url: &str, article: Option<Box<Prepared>>) {
        self.contenu.reader_busy = None;
        if self.live_url(tab).as_deref() != Some(url) {
            return;
        }
        let Some(article) = article else { return self.toast(READER_NONE) };
        let token = self.contenu.reader.put(*article, url, nyx_core::downloads::fresh_random_bytes());
        if let Some(t) = self.tabs.get(tab) {
            t.view.load(&reader::url(&token));
            let _ = t.view.focus();
        }
    }

    /// Page de lecture (CSP sans script).
    pub(super) fn serve_reader(&self, token: &str, responder: Responder) {
        let asset = match self.vault {
            Some(_) => Asset::page_with_csp(reader::page_html(self.contenu.reader.get(token)), reader::READER_CSP),
            None => Asset::not_found(),
        };
        responder.0.respond(protocol::to_response(asset));
    }

    // ── Raccourcis de l'accueil ─────────────────────────────────────────

    fn setting(&self, key: &str) -> Option<String> {
        self.vault.as_ref().and_then(|v| v.setting(key).ok().flatten())
    }

    fn home_list(&self) -> Vec<Shortcut> {
        self.setting(hs::VAULT_KEY).map(|raw| hs::decode(&raw)).unwrap_or_default()
    }

    fn home_icons(&self) -> Vec<(String, Vec<u8>)> {
        self.setting(home::ICONS_KEY).map(|raw| home::decode_icons(&raw)).unwrap_or_default()
    }

    /// Écrit la liste (synchronisée) et range les icônes (locales).
    fn save_home(&mut self, list: &[Shortcut]) -> bool {
        let Some(vault) = &self.vault else { return false };
        if vault.set_setting(hs::VAULT_KEY, &hs::encode(list)).is_err() {
            self.toast("Coffre indisponible : raccourcis non enregistrés");
            return false;
        }
        let icons = home::encode_icons(&self.home_icons(), list);
        let _ = vault.set_setting(home::ICONS_KEY, &icons);
        self.push_home(None);
        true
    }

    /// Onglet privé (profil InPrivate) ou navigation privée globale : ni
    /// sites récents, ni favicon capturée, ni exception écrite.
    fn private_tab(&self, id: TabId) -> bool {
        self.is_private(id) || self.settings.borrow().private_mode
    }

    /// Ce que la page Nouvel onglet d'un onglet (`private` ou non) peut
    /// voir (`None` : coffre fermé).
    fn home_payload(&self, private: bool) -> Option<String> {
        let vault = self.vault.as_ref()?;
        let list = self.home_list();
        let mode = home::mode_of(self.setting(home::MODE_KEY).as_deref());
        let icons = self.home_icons();
        // Onglet privé : aucun site récent.
        let recent = if private {
            Vec::new()
        } else {
            let history: Vec<(String, String)> =
                vault.recent_history(RECENT_SCAN).unwrap_or_default().into_iter().map(|e| (e.url, e.title)).collect();
            hs::recent(&history, &list)
        };
        Some(hs::payload(&list, mode, &recent, |host| {
            icons.iter().find(|(h, _)| h == host).map(|(_, png)| home::data_uri(png))
        }))
    }

    /// Envoie la liste à l'onglet `only`, ou à toutes les pages Nouvel
    /// onglet (charge utile sans récents pour les onglets privés).
    pub(super) fn push_home(&self, only: Option<TabId>) {
        // Deux variantes au plus (normale, privée), calculées à la demande.
        let mut scripts: [Option<Option<String>>; 2] = [None, None];
        for tab in self.tabs.iter() {
            let target = match only {
                Some(id) => id == tab.id,
                None => nav::is_newtab(&tab.url),
            };
            if !target {
                continue;
            }
            let private = self.private_tab(tab.id);
            let js = scripts[usize::from(private)]
                .get_or_insert_with(|| self.home_payload(private).map(|p| home::push_script(&p)));
            if let Some(js) = js {
                let _ = tab.view.evaluate_script(js);
            }
        }
    }

    fn on_home_message(&mut self, tab: TabId, source: &str, msg: HomeMsg) {
        if self.vault.is_none() {
            return;
        }
        match self.live_url(tab) {
            Some(url) if home::source_ok(source, &url) => {}
            _ => return,
        }
        let is_add = matches!(msg, HomeMsg::Add { .. });
        match home::apply(&self.home_list(), &msg) {
            Ok(Some(next)) => {
                if self.save_home(&next) && is_add {
                    self.toast(&hs::AddResult::Added(next).message());
                }
            }
            Ok(None) => self.push_home(Some(tab)),
            Err(refused) => self.toast(&refused.message()),
        }
    }

    /// Menu ⋮ « Ajouter à l'accueil » : la page de l'onglet actif.
    fn add_active_to_home(&mut self) {
        let Some(tab) = self.tabs.active() else { return };
        if self.vault.is_none() || !menu::can_inspect(&tab.url) {
            return;
        }
        let (id, url, title) = (tab.id, tab.url.clone(), tab.title.clone());
        match hs::add(&self.home_list(), &url, &title) {
            hs::AddResult::Added(next) => {
                if self.save_home(&next) {
                    self.toast(&hs::AddResult::Added(Vec::new()).message());
                    // Icône de la page affichée, tout de suite.
                    if let Some(key) = hs::icon_key(&url) {
                        self.contenu.icon_seen.remove(&key);
                    }
                    self.capture_icon(id);
                }
            }
            refused => self.toast(&refused.message()),
        }
    }

    /// Favicon de l'onglet demandée à WebView2 si la page est celle d'un
    /// raccourci (une fois par hôte et par lancement, jamais en privé).
    fn capture_icon(&mut self, id: TabId) {
        if self.vault.is_none() || self.private_tab(id) {
            return;
        }
        let Some(url) = self.live_url(id).filter(|u| menu::can_inspect(u)) else { return };
        let Some(key) = hs::icon_key(&url) else { return };
        if !self.home_list().iter().any(|s| hs::icon_key(&s.url).as_deref() == Some(key.as_str())) {
            return;
        }
        if !self.contenu.icon_seen.insert(key) {
            return;
        }
        let Some(tab) = self.tabs.get(id) else { return };
        let proxy = self.proxy.clone();
        tab.view.favicon(home::MAX_FAVICON_BYTES, move |png| {
            let _ = proxy.send_event(UserEvent::Contenu(Event::Favicon { tab: id, url, png }));
        });
    }

    fn on_favicon(&mut self, tab: TabId, url: &str, png: &[u8]) {
        let Some(key) = hs::icon_key(url) else { return };
        // L'onglet a changé de site entre-temps : icône d'un autre site.
        if self.live_url(tab).and_then(|u| hs::icon_key(&u)).as_deref() != Some(key.as_str()) {
            return;
        }
        let Some(icon) = home::shrink_icon(png) else { return };
        let list = self.home_list();
        let mut icons = self.home_icons();
        match icons.iter_mut().find(|(h, _)| *h == key) {
            Some((_, old)) if *old == icon => return,
            Some((_, old)) => *old = icon,
            None => icons.push((key, icon)),
        }
        let Some(vault) = &self.vault else { return };
        let _ = vault.set_setting(home::ICONS_KEY, &home::encode_icons(&icons, &list));
        self.push_home(None);
    }

    /// Section « Raccourcis de l'accueil » (+ exceptions d'assombrissement)
    /// des Paramètres.
    pub(super) fn contenu_settings_html(&self) -> String {
        let mode = home::mode_of(self.setting(home::MODE_KEY).as_deref());
        let stored = Sites::parse(&self.setting(darken::SKIP_KEY).unwrap_or_default());
        home::settings_section(mode, self.home_list().len(), &darken::forget_row(stored.len()))
    }

    pub(super) fn on_confort_action(&mut self, op: ConfortOp) {
        let Some(vault) = &self.vault else { return };
        match op {
            ConfortOp::ShortcutsMode(mode) => {
                let _ = vault.set_setting(home::MODE_KEY, mode.id());
                self.push_home(None);
            }
            ConfortOp::ForgetDarkSites => {
                let _ = vault.set_setting(darken::SKIP_KEY, "");
                self.contenu.session_sites = Sites::default();
                self.refresh_darkening();
                self.reload_pages(&["nyx://settings"]);
                self.toast("Exceptions d'assombrissement oubliées");
            }
        }
    }

    // ── Sites assombris ─────────────────────────────────────────────────

    /// Réglage effectif : Paramètres + exceptions (coffre et session privée).
    fn darken_config(&self) -> darken::Config {
        let mut sites = Sites::parse(&self.setting(darken::SKIP_KEY).unwrap_or_default());
        for host in self.contenu.session_sites.to_value().lines() {
            if !sites.contains(host) {
                sites.toggle(host);
            }
        }
        darken::Config { enabled: self.vault.is_some() && self.settings.borrow().dark_websites, sites }
    }

    /// Publie le réglage pour les navigations à venir et l'applique aux
    /// onglets ouverts, sans rechargement — seulement s'il a changé.
    fn refresh_darkening(&mut self) {
        let config = self.darken_config();
        let key = (config.enabled, config.sites.to_value());
        if self.contenu.dark_applied.as_ref() == Some(&key) {
            return;
        }
        let first = self.contenu.dark_applied.is_none();
        self.contenu.dark_applied = Some(key);
        darken::set_config(config.clone());
        if first && !config.enabled {
            return;
        }
        for tab in self.tabs.iter() {
            tab.view.refresh_dark();
            let url = tab.view.url().unwrap_or_else(|_| tab.url.clone());
            let js = if config.wanted(&url) { darken::SCRIPT } else { darken::UNDO_SCRIPT };
            let _ = tab.view.evaluate_script(js);
        }
    }

    /// Menu ⋮ « Ne pas assombrir ce site » / « Assombrir ce site ».
    fn toggle_dark_site(&mut self) {
        let Some(id) = self.tabs.active_id() else { return };
        let Some(url) = self.live_url(id) else { return };
        let Some(host) = darken::host_of(&url) else { return };
        let private = self.private_tab(id);
        let Some(vault) = &self.vault else { return };
        let mut stored = Sites::parse(&vault.setting(darken::SKIP_KEY).ok().flatten().unwrap_or_default());
        let skipped = if private {
            // Onglet privé : exception gardée en mémoire seulement (jusqu'à
            // la fermeture de Nyx), jamais écrite ;
            // une exception déjà écrite peut être retirée.
            if stored.contains(&host) {
                stored.toggle(&host);
                let _ = vault.set_setting(darken::SKIP_KEY, &stored.to_value());
                if self.contenu.session_sites.contains(&host) {
                    self.contenu.session_sites.toggle(&host);
                }
                false
            } else {
                self.contenu.session_sites.toggle(&host)
            }
        } else {
            let skipped = stored.toggle(&host);
            let _ = vault.set_setting(darken::SKIP_KEY, &stored.to_value());
            if !skipped && self.contenu.session_sites.contains(&host) {
                self.contenu.session_sites.toggle(&host);
            }
            skipped
        };
        self.refresh_darkening();
        self.toast(&darken::toggled_text(&host, skipped));
        self.push_state();
    }
}
