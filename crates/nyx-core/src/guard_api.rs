//! NyxGuard — décisions pures partagées par Android (`nyx-ffi`, exports
//! `NyxCore.guard*`) et Windows (`nyx-win`), testées sur l'hôte. Les
//! coquilles ne font que la plomberie : aucune politique n'est dupliquée.
//!
//! État global :
//!   • garde intégrée [`guard`] (règles NyxGuard, interrupteur des
//!     réglages), partagée par tout le processus ;
//!   • moteur courant `Arc<AdFilter>` derrière un `RwLock` : un nouveau
//!     moteur (listes mises à jour) remplace l'ancien d'un coup, les
//!     requêtes en cours finissent sur l'ancien ; un échec de construction
//!     garde le précédent ;
//!   • liste « Autoriser ce site » (hôtes, sous-domaines inclus) ;
//!   • cache LRU borné du filtrage cosmétique par hôte, vidé à chaque
//!     changement de moteur.
//!
//! Jamais de filtrage sur les pages internes de Nyx.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Instant;

use serde_json::json;

use crate::adfilter::{gunzip_list, infer_resource_type_full, AdFilter, Decision, ListKind, ListSource, Verdict};
use crate::https_first::{self, Exceptions};
use crate::nyxguard::NyxGuard;
use crate::tld_block::{self, Blocked, Hard};
use crate::{domain_risk, download_policy, url};

static GUARD: OnceLock<NyxGuard> = OnceLock::new();
static ENGINE: RwLock<Option<Arc<AdFilter>>> = RwLock::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static ALLOW: RwLock<Option<HashSet<String>>> = RwLock::new(None);
static COSMETIC: Mutex<Option<Lru>> = Mutex::new(None);
/// Domaines nationaux bloqués (`None` : présélection).
static BLOCKED: RwLock<Option<Blocked>> = RwLock::new(None);
/// « Continuer en HTTP » (session).
static HTTP_OK: Mutex<Option<Exceptions>> = Mutex::new(None);
/// Graine anti-empreinte de la session (jamais écrite).
static FP_SEED: OnceLock<String> = OnceLock::new();
/// Script anti-empreinte (gabarit).
const FP_JS: &str = include_str!("../../../assets/nyxguard/fp.js");

/// Hôtes des pages internes (Nouvel onglet, page de blocage, Windows).
const INTERNAL_HOSTS: &[&str] = &["appassets.androidplatform.net", "nyx.localhost"];
/// Entrées du cache cosmétique (une par hôte).
const CACHE_HOSTS: usize = 48;
/// Noms de classes / ids acceptés par message (le reste est ignoré).
const MAX_NAMES: usize = 400;
const MAX_NAME_LEN: usize = 120;

/// Garde intégrée (règles NyxGuard + interrupteur « Protection contre les
/// pubs ») : une seule par processus, lue sans verrou.
pub fn guard() -> &'static NyxGuard {
    GUARD.get_or_init(NyxGuard::new)
}

/// Moteur courant (s'il est prêt).
pub fn engine() -> Option<Arc<AdFilter>> {
    ENGINE.read().ok().and_then(|g| g.clone())
}

/// Installe un nouveau moteur (remplace l'ancien, vide le cache).
pub fn install(filter: AdFilter) {
    if let Ok(mut g) = ENGINE.write() {
        *g = Some(Arc::new(filter));
    }
    GENERATION.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut c) = COSMETIC.lock() {
        *c = None;
    }
}

/// Premier moteur depuis les listes intégrées, seulement si aucun n'est
/// encore installé (un cache ou des listes téléchargées ont priorité).
pub fn init_bundled(gz_lists: &[Vec<u8>]) -> bool {
    if engine().is_some() {
        return true;
    }
    let f = AdFilter::from_gz_lists(gz_lists.iter().map(Vec::as_slice));
    if engine().is_none() {
        install(f);
    }
    true
}

