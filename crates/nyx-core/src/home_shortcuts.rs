//! Raccourcis de la page Nouvel onglet — modèle **partagé**, pur, testé.
//!
//! Même format que l'app Android (`HomeShortcuts.kt`) : réglage du coffre
//! `home_shortcuts`, JSON `{"v":1,"s":[{"t":nom,"u":adresse,"c":couleur}]}`
//! (couleur ARGB en entier signé, comme `Int` en Kotlin), donc synchronisé
//! entre le PC et le téléphone comme les autres réglages. Au plus [`MAX`]
//! raccourcis, adresses http(s) seulement, chaque entrée revalidée à la
//! lecture (coffre d'un autre appareil, valeur abîmée).
//!
//! La page ne reçoit que [`payload`] : raccourcis (nom, adresse, couleur,
//! icône `data:`), mode d'affichage, `max` et deux ou trois sites récents.
//! Rien d'autre du coffre.

use serde_json::{json, Value};

/// Raccourcis au plus.
pub const MAX: usize = 8;
/// Nom affiché, en caractères.
pub const MAX_TITLE: usize = 40;
/// Adresse, en octets.
pub const MAX_URL: usize = 2048;
/// Sites récents proposés au plus (un par hôte, hors raccourcis).
pub const RECENT_MAX: usize = 3;
/// Clé du réglage dans le coffre (synchronisée).
pub const VAULT_KEY: &str = "home_shortcuts";
const VERSION: u64 = 1;

/// Couleurs des pastilles (palette Nyx, ARGB), choisies d'après l'hôte —
/// même ordre qu'Android pour que le PC et le téléphone s'accordent.
pub const COLORS: [u32; 7] = [0xFF9D6EF7, 0xFFFF4FA3, 0xFF4AF2C8, 0xFF7AA2FF, 0xFFC8D6FF, 0xFFFFD6EA, 0xFFFFB86B];

/// Un raccourci : nom, adresse http(s), couleur ARGB de la pastille.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub title: String,
    pub url: String,
    pub color: i32,
}

/// Mode d'affichage sur la page Nouvel onglet (Réglages › Raccourcis).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// « Bande discrète + panneau » (défaut).
    #[default]
    Discret,
    /// « Panneau seulement » (au focus de la recherche).
    Focus,
    /// « Masqués ».
    Off,
}

impl Mode {
    pub fn id(self) -> &'static str {
        match self {
            Self::Discret => "discret",
            Self::Focus => "focus",
            Self::Off => "off",
        }
    }

    /// Identifiant connu, sinon `None`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "discret" => Some(Self::Discret),
            "focus" => Some(Self::Focus),
            "off" => Some(Self::Off),
            _ => None,
        }
    }

    /// Libellé des Réglages.
    pub fn label(self) -> &'static str {
        match self {
            Self::Discret => "Bande discrète + panneau",
            Self::Focus => "Panneau seulement",
            Self::Off => "Masqués",
        }
    }

    pub const ALL: [Mode; 3] = [Mode::Discret, Mode::Focus, Mode::Off];
}

/// Résultat d'un ajout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddResult {
    Added(Vec<Shortcut>),
    Exists,
    Full,
    Invalid,
}

impl AddResult {
    /// Message affiché (toast), comme Android.
    pub fn message(&self) -> String {
        match self {
            Self::Added(_) => "Ajouté à l'accueil".to_owned(),
            Self::Exists => "Déjà sur l'accueil".to_owned(),
            Self::Full => format!("L'accueil a déjà {MAX} raccourcis : retirez-en un d'abord"),
            Self::Invalid => "Adresse non valable (http ou https seulement)".to_owned(),
        }
    }
}

/// Adresse http(s) avec un hôte, bornée ; `None` sinon. Gardée telle que
/// saisie (espaces retirés), comme Android.
pub fn clean_url(url: &str) -> Option<String> {
    let u = url.trim();
    if u.is_empty() || u.len() > MAX_URL {
        return None;
    }
    let parsed = ::url::Url::parse(u).ok()?;
    let web = matches!(parsed.scheme(), "http" | "https");
    (web && parsed.host_str().is_some_and(|h| !h.is_empty())).then(|| u.to_owned())
}

/// Hôte en minuscules sans `www.` : une icône par site, un récent par site.
pub fn icon_key(url: &str) -> Option<String> {
    let host = ::url::Url::parse(url.trim()).ok()?.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
    (!host.is_empty()).then_some(host)
}

