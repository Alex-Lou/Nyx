use std::cell::RefCell;
use std::rc::Rc;

use crate::nyxguard::NyxGuard;
use crate::url::{form_decode, form_encode, is_navigable};

pub type Settings = Rc<RefCell<AppSettings>>;

#[derive(Clone, Debug)]
pub struct AppSettings {
    pub search_engine:       SearchEngine,
    pub adblock_enabled:     bool,
    pub dark_websites:       bool,
    pub private_mode:        bool,
    pub block_third_party:   bool,
    pub on_last_tab:         LastTab,
    pub home_url:            String,
    pub language:            Language,
    /// Dossier de destination des téléchargements. `None` = `~/Downloads`
    /// par défaut (résolu par le browser à la frontière).
    pub downloads_dir:       Option<String>,
    /// Re-checker un téléchargement via `download_policy` au moment du
    /// « Ouvrir / Exécuter » dans la shelf. Défaut : `true` (défense
    /// en profondeur). Désactivable depuis les paramètres généraux.
    pub recheck_on_run:      bool,
    /// Refus automatique des bandeaux de consentement cookies (UserScript).
    /// Les cookies tiers réseau sont déjà bloqués par `cookie_policy`.
    pub reject_cookies:      bool,
    /// Proposer d'enregistrer les mots de passe saisis sur les sites.
    pub save_passwords:      bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            search_engine:     SearchEngine::DuckDuckGo,
            adblock_enabled:   true,
            dark_websites:     false,
            private_mode:      false,
            block_third_party: false,
            on_last_tab:       LastTab::Home,
            home_url:          "nyx://newtab".into(),
            language:          Language::French,
            downloads_dir:     None,
            recheck_on_run:    true,
            reject_cookies:    true,
            save_passwords:    true,
        }
    }
}

pub fn new() -> Settings {
    Rc::new(RefCell::new(AppSettings::default()))
}

// ── Moteurs de recherche (privés par défaut — jamais Google/Bing) ──────────

/// Paramètres d'URL DuckDuckGo qui coupent ses rappels promotionnels
/// (installation du navigateur, de l'extension, lettre d'information…).
pub const DDG_QUIET: &str = "kak=-1&kax=-1&kaq=-1&kap=-1&kao=-1&kau=-1";

#[derive(Clone, Debug, PartialEq)]
pub enum SearchEngine { DuckDuckGo, Brave, Ecosia }

impl SearchEngine {
    pub fn search_url(&self, query: &str) -> String {
        let q = form_encode(query);
        match self {
            // Rappels « installez notre navigateur / extension / appli »,
            // lettre d'information et astuces : coupés (paramètres officiels).
            Self::DuckDuckGo => format!("https://duckduckgo.com/?q={q}&{DDG_QUIET}"),
            Self::Brave      => format!("https://search.brave.com/search?q={q}"),
            Self::Ecosia     => format!("https://www.ecosia.org/search?q={q}"),
        }
    }
    pub fn id(&self) -> &'static str {
        match self { Self::DuckDuckGo => "ddg", Self::Brave => "brave", Self::Ecosia => "ecosia" }
    }
    pub fn from_id(s: &str) -> Self {
        match s { "brave" => Self::Brave, "ecosia" => Self::Ecosia, _ => Self::DuckDuckGo }
    }
}

// ── Comportement à la fermeture du dernier onglet ──────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub enum LastTab { CloseWindow, Home }

impl LastTab {
    pub fn id(&self) -> &'static str {
        match self { Self::CloseWindow => "close", Self::Home => "home" }
    }
    pub fn from_id(s: &str) -> Self {
        match s { "close" => Self::CloseWindow, _ => Self::Home }
    }
}

// ── Langue ─────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub enum Language { French, English, Spanish, German, Italian, Portuguese }

impl Language {
    pub fn id(&self) -> &'static str {
        match self {
            Self::French => "fr", Self::English => "en", Self::Spanish    => "es",
            Self::German => "de", Self::Italian => "it", Self::Portuguese => "pt",
        }
    }
    pub fn from_id(s: &str) -> Self {
        match s {
            "en" => Self::English, "es" => Self::Spanish, "de" => Self::German,
            "it" => Self::Italian, "pt" => Self::Portuguese, _ => Self::French,
        }
    }
}

// ── Application des réglages depuis nyx://apply?... ─────────────────────────