/// Texte d'une liste : gzip détecté par son en-tête, sinon UTF-8 (lossy).
fn list_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        gunzip_list(bytes)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Construit et installe un moteur depuis `lists` (`malware[i]` : liste de
/// malveillance), puis l'écrit dans `cache_path` (vide = pas de cache).
/// Renvoie un JSON de statistiques `{ok, ms, lines, cacheBytes}`. Coûteux :
/// à appeler hors du thread UI.
pub fn build(lists: &[Vec<u8>], malware: &[bool], cache_path: &str) -> String {
    let kinds: Vec<ListKind> =
        (0..lists.len()).map(|i| if malware.get(i).copied().unwrap_or(false) { ListKind::Malware } else { ListKind::Ads }).collect();
    build_kinds(lists, &kinds, cache_path)
}

/// Nature d'une liste transmise par Android (`0` pubs, `1` malveillance,
/// `2` hameçonnage ; inconnu = pubs).
pub fn list_kind(code: i32) -> ListKind {
    match code {
        1 => ListKind::Malware,
        2 => ListKind::Phishing,
        _ => ListKind::Ads,
    }
}

/// Comme [`build`], chaque liste avec sa nature (pubs, malveillance,
/// hameçonnage).
pub fn build_kinds(lists: &[Vec<u8>], kinds: &[ListKind], cache_path: &str) -> String {
    let texts: Vec<String> = lists.iter().map(|b| list_text(b)).collect();
    build_texts(texts, kinds, cache_path)
}

/// Comme [`build_kinds`], en consommant les listes : chaque liste non
/// compressée devient son texte sans copie (pic mémoire d'une
/// reconstruction réduit d'autant, l'ancien moteur servant pendant ce
/// temps). Windows : fil `nyx-adfilter`.
pub fn build_kinds_owned(lists: Vec<Vec<u8>>, kinds: &[ListKind], cache_path: &str) -> String {
    let texts: Vec<String> = lists
        .into_iter()
        .map(|b| {
            if b.starts_with(&[0x1f, 0x8b]) {
                gunzip_list(&b)
            } else {
                String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
            }
        })
        .collect();
    build_texts(texts, kinds, cache_path)
}

fn build_texts(texts: Vec<String>, kinds: &[ListKind], cache_path: &str) -> String {
    let t = Instant::now();
    let lines: usize = texts.iter().map(|t| t.lines().count()).sum();
    if lines == 0 {
        return json!({"ok": false, "error": "listes vides"}).to_string();
    }
    let sources: Vec<ListSource> = texts
        .iter()
        .enumerate()
        .map(|(i, text)| ListSource {
            text,
            kind: kinds.get(i).copied().unwrap_or(ListKind::Ads),
        })
        .collect();
    let filter = AdFilter::from_sources(&sources);
    drop(sources);
    drop(texts);
    let mut cache_bytes = 0;
    if !cache_path.is_empty() {
        let data = filter.serialize();
        cache_bytes = data.len();
        if write_atomic(Path::new(cache_path), &data).is_err() {
            cache_bytes = 0;
        }
    }
    install(filter);
    json!({"ok": true, "ms": t.elapsed().as_millis() as u64, "lines": lines, "cacheBytes": cache_bytes}).to_string()
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    std::fs::rename(&tmp, path)
}

/// Relit un moteur sérialisé par [`build`] ; `false` si absent / périmé.
pub fn load_cache(cache_path: &str) -> bool {
    let Ok(data) = std::fs::read(cache_path) else { return false };
    match AdFilter::deserialize(&data) {
        Some(f) => {
            install(f);
            true
        }
        None => false,
    }
}

// ── « Autoriser ce site » ──────────────────────────────────────────────

/// Remplace la liste des sites autorisés (un hôte par ligne).
pub fn set_allowlist(text: &str) {
    let set: HashSet<String> = text
        .lines()
        .map(|l| l.trim().trim_start_matches("www.").to_ascii_lowercase())
        .filter(|h| !h.is_empty() && !h.contains(['/', ' ']))
        .collect();
    if let Ok(mut g) = ALLOW.write() {
        *g = Some(set);
    }
    if let Ok(mut c) = COSMETIC.lock() {
        *c = None;
    }
}

/// Hôte « de site » d'une page (sans `www.`) pour la liste d'autorisation.
pub fn site_host(page_url: &str) -> String {
    url::host_of(page_url).map(|h| h.trim_start_matches("www.").to_owned()).unwrap_or_default()
}

/// La page de premier niveau `page_url` est-elle autorisée (pas de filtrage) ?
pub fn allowlisted(page_url: &str) -> bool {
    let Some(host) = url::host_of(page_url) else { return false };
    let Ok(g) = ALLOW.read() else { return false };
    g.as_ref().is_some_and(|set| set.iter().any(|d| url::host_matches(&host, d)))
}

fn internal(page_url: &str) -> bool {
    url::host_of(page_url).is_some_and(|h| INTERNAL_HOSTS.contains(&h.as_ref()))
}

/// Filtrage actif pour la page de premier niveau `top_url` ?
fn active(top_url: &str) -> bool {
    guard().is_enabled() && !internal(top_url) && !allowlisted(top_url)
}

// ── Décisions ──────────────────────────────────────────────────────────

/// Sous-ressource : `None` = laisser passer, `Some("")` = bloquer,
/// `Some("data:…")` = réponse neutre de substitution. `top_url` = page de
/// premier niveau de l'onglet (liste d'autorisation).
pub fn block_response(url_: &str, source_url: &str, resource_type: &str, top_url: &str) -> Option<String> {
    if resource_type == "document" || !matches!(url::scheme_of(url_).as_deref(), Some("http" | "https")) {
        return None;
    }
    // Pays bloqués, dark web : toujours, même sur un site autorisé.
    if hard(url_).is_some() {
        return Some(String::new());
    }
    if !top_url.is_empty() && (allowlisted(top_url) || internal(top_url)) {
        return None;
    }
    if guard().should_block(url_) {
        return Some(String::new());
    }
    if !guard().is_enabled() {
        return None;
    }
    match engine()?.check(url_, source_url, resource_type) {
        Decision::Allow => None,
        Decision::Block => Some(String::new()),
        Decision::Redirect(data) => Some(data),
    }
}

/// Nouvelle fenêtre vers `url_` ouverte par `opener` : `true` = refuser.
pub fn check_popup(url_: &str, opener: &str) -> bool {
    if !matches!(url::scheme_of(url_).as_deref(), Some("http" | "https")) {
        return false;
    }
    if hard(url_).is_some() {
        return true;
    }
    if !active(opener) {
        return false;
    }
    guard().should_block(url_) || engine().is_some_and(|f| f.check_popup(url_, opener))
}

/// Nouvelle fenêtre (`window.open`, `target=_blank`) vers `url_` depuis la
/// page `opener`, après un geste ; `anchor` = lien réellement touché (vide
/// si le toucher n'était pas sur un lien). `true` = l'ouvrir en onglet.
///
/// Bouclier actif : seulement vers le même site, ou un lien touché qui
/// mène à ce site — les pop-unders (clic n'importe où → `window.open` vers
/// une régie) sont supprimés sans rien ouvrir. Bouclier coupé / site
/// autorisé : listes seulement (`check_popup`).
pub fn popup_allowed(url_: &str, opener: &str, anchor: &str) -> bool {
    if !matches!(url::scheme_of(url_).as_deref(), Some("http" | "https")) || check_popup(url_, opener) {
        return false;
    }
    if !active(opener) {
        return true;
    }
    url::same_site(url_, opener) || (!anchor.is_empty() && url::same_site(anchor, url_))
}

/// Navigation principale décidée par la page : `""`, `"ads"`, `"malware"`
/// ou `"phishing"`.
///
/// Ordre : pays bloqués / dark web (`"tld"`, `"darkweb"`, sans recours),
/// malveillance / hameçonnage (même site autorisé, bouclier coupé), sosie
/// d'un site connu (`"lookalike"`) et adresse IP publique brute (`"ip"`)
/// vers un autre site, puis régies. Un site autorisé n'a ni sosie ni IP.
pub fn check_navigation(url_: &str, from: &str, gesture: bool) -> &'static str {
    if !matches!(url::scheme_of(url_).as_deref(), Some("http" | "https")) || internal(url_) {
        return "";
    }
    if let Some(h) = hard(url_) {
        return h.kind();
    }
    let f = engine();
    // Malveillance et hameçonnage : bloqués même sur un site autorisé ou
    // bouclier coupé.
    let danger = f.as_ref().map_or(Verdict::Allow, |f| f.check_typed(url_));
    if danger.is_dangerous() {
        return danger.as_str();
    }
    if !allowlisted(url_) && (from.is_empty() || !url::same_site(url_, from)) {
        if let Some(kind) = identity(url_) {
            return kind;
        }
    }
    let Some(f) = f else { return "" };
    if !active(from) || allowlisted(url_) {
        return "";
    }
    f.check_navigation(url_, from, gesture).as_str()
}

