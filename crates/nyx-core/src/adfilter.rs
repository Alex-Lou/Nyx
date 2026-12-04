//! Filtre publicitaire production — moteur `adblock` de Brave.
//!
//! Source unique partagée par le desktop (`browser::web::adfilter`, listes
//! embarquées via `include_bytes!`), Windows (`nyx-win`) et Android
//! (`nyx-ffi` : listes intégrées de l'APK + listes téléchargées).
//!
//! Trois moteurs, construits ensemble :
//!   • **principal** — toutes les listes : requêtes réseau, filtrage
//!     cosmétique (`##…`), scriptlets (`##+js(…)`) ;
//!   • **popup** — les règles `$popup`/`$popunder` (ignorées par `adblock`),
//!     réécrites en `$document`, consultées pour les nouvelles fenêtres et
//!     les redirections sans geste de l'utilisateur ;
//!   • **malveillance** — listes de type [`ListKind::Malware`] (uBO badware,
//!     URLhaus) : seules capables de bloquer une adresse tapée à la main ;
//!   • **hameçonnage** — listes de type [`ListKind::Phishing`]
//!     (malware-filter « phishing-filter ») : même rôle, verdict distinct
//!     (la page d'alerte parle de faux site, pas de logiciel piégé).
//!
//! **Thread-safety** : la crate `adblock` est compilée SANS sa feature
//! `single-thread` (cf. Cargo.toml), donc `Engine: Send + Sync` — ce qui
//! permet à Android de partager un seul moteur entre les threads réseau de
//! `WebViewClient.shouldInterceptRequest`. Aucune crate du workspace ne doit
//! réactiver les features par défaut d'`adblock` (l'unification de features
//! rendrait le moteur `!Send`).

use std::collections::HashSet;
use std::io::Read;

use adblock::cosmetic_filter_cache::ProceduralOrActionFilter;
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use adblock::request::Request;
use adblock::Engine;

mod preprocess;
mod resources;

pub use preprocess::{preprocess, split_popup};

/// Réponse neutre `data:<mime>;base64,<…>` ([`Decision::Redirect`]) →
/// `(mime, octets)`, pour les coquilles qui servent la réponse elles-mêmes
/// (WebView2). `None` si ce n'est pas une telle URL.
pub fn redirect_parts(data: &str) -> Option<(&str, Vec<u8>)> {
    let (head, body) = data.strip_prefix("data:")?.split_once(',')?;
    let mime = head.strip_suffix(";base64")?;
    let mime = mime.split(';').next().filter(|m| !m.is_empty()).unwrap_or("application/octet-stream");
    Some((mime, resources::base64_decode(body)?))
}

/// Nature d'une liste : décide des moteurs qui la reçoivent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    /// Publicités, traqueurs, désagréments : moteur principal (+ popup).
    Ads,
    /// Sites malveillants : moteur principal ET moteur malveillance.
    Malware,
    /// Hameçonnage (faux sites de banque, d'administration…) : moteur
    /// principal ET moteur hameçonnage.
    Phishing,
}

/// Une liste au format ABP / uBlock Origin.
#[derive(Clone, Copy, Debug)]
pub struct ListSource<'a> {
    pub text: &'a str,
    pub kind: ListKind,
}

/// Décision pour une sous-ressource.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Block,
    /// Réponse neutre de substitution (`data:<mime>;base64,<…>`).
    Redirect(String),
}

/// Verdict d'une navigation principale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// Domaine publicitaire / popunder connu.
    Ads,
    /// Site malveillant connu (badware, URLhaus).
    Malware,
    /// Site d'hameçonnage connu (phishing-filter).
    Phishing,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Allow => "",
            Verdict::Ads => "ads",
            Verdict::Malware => "malware",
            Verdict::Phishing => "phishing",
        }
    }

    /// Malveillance ou hameçonnage : bloqué même sur un site autorisé.
    pub fn is_dangerous(self) -> bool {
        matches!(self, Verdict::Malware | Verdict::Phishing)
    }
}

/// Filtrage cosmétique d'une page (cf. [`AdFilter::cosmetic`]).
#[derive(Clone, Debug, Default)]
pub struct Cosmetic {
    /// Feuille de style prête à injecter (une règle par sélecteur : un
    /// sélecteur invalide n'annule pas les autres).
    pub css: String,
    /// Filtres procéduraux / à action, en JSON (`{"selector":[…],"action":…}`),
    /// appliqués par le script de page.
    pub procedural: Vec<String>,
    /// Scriptlets à exécuter dans la page (vide = aucun).
    pub scriptlets: String,
    /// `$generichide` : ne pas demander les règles génériques par classe/id.
    pub generichide: bool,
    /// Exceptions à passer à [`AdFilter::hidden_selectors`].
    pub exceptions: HashSet<String>,
}

