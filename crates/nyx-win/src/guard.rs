//! NyxGuard dans les onglets Windows — pur, testé sur l'hôte.
//!
//! Même défense qu'Android, mêmes décisions (`nyx_core::guard_api`) ; ici,
//! seulement ce que WebView2 impose de faire autrement :
//!
//! • script de début de document = pont `guard_bridge.js` (objet
//!   `nyxguard` au-dessus de `chrome.webview`) + `assets/nyxguard/content.js`,
//!   tous les cadres ; messages vers Nyx préfixés d'un secret tiré au
//!   hasard par WebView, réponses adressées à l'origine du cadre ;
//! • état par onglet ([`TabGuard`]) : lien touché (messages `tap`, faute de
//!   « HitTest »), dernière fenêtre tentée (tab-under), dialogues récents,
//!   chargement décidé par l'app (jamais bloqué), site malveillant accepté
//!   (« Continuer quand même »), compteur de la page ;
//! • « Autoriser ce site » : fichier local (jamais synchronisé).
//!
//! Le câblage COM (événements WebView2) vit dans `webview2.rs`.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use nyx_core::guard_api;
use nyx_core::nyxguard::NyxGuard;
use nyx_core::url;

use crate::ipc::PromptView;
use crate::nav::{self, Nav};

/// Script de page partagé avec Android.
const CONTENT_JS: &str = include_str!("../../../assets/nyxguard/content.js");
/// Pont `nyxguard` ↔ `chrome.webview`.
const BRIDGE_JS: &str = include_str!("guard_bridge.js");
const IN_SLOT: &str = "'__NYX_IN__'";
const OUT_SLOT: &str = "'__NYX_OUT__'";

/// Fenêtre « tab-under » après une tentative de popup (comme Android).
pub const TAB_UNDER_WINDOW: Duration = Duration::from_millis(1500);
/// Validité du lien touché (activation utilisateur de Chromium : 5 s).
pub const TAP_WINDOW: Duration = Duration::from_secs(5);
/// Fenêtre glissante des dialogues rapprochés (comme Android).
pub const DIALOG_WINDOW: Duration = Duration::from_secs(10);
/// Validité d'un chargement décidé par l'app qui n'a pas (encore) commencé.
const APP_NAV_WINDOW: Duration = Duration::from_secs(30);
/// Dialogues mémorisés au plus (au-delà, les plus anciens sont oubliés).
const MAX_DIALOG_TIMES: usize = 8;

// ── Script de page et canal ──────────────────────────────────────────────

/// Secrets du canal d'une WebView : `inbound` (page → Nyx) ne quitte
/// jamais la fermeture du pont ; `outbound` (Nyx → page) est lisible par la
/// page mais ne permet pas d'écrire à Nyx.
#[derive(Clone, PartialEq, Eq)]
pub struct Secrets {
    inbound: String,
    outbound: String,
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secrets(…)")
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Secrets {
    /// Deux secrets de 128 bits (CSPRNG du système).
    pub fn random() -> Self {
        Self::from_bytes(nyx_core::downloads::fresh_random_bytes(), nyx_core::downloads::fresh_random_bytes())
    }

    pub fn from_bytes(inbound: [u8; 16], outbound: [u8; 16]) -> Self {
        Self { inbound: format!("ngi{}", hex(&inbound)), outbound: format!("ngo{}", hex(&outbound)) }
    }

    /// Script de début de document : pont (secrets en place) puis content.js.
    pub fn page_script(&self) -> String {
        let bridge = BRIDGE_JS
            .replacen(IN_SLOT, &format!("'{}'", self.inbound), 1)
            .replacen(OUT_SLOT, &format!("'{}'", self.outbound), 1);
        format!("{bridge}\n{CONTENT_JS}")
    }

    /// Corps d'un message de la page, s'il vient bien du pont.
    pub fn inbound<'a>(&self, raw: &'a str) -> Option<&'a str> {
        raw.strip_prefix(self.inbound.as_str())
    }

    /// Réponse `payload` adressée au document d'origine `frame_url`.
    pub fn outbound(&self, frame_url: &str, payload: &str) -> Option<String> {
        let origin = url::origin_of(frame_url)?;
        Some(format!("{}{origin}\n{payload}", self.outbound))
    }
}