/// Sosie d'un site connu, ou adresse IP publique brute.
fn identity(url_: &str) -> Option<&'static str> {
    if domain_risk::lookalike_url(url_).is_some() {
        return Some("lookalike");
    }
    tld_block::public_ip(url_).map(|_| "ip")
}

/// « Tab-under » : sur un même geste, la page ouvre une fenêtre vers ce
/// site-ci (la suite de la vidéo « en HD »…) et emmène l'onglet lui-même
/// vers un autre site — la pub prend la place de la page. `anchor` = lien
/// réellement touché (`""` sinon), `popup` = cible de la fenêtre tentée.
/// `true` = annuler cette navigation (sur place). À n'appeler que dans la
/// courte fenêtre qui suit une tentative de popup (décidée par l'appelant).
///
/// Jamais quand la fenêtre visait un autre site (raccourcisseur de liens :
/// la fenêtre est la pub, l'onglet la vraie destination ; paiement ou
/// connexion qui se replie dans l'onglet), ni quand elle est inconnue.
pub fn tab_under(url_: &str, from: &str, anchor: &str, popup: &str) -> bool {
    if !matches!(url::scheme_of(url_).as_deref(), Some("http" | "https")) || internal(url_) {
        return false;
    }
    if from.is_empty() || !active(from) || allowlisted(url_) || url::same_site(url_, from) {
        return false;
    }
    // Le lien touché mène bien là : c'est la navigation voulue.
    if !anchor.is_empty() && url::same_site(anchor, url_) {
        return false;
    }
    !popup.is_empty() && url::same_site(popup, from)
}

/// Dialogues JS rapprochés tolérés avant de les taire.
const MAX_DIALOGS: u32 = 3;

/// Boîte de dialogue demandée par un cadre (`kind` : `alert`, `confirm`,
/// `prompt`, `beforeunload`). `shown`, tenu par l'appelant : pour
/// `beforeunload`, les « Quitter la page ? » déjà montrés pour ce document ;
/// sinon, les dialogues montrés ces dernières secondes (fenêtre glissante,
/// Android : 10 s). `true` = la montrer ; `false` = la taire (alerte
/// acquittée, confirmation / saisie annulées, départ de la page accepté).
///
/// • cadre d'un autre site que la page (iframe de pub) : jamais ;
/// • « Quitter la page ? » : une seule fois par page (les pièges à
///   répétition qui empêchent de partir sont tus) ;
/// • alertes en boucle : au plus [`MAX_DIALOGS`] rapprochées.
pub fn dialog_allowed(kind: &str, frame_url: &str, top_url: &str, shown: u32) -> bool {
    let top = if top_url.is_empty() { frame_url } else { top_url };
    if !active(top) {
        return true;
    }
    if !frame_url.is_empty() && frame_url != top && !url::same_site(frame_url, top) {
        return false;
    }
    match kind {
        "beforeunload" => shown == 0,
        _ => shown < MAX_DIALOGS,
    }
}

/// WebSocket ouvert par un cadre (la WebView ne présente pas ces
/// connexions à `shouldInterceptRequest`) : `true` = le fermer.
pub fn websocket_blocked(url_: &str, frame_url: &str, top_url: &str) -> bool {
    if !matches!(url::scheme_of(url_).as_deref(), Some("ws" | "wss")) {
        return false;
    }
    if hard(url_).is_some() {
        return true;
    }
    let top = if top_url.is_empty() { frame_url } else { top_url };
    if top.is_empty() || !active(top) || internal(frame_url) {
        return false;
    }
    if guard().should_block(url_) {
        return true;
    }
    engine().is_some_and(|f| f.check(url_, frame_url, "websocket") != Decision::Allow)
}

/// Requête émise par un service worker (`ServiceWorkerClient`, jamais vue
/// par `shouldInterceptRequest`) : même décision qu'une sous-ressource,
/// avec le `Referer` comme page source quand il existe.
pub fn worker_response(url_: &str, referer: &str, accept: &str, dest: &str) -> Option<String> {
    let resource_type = infer_resource_type_full(url_, accept, dest);
    let source = if matches!(url::scheme_of(referer).as_deref(), Some("http" | "https")) { referer } else { "" };
    block_response(url_, source, resource_type, source)
}

/// Adresse tapée / favori : `"malware"`, `"phishing"` ou `""`.
/// Mêmes familles que [`check_navigation`] : `"tld"`, `"darkweb"`,
/// `"malware"`, `"phishing"`, `"lookalike"`, `"ip"` ou `""`.
pub fn check_typed(url_: &str) -> &'static str {
    if !matches!(url::scheme_of(url_).as_deref(), Some("http" | "https")) || internal(url_) {
        return "";
    }
    if let Some(h) = hard(url_) {
        return h.kind();
    }
    let danger = engine().map_or(Verdict::Allow, |f| f.check_typed(url_));
    if danger.is_dangerous() {
        return danger.as_str();
    }
    if allowlisted(url_) {
        return "";
    }
    identity(url_).unwrap_or("")
}

/// Verdict qui admet « Continuer quand même » (tout sauf pays bloqué et
/// dark web).
pub fn bypassable(kind: &str) -> bool {
    !matches!(kind, "tld" | "darkweb" | "")
}

// ── Pays bloqués, dark web ─────────────────────────────────────────────