fn same_url(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

/// `String.hashCode()` de Java (unités UTF-16) : même couleur qu'Android.
fn java_hash(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// Couleur de la pastille d'un hôte (sans `www.`).
pub fn color_for(host: &str) -> i32 {
    COLORS[java_hash(host).rem_euclid(COLORS.len() as i32) as usize] as i32
}

/// `#rrggbb` (alpha ignoré).
pub fn color_css(color: i32) -> String {
    format!("#{:06x}", (color as u32) & 0x00FF_FFFF)
}

fn first_upper(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn bounded_title(s: &str) -> String {
    s.trim().chars().take(MAX_TITLE).collect::<String>().trim_end().to_owned()
}

/// Liste relue et revalidée entrée par entrée ; vide si illisible.
pub fn decode(json: &str) -> Vec<Shortcut> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let mut out: Vec<Shortcut> = Vec::new();
    for o in v.get("s").and_then(Value::as_array).into_iter().flatten() {
        if out.len() >= MAX {
            break;
        }
        let Some(url) = o.get("u").and_then(Value::as_str).and_then(clean_url) else { continue };
        if out.iter().any(|s| same_url(&s.url, &url)) {
            continue;
        }
        let mut title = bounded_title(o.get("t").and_then(Value::as_str).unwrap_or(""));
        if title.is_empty() {
            title = ::url::Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
        }
        let color = o.get("c").and_then(Value::as_i64).map_or(COLORS[0] as i32, |c| c as i32) | 0xFF00_0000_u32 as i32;
        out.push(Shortcut { title, url, color });
    }
    out
}

/// Liste → valeur du réglage `home_shortcuts`.
pub fn encode(list: &[Shortcut]) -> String {
    let items: Vec<Value> = list.iter().map(|s| json!({ "t": s.title, "u": s.url, "c": s.color })).collect();
    json!({ "v": VERSION, "s": items }).to_string()
}

/// Ajoute `url` (nom `title`, sinon l'hôte avec une majuscule).
pub fn add(list: &[Shortcut], url: &str, title: &str) -> AddResult {
    let Some(clean) = clean_url(url) else { return AddResult::Invalid };
    if list.iter().any(|s| same_url(&s.url, &clean)) {
        return AddResult::Exists;
    }
    if list.len() >= MAX {
        return AddResult::Full;
    }
    let host = icon_key(&clean).unwrap_or_default();
    let mut name = bounded_title(title);
    if name.is_empty() {
        name = bounded_title(&first_upper(&host));
    }
    let mut next = list.to_vec();
    next.push(Shortcut { title: name, url: clean, color: color_for(&host) });
    AddResult::Added(next)
}

/// Raccourci déjà présent pour `url` ?
pub fn contains(list: &[Shortcut], url: &str) -> bool {
    list.iter().any(|s| same_url(&s.url, url.trim()))
}

/// Renomme l'entrée `index` (nom vide refusé).
pub fn rename(list: &[Shortcut], index: usize, title: &str) -> Option<Vec<Shortcut>> {
    let name = bounded_title(title);
    if name.is_empty() || index >= list.len() {
        return None;
    }
    let mut next = list.to_vec();
    next[index].title = name;
    Some(next)
}

/// Déplace l'entrée `from` à la place `to`.
pub fn move_item(list: &[Shortcut], from: usize, to: usize) -> Option<Vec<Shortcut>> {
    if from >= list.len() || to >= list.len() || from == to {
        return None;
    }
    let mut next = list.to_vec();
    let item = next.remove(from);
    next.insert(to, item);
    Some(next)
}

/// Retire l'entrée `index`.
pub fn remove(list: &[Shortcut], index: usize) -> Option<Vec<Shortcut>> {
    if index >= list.len() {
        return None;
    }
    let mut next = list.to_vec();
    next.remove(index);
    Some(next)
}

/// Site récent proposé dans le panneau.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    pub title: String,
    pub url: String,
    pub host: String,
}

/// Deux ou trois sites récents (`history` : `(adresse, titre)`, du plus
/// récent au plus ancien) : un par hôte, hors hôtes des raccourcis.
pub fn recent(history: &[(String, String)], list: &[Shortcut]) -> Vec<Recent> {
    let mut hosts: Vec<String> = list.iter().filter_map(|s| icon_key(&s.url)).collect();
    let mut out = Vec::new();
    for (url, title) in history {
        if out.len() >= RECENT_MAX {
            break;
        }
        let Some(url) = clean_url(url) else { continue };
        let Some(host) = icon_key(&url) else { continue };
        if hosts.contains(&host) {
            continue;
        }
        hosts.push(host.clone());
        let mut title = bounded_title(title);
        if title.is_empty() {
            title = host.clone();
        }
        out.push(Recent { title, url, host });
    }
    out
}

/// Ce que la page Nouvel onglet a le droit de voir, et rien de plus.
/// `icon` : URI `data:image/png;base64,…` de l'icône d'un hôte, s'il y en a.
pub fn payload(list: &[Shortcut], mode: Mode, recent: &[Recent], icon: impl Fn(&str) -> Option<String>) -> String {
    let items: Vec<Value> = list
        .iter()
        .map(|s| {
            let i = icon_key(&s.url).and_then(|k| icon(&k)).filter(|d| d.starts_with("data:image/png;base64,"));
            json!({ "t": s.title, "u": s.url, "c": color_css(s.color), "i": i.unwrap_or_default() })
        })
        .collect();
    let recent: Vec<Value> = recent.iter().map(|r| json!({ "t": r.title, "u": r.url, "h": r.host })).collect();
    json!({ "t": "list", "mode": mode.id(), "items": items, "max": MAX, "recent": recent }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(t: &str, u: &str) -> Shortcut {
        Shortcut { title: t.into(), url: u.into(), color: COLORS[0] as i32 }
    }

    #[test]
    fn url_validation() {
        assert_eq!(clean_url("  https://exemple.fr/a "), Some("https://exemple.fr/a".into()));
        assert_eq!(clean_url("http://lan.local"), Some("http://lan.local".into()));
        for bad in ["", "exemple.fr", "javascript:alert(1)", "file:///C:/x", "data:text/html,x", "https://", "nyx://settings"] {
            assert_eq!(clean_url(bad), None, "{bad}");
        }
        assert_eq!(clean_url(&format!("https://a.fr/{}", "x".repeat(MAX_URL))), None);
        assert_eq!(icon_key("https://WWW.Exemple.FR/x").as_deref(), Some("exemple.fr"));
        assert_eq!(icon_key("pas une adresse"), None);
    }

    #[test]
    fn java_hash_matches_android() {
        // Valeurs de `String.hashCode()` (JVM).
        assert_eq!(java_hash(""), 0);
        assert_eq!(java_hash("a"), 97);
        assert_eq!(java_hash("exemple.fr"), 673_901_388);
        assert_eq!(java_hash("été"), 227_742);
        assert_eq!(java_hash("wikipedia.org"), -1_328_826_067);
        // Math.floorMod : 673901388 mod 7 = 6 ; -1328826067 mod 7 = 5.
        assert_eq!(color_for("exemple.fr"), COLORS[6] as i32);
        assert_eq!(color_for("wikipedia.org"), COLORS[5] as i32);
        assert_eq!(color_css(COLORS[0] as i32), "#9d6ef7");
    }

    #[test]
    fn round_trip_and_android_format() {
        let list = vec![Shortcut { title: "Météo".into(), url: "https://meteo.fr/".into(), color: 0xFF4AF2C8_u32 as i32 }];
        let raw = encode(&list);
        let v: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["v"], 1);
        assert_eq!(v["s"][0]["t"], "Météo");
        assert_eq!(v["s"][0]["c"], -11_865_400, "ARGB signé, comme Int en Kotlin");
        assert_eq!(decode(&raw), list);
        // Écrit par Android (JSONObject) : mêmes champs.
        let android = r#"{"v":1,"s":[{"t":"Le Monde","u":"https://www.lemonde.fr","c":-6459657}]}"#;
        assert_eq!(decode(android), vec![Shortcut { title: "Le Monde".into(), url: "https://www.lemonde.fr".into(), color: -6_459_657 }]);
    }

    #[test]
    fn decode_revalidates_everything() {
        let raw = json!({ "v": 1, "s": [
            { "t": "ok", "u": "https://a.fr", "c": 255 },
            { "t": "doublon", "u": "https://a.fr/" },
            { "t": "js", "u": "javascript:alert(1)" },
            { "t": "", "u": "https://b.fr/x" },
            { "t": "x".repeat(200), "u": "https://c.fr" },
            "n'importe quoi",
        ]})
        .to_string();
        let list = decode(&raw);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].color, 0xFF0000FF_u32 as i32, "alpha forcé");
        assert_eq!(list[1].title, "b.fr");
        assert_eq!(list[1].color, COLORS[0] as i32);
        assert_eq!(list[2].title.chars().count(), MAX_TITLE);
        let many: Vec<Value> = (0..20).map(|i| json!({ "t": "s", "u": format!("https://s{i}.fr") })).collect();
        assert_eq!(decode(&json!({ "s": many }).to_string()).len(), MAX);
        for garbage in ["", "null", "[]", "{\"s\":3}", "{"] {
            assert!(decode(garbage).is_empty(), "{garbage}");
        }
    }

    #[test]
    fn edits() {
        let AddResult::Added(list) = add(&[], "https://www.wikipedia.org/", "") else { panic!() };
        assert_eq!(list[0].title, "Wikipedia.org");
        assert_eq!(list[0].color, color_for("wikipedia.org"));
        assert_eq!(add(&list, "https://www.wikipedia.org", "x"), AddResult::Exists);
        assert_eq!(add(&list, "ftp://x", "x"), AddResult::Invalid);
        let full: Vec<Shortcut> = (0..MAX).map(|i| sc("s", &format!("https://s{i}.fr"))).collect();
        assert_eq!(add(&full, "https://neuf.fr", "x"), AddResult::Full);
        assert!(AddResult::Full.message().contains("8 raccourcis"));
        assert!(contains(&list, " https://www.wikipedia.org"));

        let abc = vec![sc("a", "https://a.fr"), sc("b", "https://b.fr"), sc("c", "https://c.fr")];
        let names = |l: &[Shortcut]| l.iter().map(|s| s.title.clone()).collect::<Vec<_>>();
        assert_eq!(names(&rename(&abc, 1, "  Bé ").unwrap()), ["a", "Bé", "c"]);
        assert!(rename(&abc, 1, "   ").is_none() && rename(&abc, 9, "x").is_none());
        assert_eq!(names(&move_item(&abc, 0, 2).unwrap()), ["b", "c", "a"]);
        assert_eq!(names(&move_item(&abc, 2, 0).unwrap()), ["c", "a", "b"]);
        assert!(move_item(&abc, 1, 1).is_none() && move_item(&abc, 0, 3).is_none());
        assert_eq!(names(&remove(&abc, 1).unwrap()), ["a", "c"]);
        assert!(remove(&abc, 3).is_none());
    }

    #[test]
    fn recent_and_payload() {
        let list = vec![sc("A", "https://www.a.fr/")];
        let history: Vec<(String, String)> = [
            ("https://a.fr/page", "A encore"),
            ("https://b.fr/1", "B"),
            ("https://b.fr/2", "B bis"),
            ("file:///C:/x", "fichier"),
            ("https://c.fr/", ""),
            ("https://d.fr/", "D"),
            ("https://e.fr/", "E"),
        ]
        .iter()
        .map(|(u, t)| (u.to_string(), t.to_string()))
        .collect();
        let r = recent(&history, &list);
        assert_eq!(r.iter().map(|x| x.host.as_str()).collect::<Vec<_>>(), ["b.fr", "c.fr", "d.fr"]);
        assert_eq!(r[1].title, "c.fr");

        let json = payload(&list, Mode::Focus, &r, |host| {
            (host == "a.fr").then(|| "data:image/png;base64,AAAA".to_owned())
        });
        let v: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["t"], "list");
        assert_eq!(v["mode"], "focus");
        assert_eq!(v["max"], MAX);
        assert_eq!(v["items"][0]["i"], "data:image/png;base64,AAAA");
        assert_eq!(v["items"][0]["c"], "#9d6ef7");
        assert_eq!(v["recent"][0]["u"], "https://b.fr/1");
        // Icône d'un autre type : jamais transmise.
        let bad = payload(&list, Mode::Discret, &[], |_| Some("data:text/html,<script>".into()));
        assert!(!bad.contains("text/html"));
        assert_eq!(Mode::parse("discret"), Some(Mode::Discret));
        assert_eq!(Mode::parse("x"), None);
        assert_eq!(Mode::default().label(), "Bande discrète + panneau");
    }
}