/// URL de cadre pour NyxGuard : origine réelle du document émetteur (donnée
/// par WebView2) + `/`, comme Android. `None` hors http(s).
pub fn frame_url(source: &str) -> Option<String> {
    url::origin_of(source).map(|o| format!("{o}/"))
}

/// Amorçage du cadre principal : scriptlets de `target`, enregistrés en
/// début de document pour SON origine seulement, avant la navigation (ils
/// passent avant les scripts de la page). `None` : rien à amorcer.
pub fn prime_script(target: &str) -> Option<String> {
    let js = guard_api::scriptlet_script(target);
    if js.is_empty() {
        return None;
    }
    let origin = serde_json::to_string(&url::origin_of(target)?).ok()?;
    Some(format!("if(window.top===window&&location.origin==={origin}){{\n{js}\n}}"))
}

// ── État par onglet ──────────────────────────────────────────────────────

/// Sorte de navigation principale (WebView2 `NavigationKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavKind {
    NewDocument,
    Reload,
    BackOrForward,
}

/// Navigation principale en cours de décision (`NavigationStarting`).
#[derive(Debug, Clone, Copy)]
pub struct MainNav<'a> {
    pub url: &'a str,
    /// Page engagée de l'onglet.
    pub from: &'a str,
    /// `IsUserInitiated` (geste, ou chargement par l'app).
    pub gesture: bool,
    /// `NavigationId` : partagé par les redirections d'une même navigation.
    pub id: u64,
    pub kind: NavKind,
}

/// Verdict NyxGuard d'une navigation principale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavVerdict {
    Allow,
    /// Annulée sur place (régie, tab-under) : la page reste.
    Blocked,
    /// Annulée sur place, puis « Rester ici / Continuer quand même ».
    Malware,
}

/// Dialogue JS demandé par un cadre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogKind {
    Alert,
    Confirm,
    Prompt,
    BeforeUnload,
}

impl DialogKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Alert => "alert",
            Self::Confirm => "confirm",
            Self::Prompt => "prompt",
            Self::BeforeUnload => "beforeunload",
        }
    }

    /// Réponse d'un dialogue tu : alerte acquittée et départ accepté
    /// (`true`), confirmation / saisie annulées (`false`). Comme Android.
    pub fn muted_accepts(self) -> bool {
        matches!(self, Self::Alert | Self::BeforeUnload)
    }
}

/// NyxGuard d'un onglet. Toutes les files sont bornées.
#[derive(Debug, Default)]
pub struct TabGuard {
    /// Éléments bloqués sur la page en cours (requêtes, fenêtres, stickers…).
    pub blocked: u32,
    tap: Option<(String, Instant)>,
    popup: Option<(String, Instant)>,
    dialogs: VecDeque<Instant>,
    unload_dialogs: u32,
    /// Chargement décidé par l'app, pas encore commencé.
    app_nav: Option<(String, Instant)>,
    /// `NavigationId` d'un chargement de l'app (redirections comprises).
    trusted_nav: Option<u64>,
    /// Hôte malveillant accepté (« Continuer quand même »).
    bypass_host: Option<String>,
}

impl TabGuard {
    /// Nouveau document principal : compteurs de la page remis à zéro.
    pub fn new_document(&mut self) {
        self.blocked = 0;
        self.unload_dialogs = 0;
        self.dialogs.clear();
    }

    pub fn count(&mut self) {
        self.blocked = self.blocked.saturating_add(1);
    }

    /// Chargement décidé par l'app (barre d'adresse, favori, Accueil,
    /// onglet ouvert par Nyx) : jamais bloqué par NyxGuard, comme avant.
    pub fn app_load(&mut self, target: &str) {
        self.app_nav = Some((target.to_owned(), Instant::now()));
    }

    /// « Continuer quand même » vers `target` (site malveillant).
    pub fn proceed(&mut self, target: &str) {
        self.bypass_host = url::host_of(target).map(|h| h.into_owned());
        self.app_load(target);
    }

    /// Toucher de confiance (message `tap`) : lien sous le doigt, `""` hors lien.
    pub fn on_tap(&mut self, anchor: String, now: Instant) {
        self.tap = Some((anchor, now));
    }

    /// Lien réellement touché, s'il est récent.
    pub fn anchor(&self, now: Instant) -> &str {
        match &self.tap {
            Some((a, at)) if now.saturating_duration_since(*at) <= TAP_WINDOW => a,
            _ => "",
        }
    }