/// Domaine interdit (pays bloqué, dark web) pour une URL, quel qu'en soit
/// le scheme (`https`, `wss`…).
fn hard(url_: &str) -> Option<Hard> {
    let host = url::host_of(url_)?;
    let g = BLOCKED.read().ok()?;
    match g.as_ref() {
        Some(b) => tld_block::hard(&host, b),
        None => {
            static DEFAULTS: OnceLock<Blocked> = OnceLock::new();
            tld_block::hard(&host, DEFAULTS.get_or_init(Blocked::defaults))
        }
    }
}

/// `"tld"`, `"darkweb"` ou `""` : interdit sans recours.
pub fn hard_block(url_: &str) -> &'static str {
    hard(url_).map_or("", |h| h.kind())
}

/// Présélection des pays bloqués (une ligne par domaine).
pub fn default_blocked_tlds() -> String {
    Blocked::defaults().to_text()
}

/// Remplace les domaines nationaux bloqués (texte du fichier local / des
/// préférences : une ligne par domaine).
pub fn set_blocked_tlds(text: &str) {
    if let Ok(mut g) = BLOCKED.write() {
        *g = Some(Blocked::parse(text));
    }
}

/// Domaines nationaux bloqués actuels (texte à enregistrer).
pub fn blocked_tlds() -> String {
    BLOCKED.read().ok().and_then(|g| g.as_ref().map(Blocked::to_text)).unwrap_or_else(default_blocked_tlds)
}

/// Coche / décoche un domaine national ; renvoie la liste à enregistrer.
pub fn set_blocked_tld(tld: &str, on: bool) -> String {
    let mut b = Blocked::parse(&blocked_tlds());
    b.set(tld, on);
    let text = b.to_text();
    set_blocked_tlds(&text);
    text
}

/// Réglages « Pays bloqués » : régions → pays → domaines cochés (JSON).
pub fn countries_json() -> String {
    tld_block::countries_json(&Blocked::parse(&blocked_tlds()))
}

// ── HTTPS d'abord ──────────────────────────────────────────────────────

/// Navigation principale `http://` : `https://…` à tenter d'abord, ou `""`
/// (réseau local, IP, port non standard, « Continuer en HTTP » choisi).
pub fn https_upgrade(url_: &str) -> String {
    if HTTP_OK.lock().ok().is_some_and(|g| g.as_ref().is_some_and(|e| e.allowed(url_))) {
        return String::new();
    }
    https_first::upgrade(url_).unwrap_or_default()
}

/// « Continuer en HTTP » : plus de tentative https pour cet hôte (session).
pub fn https_allow(url_: &str) {
    if let Ok(mut g) = HTTP_OK.lock() {
        g.get_or_insert_with(Exceptions::default).allow(url_);
    }
}

/// Hôtes « Continuer en HTTP » de la session (Réglages), du plus ancien au
/// plus récent.
pub fn https_exceptions() -> Vec<String> {
    HTTP_OK.lock().ok().and_then(|g| g.as_ref().map(Exceptions::hosts)).unwrap_or_default()
}

/// Réglages : HTTPS d'abord de nouveau pour `host` (`""` : tous).
pub fn https_forget(host: &str) {
    if let Ok(mut g) = HTTP_OK.lock() {
        if let Some(e) = g.as_mut() {
            e.forget(host);
        }
    }
}

// ── Alertes ────────────────────────────────────────────────────────────

/// Détails d'une alerte pour l'UI (JSON) : `kind`, `host` et, selon le
/// cas, le verdict du sosie (adresse réelle, caractères trompeurs), le pays
/// bloqué, l'adresse IP.
pub fn alert_json(url_: &str, kind: &str) -> String {
    let host = url::host_of(url_).map(|h| h.into_owned()).unwrap_or_default();
    let mut v: serde_json::Value = match kind {
        "lookalike" => domain_risk::lookalike_url(url_).map(|l| l.to_json()),
        "tld" | "darkweb" => hard(url_).map(|h| h.to_json()),
        _ => None,
    }
    .and_then(|j| serde_json::from_str(&j).ok())
    .unwrap_or_else(|| json!({}));
    v["kind"] = json!(kind);
    v["host"] = json!(host);
    v.to_string()
}

/// Paramètres de la page d'alerte pleine page (`blocked.html?…`) : `k`
/// (famille), `u` (adresse visée), `i` (détails, [`alert_json`]).
pub fn interstitial_query(url_: &str, kind: &str) -> String {
    format!(
        "k={}&u={}&i={}",
        url::form_encode(kind),
        url::form_encode(url_),
        url::form_encode(&alert_json(url_, kind))
    )
}

/// Hôte affiché, caractères trompeurs entre crochets (`p[а]ypal.com`).
fn marked_host(l: &domain_risk::Lookalike) -> String {
    let mut out = String::new();
    for (i, c) in l.unicode_host.chars().enumerate() {
        if l.marks.contains(&i) {
            out.push('[');
            out.push(c);
            out.push(']');
        } else {
            out.push(c);
        }
    }
    out
}

/// Message d'une alerte par-dessus la page (navigation décidée par la page,
/// annulée sur place), en français.
pub fn alert_text(url_: &str, kind: &str) -> String {
    let host = url::host_of(url_).map(|h| h.into_owned()).unwrap_or_default();
    match kind {
        "malware" => format!("Site dangereux bloqué : la page voulait vous emmener sur {host}, connu pour diffuser des logiciels malveillants ou des arnaques. Vous êtes resté sur votre page."),
        "phishing" => format!("Faux site bloqué : la page voulait vous emmener sur {host}, signalé pour hameçonnage (imitation d'une banque, d'une administration, d'un service connu). Vous êtes resté sur votre page."),
        "lookalike" => match domain_risk::lookalike_url(url_) {
            Some(l) => format!(
                "Site sosie : la page voulait vous emmener sur {} — adresse réelle : {}. Attention, {}. Vous êtes resté sur votre page.",
                marked_host(&l),
                l.ascii_host,
                l.explain()
            ),
            None => format!("Site sosie : {host}. Vous êtes resté sur votre page."),
        },
        "ip" => format!("La page voulait vous emmener sur l'adresse IP {host}, sans nom de site : impossible de savoir qui est derrière. Vous êtes resté sur votre page."),
        "tld" | "darkweb" => hard(url_).map_or_else(|| format!("Site bloqué : {host}"), |h| format!("{}. Navigation annulée.", h.explain())),
        "http" => format!("{host} ne propose pas de connexion chiffrée : ce que vous y lisez ou tapez peut être vu ou modifié en route."),
        _ => String::new(),
    }
}