/// Règles propres à Nyx, toujours chargées en plus des listes : petits
/// désagréments que les listes publiques laissent passer.
/// DuckDuckGo : promotions « Essayez le navigateur / l'appli DuckDuckGo »
/// (bandeaux, badges, fenêtres) — un toucher par erreur emmène ailleurs.
pub const NYX_RULES: &str = "\
! Nyx — désagréments
duckduckgo.com##.js-atb-banner
duckduckgo.com##.atb-banner
duckduckgo.com##:is(aside,[role=\"dialog\"],[class*=\"romo\"],[class*=\"anner\"],[class*=\"adge\"],[class*=\"ooltip\"]):has-text(/navigateur DuckDuckGo|appli DuckDuckGo|DuckDuckGo [Bb]rowser|DuckDuckGo [Aa]pp|Essayez DuckDuckGo|Try DuckDuckGo/)
";

/// Moteurs prêts à interroger.
pub struct AdFilter {
    engine: Engine,
    popup: Engine,
    malware: Engine,
    phishing: Engine,
}

/// En-tête du format sérialisé (version incluse : changer de format ou de
/// version d'`adblock` invalide simplement le cache).
const MAGIC: &[u8] = b"NYXGUARD\x04";

impl AdFilter {
    /// Construit le moteur depuis des listes au format texte ABP (publicité).
    pub fn from_lists<'a>(lists: impl IntoIterator<Item = &'a str>) -> Self {
        let sources: Vec<ListSource> = lists.into_iter().map(|text| ListSource { text, kind: ListKind::Ads }).collect();
        Self::from_sources(&sources)
    }

    /// Construit les quatre moteurs. Les directives `!#if` sont évaluées pour
    /// un navigateur Chromium mobile.
    pub fn from_sources(sources: &[ListSource]) -> Self {
        let mut main = FilterSet::new(false);
        let mut popup = FilterSet::new(false);
        let mut malware = FilterSet::new(false);
        let mut phishing = FilterSet::new(false);
        let network = ParseOptions { rule_types: RuleTypes::NetworkOnly, ..ParseOptions::default() };
        main.add_filters(NYX_RULES.lines(), ParseOptions::default());
        for src in sources {
            let text = preprocess(src.text, true);
            let (rules, popups) = split_popup(&text);
            main.add_filters(rules.lines(), ParseOptions::default());
            popup.add_filters(popups.lines(), network);
            match src.kind {
                ListKind::Malware => drop(malware.add_filters(rules.lines(), network)),
                ListKind::Phishing => drop(phishing.add_filters(rules.lines(), network)),
                ListKind::Ads => {}
            }
        }
        let mut out = Self {
            engine: Engine::from_filter_set(main, true),
            popup: Engine::from_filter_set(popup, true),
            malware: Engine::from_filter_set(malware, true),
            phishing: Engine::from_filter_set(phishing, true),
        };
        out.engine.use_resources(resources::all());
        out
    }

    /// Construit le moteur depuis des listes gzippées (format des fichiers
    /// `assets/filterlists/*.txt.gz`). Une liste corrompue est ignorée —
    /// jamais de panique : un filtre vide vaut mieux qu'un navigateur mort.
    pub fn from_gz_lists<'a>(lists: impl IntoIterator<Item = &'a [u8]>) -> Self {
        let texts: Vec<String> = lists.into_iter().map(gunzip).collect();
        Self::from_lists(texts.iter().map(String::as_str))
    }

    /// Sérialise les quatre moteurs (cache de démarrage rapide).
    pub fn serialize(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        for e in [&self.engine, &self.popup, &self.malware, &self.phishing] {
            let bytes = e.serialize();
            out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            out.extend_from_slice(&bytes);
        }
        out
    }

    /// Relit [`AdFilter::serialize`] ; `None` si le cache est illisible ou
    /// d'un autre format (il faut alors reconstruire depuis les listes).
    pub fn deserialize(data: &[u8]) -> Option<Self> {
        let mut rest = data.strip_prefix(MAGIC)?;
        let mut engines = Vec::with_capacity(4);
        for _ in 0..4 {
            let (len, tail) = rest.split_first_chunk::<8>()?;
            let len = usize::try_from(u64::from_le_bytes(*len)).ok()?;
            if len > tail.len() {
                return None;
            }
            let (bytes, tail) = tail.split_at(len);
            let mut e = Engine::default();
            e.deserialize(bytes).ok()?;
            engines.push(e);
            rest = tail;
        }
        if !rest.is_empty() {
            return None;
        }
        let phishing = engines.pop()?;
        let malware = engines.pop()?;
        let popup = engines.pop()?;
        let mut engine = engines.pop()?;
        engine.use_resources(resources::all());
        Some(Self { engine, popup, malware, phishing })
    }

    /// `true` si la requête `url` (chargée par la page `source_url`, de type
    /// `resource_type` au sens adblock : `script`, `image`, `stylesheet`,
    /// `xmlhttprequest`, `subdocument`, `document`, `other`…) matche les
    /// règles. `source_url` vide = requête de premier niveau.
    pub fn should_block(&self, url: &str, source_url: &str, resource_type: &str) -> bool {
        self.check(url, source_url, resource_type) != Decision::Allow
    }

    /// Décision complète (blocage, ou substitution `$redirect=` neutre).
    pub fn check(&self, url: &str, source_url: &str, resource_type: &str) -> Decision {
        let source = if source_url.is_empty() { url } else { source_url };
        let Ok(req) = Request::new(url, source, resource_type) else { return Decision::Allow };
        let r = self.engine.check_network_request(&req);
        match (r.matched, r.redirect) {
            (true, Some(data)) if data.starts_with("data:") => Decision::Redirect(data),
            (true, _) => Decision::Block,
            _ => Decision::Allow,
        }
    }

    /// Nouvelle fenêtre (`window.open`, `target=_blank`) vers `url`, ouverte
    /// par la page `opener` : `true` = popup publicitaire à refuser.
    pub fn check_popup(&self, url: &str, opener: &str) -> bool {
        let source = if opener.is_empty() { url } else { opener };
        let Ok(req) = Request::new(url, source, "document") else { return false };
        self.popup.check_network_request(&req).matched
            || self.engine.check_network_request(&req).matched
            || self.dangerous(url) != Verdict::Allow
            || (req.is_third_party && self.ad_domain(url, source))
    }

    /// Navigation principale décidée par la page (lien, redirection,
    /// `location = …`). `gesture` : déclenchée par un geste de l'utilisateur.
    ///
    /// • malveillance, hameçonnage : toujours bloqués ;
    /// • vers un autre site : règles `$document` et `$popup` ; sans geste,
    ///   aussi toute règle réseau du moteur principal et les domaines
    ///   publicitaires connus (règles « domaine entier »).
    /// • même site : jamais bloquée (hors malveillance).
    pub fn check_navigation(&self, url: &str, from: &str, gesture: bool) -> Verdict {
        let danger = self.dangerous(url);
        if danger != Verdict::Allow {
            return danger;
        }
        let source = if from.is_empty() { url } else { from };
        let Ok(req) = Request::new(url, source, "document") else { return Verdict::Allow };
        let cross_site = from.is_empty() || req.is_third_party;
        if !cross_site {
            return Verdict::Allow;
        }
        // Avec geste : règles explicites (`$popup`, `$document`, `$all`,
        // réunies dans le moteur popup) et domaines publicitaires entiers —
        // un toucher détourné vers une régie (lecteur vidéo piégé) ne doit
        // jamais quitter la page. Sans geste : en plus, toute règle réseau
        // qui viserait ce document.
        let ads = self.popup.check_network_request(&req).matched
            || self.ad_domain(url, source)
            || (!gesture && self.engine.check_network_request(&req).matched);
        if ads { Verdict::Ads } else { Verdict::Allow }
    }

    /// Adresse tapée, favori, lien venu d'une autre appli : seule la liste
    /// de malveillance ou d'hameçonnage peut s'y opposer.
    pub fn check_typed(&self, url: &str) -> Verdict {
        self.dangerous(url)
    }

    /// Malveillance d'abord, puis hameçonnage ; `Allow` sinon.
    fn dangerous(&self, url: &str) -> Verdict {
        let hit = |e: &Engine| {
            ["document", "subdocument"]
                .iter()
                .any(|t| Request::new(url, url, t).is_ok_and(|r| e.check_network_request(&r).matched))
        };
        if hit(&self.malware) {
            Verdict::Malware
        } else if hit(&self.phishing) {
            Verdict::Phishing
        } else {
            Verdict::Allow
        }
    }

    /// Domaine entièrement publicitaire : la racine du site, chargée en
    /// cadre tiers, est bloquée (`||ads.example^`, listes de serveurs).
    fn ad_domain(&self, url: &str, source: &str) -> bool {
        let Some(root) = root_of(url) else { return false };
        Request::new(&root, source, "subdocument").is_ok_and(|r| self.engine.check_network_request(&r).matched)
    }

    /// Filtrage cosmétique et scriptlets pour un document à `url`.
    pub fn cosmetic(&self, url: &str) -> Cosmetic {
        let r = self.engine.url_cosmetic_resources(url);
        let mut css = String::new();
        for sel in &r.hide_selectors {
            push_rule(&mut css, sel, "display:none!important");
        }
        let mut procedural = Vec::new();
        for json in r.procedural_actions {
            let css_form = serde_json::from_str::<ProceduralOrActionFilter>(&json).ok().and_then(|f| f.as_css());
            match css_form {
                Some((sel, style)) => push_rule(&mut css, &sel, &style),
                None => procedural.push(json),
            }
        }
        Cosmetic {
            css,
            procedural,
            scriptlets: r.injected_script,
            generichide: r.generichide,
            exceptions: r.exceptions,
        }
    }

    /// Règles génériques déclenchées par des classes / ids présents dans la
    /// page, en CSS prêt à injecter (vide si rien).
    pub fn hidden_selectors(&self, classes: &[String], ids: &[String], exceptions: &HashSet<String>) -> String {
        let mut css = String::new();
        for sel in self.engine.hidden_class_id_selectors(classes, ids, exceptions) {
            push_rule(&mut css, &sel, "display:none!important");
        }
        css
    }
}