/// Parse `key=value&…` et applique aux réglages + au bloqueur. Retourne `true`
/// si la query n'était pas vide.
pub fn apply_from_url(url: &str, settings: &Settings, blocker: &NyxGuard) -> bool {
    let query = url.split_once('?').map(|x| x.1).unwrap_or("");
    if query.is_empty() {
        return false;
    }

    let params: std::collections::HashMap<&str, &str> = query
        .split('&')
        .filter_map(|pair| {
            let mut kv = pair.splitn(2, '=');
            Some((kv.next()?, kv.next().unwrap_or("")))
        })
        .collect();

    let flag = |k: &str| params.get(k).map(|v| *v == "true").unwrap_or(false);

    let mut s = settings.borrow_mut();
    if let Some(e) = params.get("engine") { s.search_engine = SearchEngine::from_id(e); }
    if let Some(h) = params.get("home") {
        // Rechargé tel quel au démarrage : jamais de `javascript:`/`file:`.
        // Saisie nue (`exemple.fr`) → https, comme la barre d'adresse.
        let home = form_decode(h).trim().to_string();
        let home = if home.is_empty() || home.contains("://") { home } else { format!("https://{home}") };
        if home.is_empty() || is_navigable(&home) { s.home_url = home; }
    }
    if let Some(l) = params.get("lang")   { s.language = Language::from_id(l); }
    if let Some(c) = params.get("lasttab"){ s.on_last_tab = LastTab::from_id(c); }
    if let Some(d) = params.get("dldir")  {
        let decoded = form_decode(d);
        s.downloads_dir = if decoded.is_empty() { None } else { Some(decoded) };
    }

    // Checkboxes : présentes seulement si cochées → absent = false.
    s.adblock_enabled   = flag("adblock");
    s.dark_websites     = flag("dark");
    s.private_mode      = flag("private");
    s.block_third_party = flag("blockauth");
    s.reject_cookies    = flag("rejectcookies");
    // Absent = réglage antérieur à l'option → on garde le défaut (actif).
    // Le formulaire envoie toujours `savepw` (champ caché `false`).
    if params.contains_key("savepw") {
        s.save_passwords = flag("savepw");
    }
    // Defaut historique = true. Absent = on garde la valeur courante pour
    // ne pas forcer un downgrade silencieux.
    if params.contains_key("recheckrun") {
        s.recheck_on_run = flag("recheckrun");
    }

    blocker.set_enabled(s.adblock_enabled);
    blocker.set_block_accounts(s.block_third_party);
    true
}