// ── Téléchargements ────────────────────────────────────────────────────

/// Avant un téléchargement : `"block"` (pays bloqué / dark web, sans
/// recours, en silence), alerte JSON (`download_policy::Alert`) pour un
/// exécutable ou un script, ou `""`. `typed` : adresse tapée ou favori à
/// l'origine de l'onglet (`""` sinon).
pub fn download_alert(name: &str, mime: &str, url_: &str, page: &str, typed: &str) -> String {
    if hard(url_).is_some() || (!page.is_empty() && hard(page).is_some()) {
        return "block".to_owned();
    }
    download_policy::alert(name, mime, url_, page, typed).map(|a| a.to_json()).unwrap_or_default()
}

// ── Anti-empreinte ─────────────────────────────────────────────────────

fn fp_seed() -> &'static str {
    FP_SEED.get_or_init(|| {
        let mut b = [0u8; 16];
        if getrandom::getrandom(&mut b).is_err() {
            // Repli : horloge (la graine reste propre à la session).
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
            b = t.to_le_bytes();
        }
        b.iter().map(|x| format!("{x:02x}")).collect()
    })
}

/// Script anti-empreinte (`assets/nyxguard/fp.js`) prêt à injecter en début
/// de document, tous les cadres : graine de la session et sites autorisés
/// (coupé dessus) en place. À réinjecter quand la liste change.
pub fn fp_script() -> String {
    let allow: Vec<String> = ALLOW
        .read()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.iter().cloned().collect()))
        .unwrap_or_default();
    let allow = serde_json::to_string(&allow).unwrap_or_else(|_| "[]".into());
    FP_JS.replacen("'__NYX_FP_SEED__'", &format!("'{}'", fp_seed()), 1).replacen("__NYX_FP_ALLOW__", &allow, 1)
}

// ── Cosmétique & scriptlets ────────────────────────────────────────────

struct Entry {
    /// Paquet JSON pour le script de page.
    payload: String,
    /// Script des scriptlets (enveloppé), `""` si aucun.
    scriptlets: String,
    exceptions: HashSet<String>,
    generichide: bool,
}

struct Lru {
    generation: u64,
    map: HashMap<String, Arc<Entry>>,
    order: VecDeque<String>,
}

impl Lru {
    fn get(&mut self, host: &str) -> Option<Arc<Entry>> {
        let e = self.map.get(host)?.clone();
        if let Some(pos) = self.order.iter().position(|h| h == host) {
            self.order.remove(pos);
        }
        self.order.push_back(host.to_owned());
        Some(e)
    }

    fn put(&mut self, host: String, e: Arc<Entry>) {
        if self.map.insert(host.clone(), e).is_none() {
            self.order.push_back(host);
            while self.order.len() > CACHE_HOSTS {
                if let Some(old) = self.order.pop_front() {
                    self.map.remove(&old);
                }
            }
        }
    }
}

/// Enveloppe d'exécution des scriptlets : une seule fois par document,
/// marqueur non énumérable (le script de page l'interroge).
fn wrap_scriptlets(body: &str) -> String {
    if body.trim().is_empty() {
        return String::new();
    }
    format!(
        "(function(){{if(window.__nyxSl)return;try{{Object.defineProperty(window,'__nyxSl',{{value:1}});}}catch(e){{}}\n{body}\n}})();"
    )
}

fn entry_for(frame_url: &str) -> Option<Arc<Entry>> {
    let host = url::host_of(frame_url)?.into_owned();
    let generation = GENERATION.load(Ordering::Relaxed);
    if let Ok(mut c) = COSMETIC.lock() {
        if let Some(lru) = c.as_mut().filter(|l| l.generation == generation) {
            if let Some(e) = lru.get(&host) {
                return Some(e);
            }
        }
    }
    let f = engine()?;
    let c = f.cosmetic(frame_url);
    let scriptlets = wrap_scriptlets(&c.scriptlets);
    let procedural: Vec<serde_json::Value> =
        c.procedural.iter().filter_map(|p| serde_json::from_str(p).ok()).collect();
    let payload = json!({
        "t": "init",
        "css": c.css,
        "proc": procedural,
        "js": scriptlets,
        "gh": c.generichide,
    })
    .to_string();
    let entry = Arc::new(Entry { payload, scriptlets, exceptions: c.exceptions, generichide: c.generichide });
    if let Ok(mut cache) = COSMETIC.lock() {
        let lru = cache.get_or_insert_with(|| Lru { generation, map: HashMap::new(), order: VecDeque::new() });
        if lru.generation != generation {
            *lru = Lru { generation, map: HashMap::new(), order: VecDeque::new() };
        }
        lru.put(host, entry.clone());
    }
    Some(entry)
}

const OFF: &str = r#"{"t":"init","off":true}"#;

/// Paquet cosmétique du cadre `frame_url` (dans l'onglet dont la page de
/// premier niveau est `top_url`) : `{"t":"init","css","proc","js","gh"}` ou
/// `{"t":"init","off":true}` (bouclier coupé, site autorisé, page interne).
pub fn cosmetic_json(frame_url: &str, top_url: &str) -> String {
    let top = if top_url.is_empty() { frame_url } else { top_url };
    if !active(top) || internal(frame_url) || !matches!(url::scheme_of(frame_url).as_deref(), Some("http" | "https")) {
        return OFF.to_owned();
    }
    entry_for(frame_url).map_or_else(|| OFF.to_owned(), |e| e.payload.clone())
}