/// `sel{style}` — refuse ce qui pourrait sortir de la règle (`{`, `}`) ou
/// charger une ressource (`url(`, `@import`) : les listes sont téléchargées.
fn push_rule(css: &mut String, selector: &str, style: &str) {
    let selector = selector.trim();
    let bad_style = style.contains(['{', '}', '<', '\\']) || style.contains("url(") || style.contains("@import");
    if selector.is_empty() || selector.contains(['{', '}']) || bad_style {
        return;
    }
    css.push_str(selector);
    css.push('{');
    css.push_str(style);
    css.push_str("}\n");
}

/// `https://hôte/` pour une URL http(s).
fn root_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    if host.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{host}/"))
}

/// Déduit le type de ressource adblock d'une requête dont le moteur web ne
/// donne pas le type (Android `WebResourceRequest`) : en-tête `Accept` puis
/// extension du chemin. Pur, sans état.
pub fn infer_resource_type(url: &str, accept: &str) -> &'static str {
    infer_resource_type_full(url, accept, "")
}

/// Comme [`infer_resource_type`], en privilégiant `Sec-Fetch-Dest` quand
/// le moteur web le fournit (valeur exacte, sans heuristique).
pub fn infer_resource_type_full(url: &str, accept: &str, sec_fetch_dest: &str) -> &'static str {
    match sec_fetch_dest.trim().to_ascii_lowercase().as_str() {
        "document" | "iframe" | "frame" | "fencedframe" => return "subdocument",
        "script" | "worker" | "sharedworker" | "serviceworker" | "audioworklet" | "paintworklet" => return "script",
        "style" | "xslt" => return "stylesheet",
        "image" => return "image",
        "font" => return "font",
        "audio" | "video" | "track" => return "media",
        "object" | "embed" => return "object",
        "report" => return "ping",
        "empty" => return "xmlhttprequest",
        _ => {}
    }
    let accept = accept.to_ascii_lowercase();
    if accept.starts_with("text/html") || accept.contains("application/xhtml") {
        return "subdocument";
    }
    if accept.starts_with("image/") {
        return "image";
    }
    if accept.starts_with("text/css") {
        return "stylesheet";
    }
    if accept.starts_with("audio/") || accept.starts_with("video/") {
        return "media";
    }
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let ext = path.rsplit_once('/').map_or(path.as_str(), |(_, f)| f)
        .rsplit_once('.')
        .map_or("", |(_, e)| e);
    match ext {
        "js" | "mjs" => "script",
        "css" => "stylesheet",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "svg" | "ico" | "bmp" => "image",
        "woff" | "woff2" | "ttf" | "otf" | "eot" => "font",
        "mp4" | "webm" | "mp3" | "ogg" | "m3u8" | "m4a" | "ts" | "mpd" => "media",
        "htm" | "html" => "subdocument",
        _ if accept.contains("json") || accept.contains("text/plain") => "xmlhttprequest",
        _ => "other",
    }
}

fn gunzip(data: &[u8]) -> String {
    let mut out = String::new();
    if flate2::read::GzDecoder::new(data).read_to_string(&mut out).is_err() {
        out.clear();
    }
    out
}

/// Décompresse une liste `.txt.gz` (vide si illisible).
pub fn gunzip_list(data: &[u8]) -> String {
    gunzip(data)
}

#[cfg(test)]
mod tests;