    fn recent_popup(&self, now: Instant) -> Option<&str> {
        match &self.popup {
            Some((p, at)) if now.saturating_duration_since(*at) <= TAB_UNDER_WINDOW => Some(p),
            _ => None,
        }
    }

    /// Nouvelle fenêtre demandée (`NewWindowRequested`) vers `target`
    /// depuis la page `opener`. URL à ouvrir en onglet, ou `None` : refusée
    /// sans rien ouvrir (la page n'est jamais remplacée).
    ///
    /// http(s) : geste exigé, puis `popup_allowed` (même site, ou site du
    /// lien touché) et la politique de navigation habituelle. Autres
    /// schemes : seulement les pages internes, décidées par `nav`.
    pub fn popup(&mut self, target: &str, opener: &str, gesture: bool, guard: &NyxGuard, now: Instant) -> Option<String> {
        let open = |nav| match nav {
            Nav::Allow => Some(target.to_owned()),
            Nav::Redirect(to) => Some(to.to_owned()),
            Nav::Deny | Nav::Action(_) => None,
        };
        if !matches!(url::scheme_of(target).as_deref(), Some("http" | "https")) || nav::is_internal(target) {
            return match nav::decide(target, opener, guard) {
                Nav::Allow if !nav::is_internal(target) => None,
                verdict => open(verdict),
            };
        }
        if gesture {
            self.popup = Some((target.to_owned(), now));
        }
        let allowed = gesture && guard_api::popup_allowed(target, opener, self.anchor(now));
        let url = if allowed { open(nav::decide(target, opener, guard)) } else { None };
        if url.is_none() {
            self.count();
        }
        url
    }

    /// Navigation principale (`NavigationStarting`). Chargements de l'app,
    /// rechargements et historique : jamais bloqués. Navigation décidée
    /// par la page : `check_navigation` (régie, malveillance) puis
    /// `tab_under` juste après une fenêtre tentée.
    pub fn navigation(&mut self, nav: MainNav<'_>, now: Instant) -> NavVerdict {
        if nav.kind != NavKind::NewDocument {
            return NavVerdict::Allow;
        }
        let app = self.app_nav.take().filter(|(_, at)| now.saturating_duration_since(*at) <= APP_NAV_WINDOW);
        if app.as_ref().is_some_and(|(a, _)| a == nav.url || url::same_site(a, nav.url)) {
            self.trusted_nav = Some(nav.id);
            return NavVerdict::Allow;
        }
        // Pas celle de l'app (la page a navigué entre-temps) : elle attend encore.
        self.app_nav = app;
        if self.trusted_nav == Some(nav.id) {
            return NavVerdict::Allow;
        }
        self.trusted_nav = None;
        let host = url::host_of(nav.url).map(|h| h.into_owned());
        if host.is_some() && host == self.bypass_host {
            return NavVerdict::Allow;
        }
        match guard_api::check_navigation(nav.url, nav.from, nav.gesture) {
            "malware" | "phishing" => {
                self.count();
                return NavVerdict::Malware;
            }
            "" => {}
            _ => {
                self.count();
                return NavVerdict::Blocked;
            }
        }
        let anchor = self.anchor(now).to_owned();
        if self.recent_popup(now).is_some_and(|p| guard_api::tab_under(nav.url, nav.from, &anchor, p)) {
            self.count();
            return NavVerdict::Blocked;
        }
        self.bypass_host = None;
        NavVerdict::Allow
    }

    /// Dialogue JS du cadre `frame_url` (page `top_url`) : `true` = le
    /// montrer, `false` = le taire. Fenêtre glissante de 10 s, « Quitter la
    /// page ? » une fois par document (comme Android).
    pub fn dialog(&mut self, kind: DialogKind, frame_url: &str, top_url: &str, now: Instant) -> bool {
        while self.dialogs.front().is_some_and(|t| now.saturating_duration_since(*t) > DIALOG_WINDOW) {
            self.dialogs.pop_front();
        }
        let shown = match kind {
            DialogKind::BeforeUnload => self.unload_dialogs,
            _ => u32::try_from(self.dialogs.len()).unwrap_or(u32::MAX),
        };
        if !guard_api::dialog_allowed(kind.as_str(), frame_url, top_url, shown) {
            self.count();
            return false;
        }
        if kind == DialogKind::BeforeUnload {
            self.unload_dialogs += 1;
        } else {
            if self.dialogs.len() >= MAX_DIALOG_TIMES {
                self.dialogs.pop_front();
            }
            self.dialogs.push_back(now);
        }
        true
    }