/// Sérialise les réglages dans le même format query-string que `nyx://apply`
/// — la persistance (vault) réutilise ainsi le parseur déjà testé :
/// au boot, `apply_from_url(&format!("nyx://apply?{q}"), …)` recharge tout.
pub fn to_query(s: &AppSettings) -> String {
    let mut q = format!(
        "engine={}&lang={}&lasttab={}&home={}&dldir={}",
        s.search_engine.id(),
        s.language.id(),
        s.on_last_tab.id(),
        form_encode(&s.home_url),
        form_encode(s.downloads_dir.as_deref().unwrap_or("")),
    );
    // recheckrun n'est appliqué que si présent → toujours l'émettre.
    q.push_str(&format!("&recheckrun={}&savepw={}", s.recheck_on_run, s.save_passwords));
    // Même convention que le formulaire : une checkbox absente = false.
    for (key, on) in [
        ("adblock", s.adblock_enabled),
        ("dark", s.dark_websites),
        ("private", s.private_mode),
        ("blockauth", s.block_third_party),
        ("rejectcookies", s.reject_cookies),
    ] {
        if on {
            q.push_str(&format!("&{key}=true"));
        }
    }
    q
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nyxguard::NyxGuard;

    fn setup() -> (Settings, NyxGuard) { (new(), NyxGuard::new()) }

    #[test]
    fn apply_roundtrip() {
        let (s, b) = setup();
        apply_from_url("nyx://apply?engine=brave&lang=es&dark=true&private=true&blockauth=true&lasttab=close&home=https%3A%2F%2Fx.com", &s, &b);
        let g = s.borrow();
        assert_eq!(g.search_engine, SearchEngine::Brave);
        assert_eq!(g.language, Language::Spanish);
        assert!(g.dark_websites && g.private_mode && g.block_third_party);
        assert_eq!(g.on_last_tab, LastTab::CloseWindow);
        assert_eq!(g.home_url, "https://x.com");
        assert!(!g.adblock_enabled); // absent → false
    }

    #[test]
    fn empty_query_noop() {
        let (s, b) = setup();
        assert!(!apply_from_url("nyx://apply", &s, &b));
    }

    /// « Centaines d'utilisateurs » : on martèle apply_from_url avec des
    /// combinaisons variées sur un état partagé. Doit rester cohérent et ne
    /// jamais paniquer (parsing robuste aux entrées mal formées).
    #[test]
    fn home_url_rejects_dangerous_schemes() {
        let (s, b) = (new(), NyxGuard::new());
        apply_from_url("nyx://apply?home=https%3A%2F%2Fok.fr", &s, &b);
        for bad in ["javascript%3Aalert(1)%2F%2F", "file%3A%2F%2F%2Fetc%2Fpasswd", "data%3A%2F%2Fx"] {
            apply_from_url(&format!("nyx://apply?home={bad}"), &s, &b);
            assert_ne!(s.borrow().home_url, "", "{bad}");
            assert!(crate::url::is_navigable(&s.borrow().home_url), "{bad}");
        }
    }

    #[test]
    fn stress_hundreds_of_applies() {
        let (s, b) = setup();
        let engines = ["ddg", "brave", "ecosia", "garbage", ""];
        let langs   = ["fr", "en", "xx", "de", ""];
        for i in 0..500 {
            let eng  = engines[i % engines.len()];
            let lang = langs[i % langs.len()];
            let dark = if i % 2 == 0 { "true" } else { "false" };
            let url = format!(
                "nyx://apply?engine={eng}&lang={lang}&dark={dark}&adblock=true&blockauth={}&home=site{i}.com",
                i % 3 == 0
            );
            apply_from_url(&url, &s, &b);
            // Invariant : l'état reste lisible et l'adblock suit le flag.
            let g = s.borrow();
            assert!(g.adblock_enabled);
            assert_eq!(g.home_url, format!("https://site{i}.com"));
        }
    }

    /// to_query ∘ apply_from_url = identité : la persistance vault repose dessus.
    #[test]
    fn to_query_roundtrip() {
        let (s, b) = setup();
        {
            let mut g = s.borrow_mut();
            g.search_engine = SearchEngine::Ecosia;
            g.language = Language::German;
            g.on_last_tab = LastTab::CloseWindow;
            g.home_url = "https://exemple.fr/?a=1".into();
            g.downloads_dir = Some("/home/lou/dl".into());
            g.recheck_on_run = false;
            g.adblock_enabled = true;
            g.dark_websites = true;
            g.private_mode = false;
            g.block_third_party = true;
            g.reject_cookies = true;
            g.save_passwords = false;
        }
        let q = to_query(&s.borrow());

        let (restored, b2) = setup();
        apply_from_url(&format!("nyx://apply?{q}"), &restored, &b2);
        let (a, r) = (s.borrow(), restored.borrow());
        assert_eq!(a.search_engine, r.search_engine);
        assert_eq!(a.language, r.language);
        assert_eq!(a.on_last_tab, r.on_last_tab);
        assert_eq!(a.home_url, r.home_url);
        assert_eq!(a.downloads_dir, r.downloads_dir);
        assert_eq!(a.recheck_on_run, r.recheck_on_run);
        assert_eq!(a.adblock_enabled, r.adblock_enabled);
        assert_eq!(a.dark_websites, r.dark_websites);
        assert_eq!(a.private_mode, r.private_mode);
        assert_eq!(a.block_third_party, r.block_third_party);
        assert_eq!(a.reject_cookies, r.reject_cookies);
        assert_eq!(a.save_passwords, r.save_passwords);
        let _ = b;
    }

    /// `savepw` : actif par défaut, toujours émis, absent = inchangé.
    #[test]
    fn save_passwords_toggle() {
        let (s, b) = setup();
        assert!(s.borrow().save_passwords);
        // Réglages sauvegardés avant l'option : absent → reste actif.
        apply_from_url("nyx://apply?engine=ddg", &s, &b);
        assert!(s.borrow().save_passwords);
        // Formulaire : champ caché `false` puis checkbox (le dernier gagne).
        apply_from_url("nyx://apply?savepw=false", &s, &b);
        assert!(!s.borrow().save_passwords);
        assert!(to_query(&s.borrow()).contains("savepw=false"));
        apply_from_url("nyx://apply?savepw=false&savepw=true", &s, &b);
        assert!(s.borrow().save_passwords);
    }

    /// Entrées hostiles / malformées : ne doivent jamais paniquer.
    #[test]
    fn stress_malformed_queries() {
        let (s, b) = setup();
        let weird = [
            "nyx://apply?",
            "nyx://apply?=&=&=",
            "nyx://apply?engine",
            "nyx://apply?engine=&&&lang",
            "nyx://apply?home=%%%%bad%encode",
            "nyx://apply?a=b&a=c&a=d",
            "nyx://apply?dark=TRUE&dark=true",
        ];
        for _ in 0..50 {
            for w in &weird {
                apply_from_url(w, &s, &b); // ne doit pas paniquer
            }
        }
    }
}

#[cfg(test)]
mod ddg_tests {
    use super::*;
    #[test]
    fn ddg_search_url_silences_promos() {
        let u = SearchEngine::DuckDuckGo.search_url("rust async");
        assert!(u.starts_with("https://duckduckgo.com/?q=rust"));
        assert!(u.contains("kak=-1") && u.contains("kax=-1"));
    }
}