/// Scriptlets à injecter au début du document `url_` (amorçage synchrone
/// du cadre principal) ; `""` si aucun.
pub fn scriptlet_script(url_: &str) -> String {
    if !active(url_) || !matches!(url::scheme_of(url_).as_deref(), Some("http" | "https")) {
        return String::new();
    }
    entry_for(url_).map(|e| e.scriptlets.clone()).unwrap_or_default()
}

/// Masquage générique : `message` = `{"c":[classes…],"i":[ids…]}` envoyé
/// par la page. CSS à ajouter (`""` si rien). Entrées bornées.
pub fn generic_css(frame_url: &str, top_url: &str, message: &str) -> String {
    let top = if top_url.is_empty() { frame_url } else { top_url };
    if !active(top) || internal(frame_url) {
        return String::new();
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(message) else { return String::new() };
    let names = |k: &str| -> Vec<String> {
        v.get(k)
            .and_then(|a| a.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str())
                    .filter(|s| !s.is_empty() && s.len() <= MAX_NAME_LEN)
                    .take(MAX_NAMES)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    let (classes, ids) = (names("c"), names("i"));
    if classes.is_empty() && ids.is_empty() {
        return String::new();
    }
    let Some(e) = entry_for(frame_url) else { return String::new() };
    if e.generichide {
        return String::new();
    }
    engine().map(|f| f.hidden_selectors(&classes, &ids, &e.exceptions)).unwrap_or_default()
}

// ── Messages du script de page (`assets/nyxguard/content.js`) ─────────

/// Taille max d'un message du script de page (comme Android).
pub const MAX_PAGE_MESSAGE: usize = 64 * 1024;
/// Longueur max d'une URL portée par un message (WebSocket, lien touché).
const MAX_MESSAGE_URL: usize = 4096;

/// Ce que la coquille fait d'un message du script de page.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PageReply {
    /// Réponse à poster au cadre émetteur (et à lui seul).
    pub reply: Option<String>,
    /// Un élément a été bloqué (compteurs de l'onglet).
    pub blocked: bool,
    /// Toucher de confiance : lien sous le doigt (`""` hors lien), pour
    /// [`popup_allowed`] / [`tab_under`] quand la WebView n'a pas de
    /// « HitTest » (Windows).
    pub tap: Option<String>,
}

/// Message `data` du script de page d'un cadre. `frame_url` = origine
/// RÉELLE du cadre émetteur, donnée par la WebView (jamais lue dans le
/// message) ; `top_url` = page de premier niveau de l'onglet. Même
/// protocole que le pont Android (`NyxGuardAndroid.attach`) :
/// `init` → paquet cosmétique, `ids` → CSS générique, `ws` → verdict,
/// `pop`/`click`/`sticky`/`catcher`/`hist`/`clip`/`vib` → compteur,
/// `tap` (Windows) → lien touché.
pub fn page_message(frame_url: &str, top_url: &str, data: &str) -> PageReply {
    let mut out = PageReply::default();
    if data.len() > MAX_PAGE_MESSAGE || !matches!(url::scheme_of(frame_url).as_deref(), Some("http" | "https")) {
        return out;
    }
    let Ok(msg) = serde_json::from_str::<serde_json::Value>(data) else { return out };
    let text = |k: &str| msg.get(k).and_then(|v| v.as_str()).unwrap_or("");
    match text("t") {
        "pop" | "click" | "sticky" | "catcher" | "hist" | "clip" | "vib" => out.blocked = true,
        "ws" => {
            let (u, id) = (text("u"), msg.get("id").and_then(|v| v.as_u64()));
            if let Some(id) = id.filter(|_| !u.is_empty() && u.len() <= MAX_MESSAGE_URL) {
                if websocket_blocked(u, frame_url, top_url) {
                    out.blocked = true;
                    out.reply = Some(json!({"t": "ws", "id": id}).to_string());
                }
            }
        }
        "init" => out.reply = Some(cosmetic_json(frame_url, top_url)),
        "ids" => {
            let css = generic_css(frame_url, top_url, data);
            if !css.is_empty() {
                out.reply = Some(json!({"t": "css", "css": css}).to_string());
            }
        }
        "tap" => {
            let a = text("a");
            let link = a.len() <= MAX_MESSAGE_URL && matches!(url::scheme_of(a).as_deref(), Some("http" | "https"));
            out.tap = Some(if link { a.to_owned() } else { String::new() });
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L'état est global au processus de test : un seul test l'utilise.
    #[test]
    fn guard_end_to_end() {
        let ads = b"||popads.example^$popup\n||adserver.example^\n||ads.example^\n##.ad-slot\nstream.example##.overlay\nstream.example##+js(nowoif)\n||ads.example/gpt.js$script,redirect=googletagservices_gpt.js\n".to_vec();
        let bad = b"||evil.example^\n".to_vec();
        let phish = b"||phish.example^\n".to_vec();
        let dir = std::env::temp_dir().join(format!("nyxguard-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("engine.dat");
        // Version qui consomme les listes (Windows) : listes vides refusées
        // sans rien installer, octets invalides lus sans panique.
        assert!(build_kinds_owned(vec![Vec::new()], &[], "").contains("\"ok\":false"));
        assert!(build_kinds_owned(vec![vec![0xff, 0xfe]], &[], "").contains("\"ok\":true"));
        let stats = build_kinds(&[ads, bad, phish], &[ListKind::Ads, ListKind::Malware, list_kind(2)], cache.to_str().unwrap());
        assert!(stats.contains("\"ok\":true"), "{stats}");
        assert!(cache.exists());
        assert!(load_cache(cache.to_str().unwrap()));
        assert!(!load_cache(dir.join("absent").to_str().unwrap()));

        let page = "https://stream.example/watch";
        assert_eq!(block_response("https://adserver.example/a.js", page, "script", page).as_deref(), Some(""));
        assert!(block_response("https://ads.example/gpt.js", page, "script", page).is_some_and(|d| d.starts_with("data:")));
        assert_eq!(block_response("https://stream.example/app.js", page, "script", page), None);
        assert!(check_popup("https://popads.example/x", page));
        assert!(!check_popup("https://docs.example/x", page));
        // Pop-under : clic hors lien → régie inconnue des listes : supprimé.
        assert!(!popup_allowed("https://unknown-ads.example/pu", page, ""));
        assert!(!popup_allowed("https://unknown-ads.example/pu", page, "https://stream.example/ep2"));
        assert!(!popup_allowed("https://popads.example/x", page, "https://popads.example/x"));
        assert!(!popup_allowed("intent://x#Intent;end", page, ""));
        // Même site, ou lien touché vers ce site : ouvert.
        assert!(popup_allowed("https://cdn.stream.example/player", page, ""));
        assert!(popup_allowed("https://docs.example/x", page, "https://docs.example/x"));
        assert_eq!(check_navigation("https://adserver.example/r", page, false), "ads");
        assert_eq!(check_navigation("https://adserver.example/r", page, true), "ads");
        assert_eq!(check_typed("https://evil.example/"), "malware");
        assert_eq!(check_typed("https://adserver.example/"), "");
        assert_eq!(check_typed("https://phish.example/x"), "phishing");
        assert_eq!(check_navigation("https://phish.example/x", page, true), "phishing");
        assert_eq!(list_kind(1), ListKind::Malware);
        assert_eq!(list_kind(9), ListKind::Ads);

        // Tab-under : la fenêtre montre ce site, l'onglet part ailleurs que
        // vers le lien touché.
        let ep = "https://stream.example/ep2?hd=1";
        assert!(tab_under("https://unknown-ads.example/lp", page, "", ep));
        assert!(tab_under("https://unknown-ads.example/lp", page, "https://stream.example/ep2", ep));
        assert!(!tab_under("https://docs.example/x", page, "https://docs.example/x", ep));
        assert!(!tab_under("https://cdn.stream.example/ep2", page, "", ep));
        assert!(!tab_under("intent://x#Intent;end", page, "", ep));
        // Fenêtre inconnue ou vers un autre site (raccourcisseur : la pub en
        // fenêtre, la destination dans l'onglet ; repli d'un paiement) : permis.
        assert!(!tab_under("https://unknown-ads.example/lp", page, "", ""));
        assert!(!tab_under("https://dest.example/article", page, "", "https://popads.example/x"));
        assert!(!tab_under("https://pay.example/checkout", page, "", "https://www.pay.example/popup"));

        // Dialogues : cadre tiers jamais, boucles taries, « Quitter ? » une fois.
        assert!(dialog_allowed("alert", page, page, 0));
        assert!(dialog_allowed("confirm", "https://m.stream.example/f", page, 2));
        assert!(!dialog_allowed("alert", page, page, 3));
        assert!(!dialog_allowed("alert", "https://adserver.example/f", page, 0));
        assert!(dialog_allowed("beforeunload", page, page, 0));
        assert!(!dialog_allowed("beforeunload", page, page, 1));

        // WebSocket et service worker.
        assert!(websocket_blocked("wss://adserver.example/feed", page, page));
        assert!(!websocket_blocked("wss://chat.stream.example/ws", page, page));
        assert!(!websocket_blocked("https://adserver.example/", page, page));
        assert_eq!(worker_response("https://adserver.example/a.js", page, "*/*", "script").as_deref(), Some(""));
        assert_eq!(worker_response("https://adserver.example/a.js", "", "*/*", "script").as_deref(), Some(""));
        assert_eq!(worker_response("https://stream.example/app.js", page, "*/*", "script"), None);

        let p = cosmetic_json(page, page);
        assert!(p.contains(".overlay{display:none!important}"), "{p}");
        assert!(p.contains("noWindowOpenIf()"), "{p}");
        assert!(scriptlet_script(page).starts_with("(function(){if(window.__nyxSl)"));
        assert_eq!(scriptlet_script("https://news.example/"), "");
        let css = generic_css("https://news.example/", "https://news.example/", r#"{"c":["ad-slot","x"],"i":[]}"#);
        assert!(css.contains(".ad-slot{"), "{css}");
        assert_eq!(generic_css(page, page, "pas du json"), "");
        // Pages internes : jamais.
        assert_eq!(cosmetic_json("https://appassets.androidplatform.net/newtab.html", ""), OFF);

        // Messages du script de page (même protocole que le pont Android).
        let init = page_message(page, page, r#"{"t":"init"}"#);
        assert!(init.reply.as_deref().is_some_and(|r| r.contains(".overlay{")), "{init:?}");
        assert!(!init.blocked && init.tap.is_none());
        let ws = page_message(page, page, r#"{"t":"ws","id":7,"u":"wss://adserver.example/feed"}"#);
        assert_eq!((ws.reply.as_deref(), ws.blocked), (Some(r#"{"id":7,"t":"ws"}"#), true));
        assert_eq!(page_message(page, page, r#"{"t":"ws","id":8,"u":"wss://chat.stream.example/"}"#), PageReply::default());
        assert_eq!(page_message(page, page, r#"{"t":"ws","u":"wss://adserver.example/"}"#), PageReply::default());
        let ids = page_message("https://news.example/", "https://news.example/", r#"{"t":"ids","c":["ad-slot"],"i":[]}"#);
        assert!(ids.reply.as_deref().is_some_and(|r| r.starts_with(r#"{"css":".ad-slot{"#)), "{ids:?}");
        assert!(page_message(page, page, r#"{"t":"sticky","g":false}"#).blocked);
        assert_eq!(page_message(page, page, r#"{"t":"tap","a":"https://docs.example/x"}"#).tap.as_deref(), Some("https://docs.example/x"));
        assert_eq!(page_message(page, page, r#"{"t":"tap","a":"javascript:x"}"#).tap.as_deref(), Some(""));
        assert_eq!(page_message(page, page, r#"{"t":"tap"}"#).tap.as_deref(), Some(""));
        // Cadre sans origine http(s), message géant, déchets : rien.
        assert_eq!(page_message("about:blank", page, r#"{"t":"init"}"#), PageReply::default());
        assert_eq!(page_message(page, page, &format!(r#"{{"t":"pop","x":"{}"}}"#, "a".repeat(MAX_PAGE_MESSAGE))), PageReply::default());
        assert_eq!(page_message(page, page, "pas du json"), PageReply::default());
        assert_eq!(page_message(page, page, r#"{"t":"eval"}"#), PageReply::default());

        // « Autoriser ce site » : plus de filtrage, sauf la malveillance.
        set_allowlist("www.stream.example\n\n");
        assert!(allowlisted("https://m.stream.example/x"));
        assert_eq!(site_host("https://www.stream.example/x"), "stream.example");
        assert_eq!(block_response("https://adserver.example/a.js", page, "script", page), None);
        assert!(!check_popup("https://popads.example/x", page));
        assert!(popup_allowed("https://unknown-ads.example/pu", page, ""));
        assert_eq!(cosmetic_json(page, page), OFF);
        assert_eq!(check_navigation("https://evil.example/", page, true), "malware");
        assert!(!tab_under("https://unknown-ads.example/lp", page, "", "https://stream.example/ep2"));
        assert!(dialog_allowed("alert", "https://adserver.example/f", page, 9));
        assert!(!websocket_blocked("wss://adserver.example/feed", page, page));
        assert_eq!(worker_response("https://adserver.example/a.js", page, "*/*", "script"), None);
        set_allowlist("");
        assert!(!allowlisted(page));

        // Pays bloqués (présélection), dark web : partout, sans recours.
        assert_eq!(hard_block("https://mail.ru/"), "tld");
        assert_eq!(check_typed("https://yandex.ru/"), "tld");
        assert_eq!(check_navigation("https://xn--d1abbgf6aiiy.xn--p1ai/", page, true), "tld");
        assert_eq!(check_navigation("http://abc.onion/", page, true), "darkweb");
        assert_eq!(block_response("https://cdn.example.ru/a.js", page, "script", page).as_deref(), Some(""));
        assert_eq!(block_response("https://ads.example.by/f", page, "subdocument", page).as_deref(), Some(""));
        assert!(websocket_blocked("wss://chat.example.ir/ws", page, page));
        assert!(check_popup("https://x.onion.ws/", page));
        assert!(!popup_allowed("https://stream.example.ro/x", page, "https://stream.example.ro/x"));
        assert_eq!(download_alert("a.pdf", "application/pdf", "https://files.example.su/a.pdf", page, ""), "block");
        assert!(!bypassable("tld") && !bypassable("darkweb") && bypassable("lookalike") && bypassable("malware"));
        let t = set_blocked_tld(".fr", true);
        assert!(t.contains("fr\n"));
        assert_eq!(check_typed("https://www.example.fr/"), "tld");
        set_blocked_tlds("cn\n");
        assert_eq!(check_typed("https://mail.ru/"), "");
        assert_eq!(check_typed("https://baidu.cn/"), "tld");
        assert!(countries_json().contains("{\"label\":\".cn\",\"on\":true,\"tld\":\"cn\"}"));
        set_blocked_tlds(&default_blocked_tlds());
        assert!(blocked_tlds().contains("xn--p1ai"));
        let j: serde_json::Value = serde_json::from_str(&alert_json("https://mail.ru/", "tld")).unwrap();
        assert_eq!((j["country"].as_str(), j["kind"].as_str()), (Some("Russie"), Some("tld")));
        assert!(alert_text("https://mail.ru/", "tld").contains(".ru (Russie)"));

        // Sosies, IP publiques : vers un autre site seulement, jamais sur un
        // site autorisé.
        assert_eq!(check_typed("https://xn--pypal-4ve.com/login"), "lookalike");
        assert_eq!(check_navigation("https://paypa1.com/", page, true), "lookalike");
        assert_eq!(check_navigation("https://paypa1.com/b", "https://paypa1.com/a", true), "", "déjà sur ce site");
        assert_eq!(check_typed("http://95.213.4.5/"), "ip");
        assert_eq!(check_typed("http://192.168.1.20:8080/"), "");
        assert_eq!(check_typed("https://paypal.com/"), "");
        let text = alert_text("https://xn--pypal-4ve.com/", "lookalike");
        assert!(text.contains("p[а]ypal.com") && text.contains("xn--pypal-4ve.com"), "{text}");
        let q = interstitial_query("https://xn--pypal-4ve.com/", "lookalike");
        assert!(q.starts_with("k=lookalike&u=https%3A%2F%2Fxn--pypal-4ve.com%2F&i="), "{q}");
        set_allowlist("paypa1.com\n");
        assert_eq!(check_typed("https://paypa1.com/"), "");
        assert!(fp_script().contains("[\"paypa1.com\"]"));
        set_allowlist("");

        // HTTPS d'abord, « Continuer en HTTP » pour la session.
        assert_eq!(https_upgrade("http://plain.example/x"), "https://plain.example/x");
        assert_eq!(https_upgrade("http://192.168.1.2/"), "");
        https_allow("http://plain.example/");
        assert_eq!(https_upgrade("http://plain.example/y"), "");
        assert!(https_exceptions().contains(&"plain.example".to_owned()));
        https_forget("plain.example");
        assert_eq!(https_upgrade("http://plain.example/y"), "https://plain.example/y");
        https_allow("http://plain.example/");

        // Téléchargements, anti-empreinte.
        assert!(download_alert("app.apk", "", "https://files.example/app.apk", page, "").contains("\"level\":\"danger\""));
        assert_eq!(download_alert("a.pdf", "application/pdf", "https://files.example/a.pdf", page, ""), "");
        let fp = fp_script();
        assert!(!fp.contains("__NYX_FP_SEED__") && !fp.contains("__NYX_FP_ALLOW__"));
        assert!(fp.contains("var ALLOW = [];"));
        assert_eq!(fp, fp_script(), "graine stable pour la session");

        // Cache LRU borné.
        for i in 0..(CACHE_HOSTS + 10) {
            let _ = cosmetic_json(&format!("https://h{i}.example/"), "");
        }
        let n = COSMETIC.lock().unwrap().as_ref().map_or(0, |l| l.map.len());
        assert!(n <= CACHE_HOSTS, "{n}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