    /// Message du script de page d'un cadre. `source` = URL du document
    /// émetteur selon WebView2 ; `page` = page engagée de l'onglet ; `main`
    /// = cadre principal (il est alors sa propre page, comme sur Android).
    /// Réponse déjà adressée à l'origine du cadre, ou `None`.
    pub fn message(&mut self, secrets: &Secrets, source: &str, page: &str, main: bool, raw: &str, now: Instant) -> Option<String> {
        let body = secrets.inbound(raw)?;
        let frame = frame_url(source)?;
        let top = if main { frame.clone() } else { page.to_owned() };
        let r = guard_api::page_message(&frame, &top, body);
        if r.blocked {
            self.count();
        }
        if let Some(anchor) = r.tap {
            self.on_tap(anchor, now);
        }
        r.reply.and_then(|payload| secrets.outbound(&frame, &payload))
    }
}

// ── Dialogues dans la barre du chrome ────────────────────────────────────

/// Texte de la barre : borne d'affichage (le chrome tronque déjà).
const MAX_PROMPT_TEXT: usize = 300;

fn short(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(MAX_PROMPT_TEXT) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text,
    }
}

/// Question affichée pour un dialogue JS admis (`origin` : site émetteur).
pub fn dialog_prompt(kind: DialogKind, origin: &str, message: &str, default: &str) -> PromptView {
    let from = if origin.is_empty() { String::new() } else { format!("{origin} : ") };
    let (text, yes, no, input): (String, &'static str, Option<&'static str>, Option<String>) = match kind {
        DialogKind::Alert => (format!("{from}{}", short(message)), "OK", None, None),
        DialogKind::Confirm => (format!("{from}{}", short(message)), "OK", Some("Annuler"), None),
        DialogKind::Prompt => (format!("{from}{}", short(message)), "OK", Some("Annuler"), Some(default.to_owned())),
        DialogKind::BeforeUnload => (
            format!("{from}Quitter cette page ? Les modifications que vous avez apportées pourraient ne pas être enregistrées."),
            "Quitter",
            Some("Rester"),
            None,
        ),
    };
    PromptView { id: 0, text, yes: yes.into(), no: no.map(Into::into), input }
}

// ── « Autoriser ce site » ────────────────────────────────────────────────

/// Bascule le site de `page` dans la liste `text` (un hôte par ligne).
/// `(nouvelle liste, hôte, autorisé maintenant)`, ou `None` hors http(s).
/// Retirer un site retire aussi ses parents / sous-domaines listés.
pub fn toggle_allow(text: &str, page: &str) -> Option<(String, String, bool)> {
    if !matches!(url::scheme_of(page).as_deref(), Some("http" | "https")) || nav::is_internal(page) {
        return None;
    }
    let host = guard_api::site_host(page);
    let full = url::host_of(page)?.into_owned();
    if host.is_empty() {
        return None;
    }
    let mut lines: Vec<String> = text
        .lines()
        .map(|l| l.trim().trim_start_matches("www.").to_ascii_lowercase())
        .filter(|l| !l.is_empty())
        .collect();
    let allowed = lines.iter().any(|d| url::host_matches(&full, d));
    if allowed {
        lines.retain(|h| !(url::host_matches(&full, h) || url::host_matches(h, &host)));
    } else {
        lines.push(host.clone());
    }
    lines.sort();
    lines.dedup();
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    Some((out, host, !allowed))
}

/// Moteur de test (une fois par processus) : régie `adserver.example`,
/// scriptlet sur `scripted.example`, malveillance `evil.example`.
#[cfg(test)]
pub(crate) fn test_engine() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let stats = guard_api::build(&[b"||adserver.example^\nscripted.example##+js(nowoif)\n".to_vec(), b"||evil.example^\n".to_vec()], &[false, true], "");
        assert!(stats.contains("\"ok\":true"), "{stats}");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secrets() -> Secrets {
        Secrets::from_bytes([1; 16], [2; 16])
    }

    #[test]
    fn page_script_has_secrets_once() {
        let s = secrets();
        let js = s.page_script();
        assert!(js.contains(&format!("'{}'", s.inbound)) && js.contains(&format!("'{}'", s.outbound)));
        assert!(!js.contains("__NYX_IN__") && !js.contains("__NYX_OUT__"), "emplacements remplacés");
        // Pont d'abord (objet `nyxguard`), puis le script partagé.
        assert!(js.find("window, 'nyxguard'").unwrap() < js.find("var channel = window.nyxguard").unwrap());
        assert!(js.contains("taps: true"));
        assert_ne!(Secrets::random(), Secrets::random());
        assert_eq!(format!("{s:?}"), "Secrets(…)");
    }

    #[test]
    fn channel_framing() {
        let s = secrets();
        let raw = format!("{}{}", s.inbound, r#"{"t":"init"}"#);
        assert_eq!(s.inbound(&raw), Some(r#"{"t":"init"}"#));
        // Message posté par la page elle-même (sans le secret) ou avec le
        // secret sortant, lisible par la page : ignoré.
        assert_eq!(s.inbound(r#"{"t":"tap","a":"https://ads.example/"}"#), None);
        assert_eq!(s.inbound(&format!("{}{}", s.outbound, "{}")), None);
        assert_eq!(
            s.outbound("https://Video.Example:443/watch?x", "{}").as_deref(),
            Some(format!("{}https://video.example\n{{}}", s.outbound).as_str())
        );
        assert_eq!(s.outbound("about:blank", "{}"), None);
        assert_eq!(frame_url("https://a.example:8443/x/y?z").as_deref(), Some("https://a.example:8443/"));
        assert_eq!(frame_url("about:srcdoc"), None);
        assert_eq!(frame_url("data:text/html,x"), None);
    }

    #[test]
    fn page_messages_are_answered_for_the_real_frame() {
        let s = secrets();
        let mut g = TabGuard::default();
        let now = Instant::now();
        let page = "https://stream.example/watch";
        let msg = |body: &str| format!("{}{body}", s.inbound);
        // Init : réponse adressée à l'origine du cadre émetteur.
        let r = g.message(&s, "https://frames.example/ad.html", page, false, &msg(r#"{"t":"init"}"#), now);
        assert!(r.as_deref().is_some_and(|r| r.starts_with(&format!("{}https://frames.example\n", s.outbound))), "{r:?}");
        // Compteurs et lien touché.
        assert_eq!(g.message(&s, page, page, true, &msg(r#"{"t":"sticky"}"#), now), None);
        assert_eq!(g.blocked, 1);
        assert_eq!(g.message(&s, page, page, true, &msg(r#"{"t":"tap","a":"https://docs.example/x"}"#), now), None);
        assert_eq!(g.anchor(now), "https://docs.example/x");
        assert_eq!(g.anchor(now + TAP_WINDOW + Duration::from_millis(1)), "");
        // Sans le secret, ou depuis un document sans origine : rien.
        assert_eq!(g.message(&s, page, page, true, r#"{"t":"tap","a":"https://ads.example/"}"#, now), None);
        assert_eq!(g.anchor(now), "https://docs.example/x");
        assert_eq!(g.message(&s, "about:blank", page, false, &msg(r#"{"t":"init"}"#), now), None);
    }

    #[test]
    fn popups() {
        test_engine();
        let g0 = NyxGuard::new();
        let page = "https://stream.example/watch";
        let now = Instant::now();
        let mut g = TabGuard::default();
        // Sans geste : jamais, et compté.
        assert_eq!(g.popup("https://stream.example/login", page, false, &g0, now), None);
        assert_eq!(g.blocked, 1);
        // Même site, sur un geste : onglet.
        assert_eq!(g.popup("https://stream.example/login", page, true, &g0, now).as_deref(), Some("https://stream.example/login"));
        // Pop-under (clic n'importe où → autre site) : refusé ; lien touché vers ce site : ouvert.
        assert_eq!(g.popup("https://unknown-ads.example/pu", page, true, &g0, now), None);
        g.on_tap("https://docs.example/x".into(), now);
        assert!(g.popup("https://docs.example/x", page, true, &g0, now).is_some());
        assert_eq!(g.popup("https://unknown-ads.example/pu", page, true, &g0, now), None);
        // Régie intégrée NyxGuard : refusée même touchée.
        g.on_tap("https://ad.doubleclick.net/c".into(), now);
        assert_eq!(g.popup("https://ad.doubleclick.net/c", page, true, &g0, now), None);
        // Hors web : seulement les pages internes.
        assert_eq!(g.popup("about:blank", page, true, &g0, now), None);
        assert_eq!(g.popup("javascript:alert(1)", page, true, &g0, now), None);
        assert_eq!(g.popup("nyx://settings", nav::NEWTAB_URL, true, &g0, now).as_deref(), Some(nav::SETTINGS_URL));
        assert_eq!(g.popup(nav::BOOKMARKS_URL, nav::NEWTAB_URL, true, &g0, now).as_deref(), Some(nav::BOOKMARKS_URL));
        // Action interne : jamais d'onglet.
        assert_eq!(g.popup("https://nyx.localhost/history/clear", page, true, &g0, now), None);
        // Lien d'une page interne (favoris) en nouvel onglet : ouvert.
        assert!(g.popup("https://docs.example/", nav::BOOKMARKS_URL, true, &g0, now).is_some());
    }

    fn nav<'a>(url: &'a str, from: &'a str, gesture: bool, id: u64) -> MainNav<'a> {
        MainNav { url, from, gesture, id, kind: NavKind::NewDocument }
    }

    #[test]
    fn navigations() {
        test_engine();
        let g0 = NyxGuard::new();
        let page = "https://stream.example/watch";
        let now = Instant::now();
        let mut g = TabGuard::default();
        // Page qui part vers une régie : annulée sur place.
        assert_eq!(g.navigation(nav("https://adserver.example/r", page, false, 1), now), NavVerdict::Blocked);
        assert_eq!(g.blocked, 1);
        // Lien ordinaire : suivi.
        assert_eq!(g.navigation(nav("https://docs.example/", page, true, 2), now), NavVerdict::Allow);
        // Historique, rechargement : jamais.
        let back = MainNav { kind: NavKind::BackOrForward, ..nav("https://adserver.example/r", page, false, 3) };
        assert_eq!(g.navigation(back, now), NavVerdict::Allow);
        // Adresse tapée : jamais bloquée, redirections comprises.
        g.app_load("https://adserver.example/");
        assert_eq!(g.navigation(nav("https://adserver.example/", page, true, 4), now), NavVerdict::Allow);
        assert_eq!(g.navigation(nav("https://adserver.example/r2", page, true, 4), now), NavVerdict::Allow);
        assert_eq!(g.navigation(nav("https://adserver.example/r3", page, false, 5), now), NavVerdict::Blocked);
        // Chargement de l'app jamais commencé : il ne couvre plus rien après 30 s.
        g.app_load("https://adserver.example/");
        let stale = Instant::now() + APP_NAV_WINDOW + Duration::from_secs(1);
        assert_eq!(g.navigation(nav("https://adserver.example/r4", page, false, 50), stale), NavVerdict::Blocked);
        // Site malveillant : annulé, puis « Continuer quand même » pour cet hôte.
        assert_eq!(g.navigation(nav("https://evil.example/x", page, true, 6), now), NavVerdict::Malware);
        g.proceed("https://evil.example/x");
        assert_eq!(g.navigation(nav("https://evil.example/x", page, true, 7), now), NavVerdict::Allow);
        assert_eq!(g.navigation(nav("https://evil.example/y", page, false, 8), now), NavVerdict::Allow);
        assert_eq!(g.navigation(nav("https://docs.example/", page, true, 9), now), NavVerdict::Allow);
        assert_eq!(g.navigation(nav("https://evil.example/z", page, false, 10), now), NavVerdict::Malware);
        // Tab-under : fenêtre vers ce site sur le geste, l'onglet part ailleurs.
        assert!(g.popup("https://stream.example/ep2", page, true, &g0, now).is_some());
        assert_eq!(g.navigation(nav("https://unknown-ads.example/lp", page, true, 11), now), NavVerdict::Blocked);
        // … mais plus tard, ou vers le lien touché : permis.
        let later = now + TAB_UNDER_WINDOW + Duration::from_millis(1);
        assert_eq!(g.navigation(nav("https://unknown-ads.example/lp", page, true, 12), later), NavVerdict::Allow);
        g.on_tap("https://partner.example/x".into(), now);
        assert!(g.popup("https://stream.example/ep3", page, true, &g0, now).is_some());
        assert_eq!(g.navigation(nav("https://partner.example/x", page, true, 13), now), NavVerdict::Allow);
        // Fenêtre vers un autre site (raccourcisseur) : l'onglet suit.
        assert_eq!(g.popup("https://short-ads.example/x", page, true, &g0, now), None);
        assert_eq!(g.navigation(nav("https://dest.example/article", page, true, 14), now), NavVerdict::Allow);
        g.new_document();
        assert_eq!(g.blocked, 0);
    }

    #[test]
    fn dialogs() {
        let page = "https://stream.example/watch";
        let now = Instant::now();
        let mut g = TabGuard::default();
        for _ in 0..3 {
            assert!(g.dialog(DialogKind::Alert, page, page, now));
        }
        assert!(!g.dialog(DialogKind::Confirm, page, page, now), "boucle tarie");
        assert!(g.dialog(DialogKind::Alert, page, page, now + DIALOG_WINDOW + Duration::from_secs(1)));
        assert!(g.dialog(DialogKind::BeforeUnload, page, page, now));
        assert!(!g.dialog(DialogKind::BeforeUnload, page, page, now), "une fois par page");
        assert!(!g.dialog(DialogKind::Alert, "https://ads.example/f", page, now + DIALOG_WINDOW * 3), "iframe tierce");
        g.new_document();
        assert!(g.dialog(DialogKind::BeforeUnload, page, page, now));
        assert!(DialogKind::Alert.muted_accepts() && DialogKind::BeforeUnload.muted_accepts());
        assert!(!DialogKind::Confirm.muted_accepts() && !DialogKind::Prompt.muted_accepts());
        assert!(g.dialogs.len() <= MAX_DIALOG_TIMES);
    }

    #[test]
    fn allowlist_toggle() {
        let (text, host, on) = toggle_allow("", "https://www.Video.example/watch").unwrap();
        assert_eq!((text.as_str(), host.as_str(), on), ("video.example\n", "video.example", true));
        let (text2, _, on2) = toggle_allow(&text, "https://m.video.example/x").unwrap();
        assert_eq!((text2.as_str(), on2), ("", false));
        let (text3, _, _) = toggle_allow("a.example\nm.video.example\n", "https://video.example/").unwrap();
        assert_eq!(text3, "a.example\nm.video.example\nvideo.example\n");
        let (text4, _, on4) = toggle_allow(&text3, "https://video.example/").unwrap();
        assert_eq!((text4.as_str(), on4), ("a.example\n", false));
        assert_eq!(toggle_allow("", nav::NEWTAB_URL), None);
        assert_eq!(toggle_allow("", "about:blank"), None);
    }

    #[test]
    fn prime_needs_scriptlets() {
        // Sans règle de scriptlet pour cet hôte (ou moteur absent) : rien.
        assert_eq!(prime_script("https://plain.example/"), None);
        assert_eq!(prime_script("nyx://settings"), None);
        test_engine();
        let js = prime_script("https://www.scripted.example/watch?v=1").expect("scriptlets");
        assert!(js.starts_with(r#"if(window.top===window&&location.origin==="https://www.scripted.example"){"#), "{js}");
        assert!(js.contains("__nyxSl"));
    }

    #[test]
    fn dialog_prompts() {
        let p = dialog_prompt(DialogKind::Alert, "https://a.example", "Bonjour\n  le monde", "");
        assert_eq!((p.text.as_str(), p.yes.as_ref(), p.no.is_none()), ("https://a.example : Bonjour le monde", "OK", true));
        let p = dialog_prompt(DialogKind::Prompt, "", "Nom ?", "Lou");
        assert_eq!((p.no.as_deref(), p.input.as_deref()), (Some("Annuler"), Some("Lou")));
        let p = dialog_prompt(DialogKind::BeforeUnload, "https://a.example", "ignoré", "");
        assert!(p.text.contains("Quitter cette page ?") && p.yes == "Quitter");
        let long = dialog_prompt(DialogKind::Confirm, "", &"x".repeat(5000), "");
        assert!(long.text.chars().count() <= MAX_PROMPT_TEXT + 1);
    }
}
