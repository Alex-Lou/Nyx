//! Domaines bloqués par famille — pur, sans I/O.
//!
//! • **Racines alternatives et passerelles du dark web** (`.onion`, `.i2p`,
//!   `.bit`…, `*.onion.ws`, `*.tor2web.*`…) : toujours bloquées, sans
//!   contournement possible.
//! • **Pays bloqués** (domaines nationaux, ccTLD, y compris leurs formes
//!   IDN et punycode : `.рф` = `xn--p1ai`) : choisis par l'utilisateur
//!   (Réglages › Pays bloqués), présélection [`DEFAULT_BLOCKED`].
//! • **Adresse IP publique brute** : signalée (avertissement), jamais
//!   bloquée ; les plages privées / locales ne le sont jamais.
//!
//! Limite assumée : seuls les NOMS sont jugés. Un site d'un de ces pays
//! hébergé sous `.com`, ou joint par son adresse IP, passe : la WebView ne
//! donne ni le DNS ni l'IP, aucune géolocalisation n'est tentée.

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::OnceLock;

use crate::url;

/// Grandes régions du monde (ordre d'affichage des Réglages).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Europe,
    MiddleEast,
    Asia,
    Africa,
    Americas,
    Oceania,
}

impl Region {
    pub const ALL: [Region; 6] =
        [Region::Europe, Region::MiddleEast, Region::Asia, Region::Africa, Region::Americas, Region::Oceania];

    pub fn name(self) -> &'static str {
        match self {
            Region::Europe => "Europe",
            Region::MiddleEast => "Moyen-Orient",
            Region::Asia => "Asie",
            Region::Africa => "Afrique",
            Region::Americas => "Amériques",
            Region::Oceania => "Océanie et Antarctique",
        }
    }
}

/// Un pays ou territoire : code ISO 3166 (drapeau), nom, domaines
/// nationaux (forme affichée ; les IDN sont convertis en punycode).
#[derive(Debug, PartialEq, Eq)]
pub struct Country {
    pub iso: &'static str,
    pub name: &'static str,
    pub region: Region,
    pub tlds: &'static [&'static str],
}

impl Country {
    /// Drapeau (indicateurs régionaux Unicode du code ISO).
    pub fn flag(&self) -> String {
        self.iso
            .chars()
            .filter_map(|c| char::from_u32(0x1F1E6 + (c.to_ascii_lowercase() as u32).checked_sub('a' as u32)?))
            .collect()
    }
}

use Region::{Africa as AF, Americas as AM, Asia as AS, Europe as EU, MiddleEast as ME, Oceania as OC};

const fn c(iso: &'static str, name: &'static str, region: Region, tlds: &'static [&'static str]) -> Country {
    Country { iso, name, region, tlds }
}

/// Domaines nationaux de premier niveau (liste ISO 3166 délégués), par région.
pub const COUNTRIES: &[Country] = &[
    // Europe.
    c("ad", "Andorre", EU, &["ad"]),
    c("al", "Albanie", EU, &["al"]),
    c("at", "Autriche", EU, &["at"]),
    c("ax", "Åland", EU, &["ax"]),
    c("ba", "Bosnie-Herzégovine", EU, &["ba"]),
    c("be", "Belgique", EU, &["be"]),
    c("bg", "Bulgarie", EU, &["bg", "бг"]),
    c("by", "Biélorussie", EU, &["by", "бел"]),
    c("ch", "Suisse", EU, &["ch"]),
    c("cy", "Chypre", EU, &["cy"]),
    c("cz", "Tchéquie", EU, &["cz"]),
    c("de", "Allemagne", EU, &["de"]),
    c("dk", "Danemark", EU, &["dk"]),
    c("ee", "Estonie", EU, &["ee"]),
    c("es", "Espagne", EU, &["es"]),
    c("fi", "Finlande", EU, &["fi"]),
    c("fo", "Îles Féroé", EU, &["fo"]),
    c("fr", "France", EU, &["fr"]),
    c("gb", "Royaume-Uni", EU, &["uk"]),
    c("gg", "Guernesey", EU, &["gg"]),
    c("gi", "Gibraltar", EU, &["gi"]),
    c("gr", "Grèce", EU, &["gr", "ελ"]),
    c("hr", "Croatie", EU, &["hr"]),
    c("hu", "Hongrie", EU, &["hu"]),
    c("ie", "Irlande", EU, &["ie"]),
    c("im", "Île de Man", EU, &["im"]),
    c("is", "Islande", EU, &["is"]),
    c("it", "Italie", EU, &["it"]),
    c("je", "Jersey", EU, &["je"]),
    c("li", "Liechtenstein", EU, &["li"]),
    c("lt", "Lituanie", EU, &["lt"]),
    c("lu", "Luxembourg", EU, &["lu"]),
    c("lv", "Lettonie", EU, &["lv"]),
    c("mc", "Monaco", EU, &["mc"]),
    c("md", "Moldavie", EU, &["md"]),
    c("me", "Monténégro", EU, &["me"]),
    c("mk", "Macédoine du Nord", EU, &["mk", "мкд"]),
    c("mt", "Malte", EU, &["mt"]),
    c("nl", "Pays-Bas", EU, &["nl"]),
    c("no", "Norvège", EU, &["no"]),
    c("pl", "Pologne", EU, &["pl"]),
    c("pt", "Portugal", EU, &["pt"]),
    c("ro", "Roumanie", EU, &["ro"]),
    c("rs", "Serbie", EU, &["rs", "срб"]),
    c("ru", "Russie", EU, &["ru", "su", "рф"]),
    c("se", "Suède", EU, &["se"]),
    c("si", "Slovénie", EU, &["si"]),
    c("sj", "Svalbard et Jan Mayen", EU, &["sj"]),
    c("sk", "Slovaquie", EU, &["sk"]),
    c("sm", "Saint-Marin", EU, &["sm"]),
    c("ua", "Ukraine", EU, &["ua", "укр"]),
    c("va", "Vatican", EU, &["va"]),
    // Moyen-Orient.
    c("ae", "Émirats arabes unis", ME, &["ae", "امارات"]),
    c("bh", "Bahreïn", ME, &["bh", "البحرين"]),
    c("il", "Israël", ME, &["il"]),
    c("iq", "Irak", ME, &["iq", "عراق"]),
    c("ir", "Iran", ME, &["ir", "ایران"]),
    c("jo", "Jordanie", ME, &["jo", "الاردن"]),
    c("kw", "Koweït", ME, &["kw"]),
    c("lb", "Liban", ME, &["lb"]),
    c("om", "Oman", ME, &["om", "عمان"]),
    c("ps", "Palestine", ME, &["ps", "فلسطين"]),
    c("qa", "Qatar", ME, &["qa", "قطر"]),
    c("sa", "Arabie saoudite", ME, &["sa", "السعودية"]),
    c("sy", "Syrie", ME, &["sy", "سورية"]),
    c("tr", "Turquie", ME, &["tr"]),
    c("ye", "Yémen", ME, &["ye", "اليمن"]),
    // Asie.
    c("af", "Afghanistan", AS, &["af"]),
    c("am", "Arménie", AS, &["am", "հայ"]),
    c("az", "Azerbaïdjan", AS, &["az"]),
    c("bd", "Bangladesh", AS, &["bd", "বাংলা"]),
    c("bn", "Brunei", AS, &["bn"]),
    c("bt", "Bhoutan", AS, &["bt"]),
    c("cn", "Chine", AS, &["cn", "中国", "中國"]),
    c("ge", "Géorgie", AS, &["ge", "გე"]),
    c("hk", "Hong Kong", AS, &["hk", "香港"]),
    c("id", "Indonésie", AS, &["id"]),
    c("in", "Inde", AS, &["in", "भारत"]),
    c("io", "Territoire britannique de l'océan Indien", AS, &["io"]),
    c("jp", "Japon", AS, &["jp"]),
    c("kg", "Kirghizistan", AS, &["kg"]),
    c("kh", "Cambodge", AS, &["kh"]),
    c("kp", "Corée du Nord", AS, &["kp"]),
    c("kr", "Corée du Sud", AS, &["kr", "한국"]),
    c("kz", "Kazakhstan", AS, &["kz", "қаз"]),
    c("la", "Laos", AS, &["la"]),
    c("lk", "Sri Lanka", AS, &["lk", "ලංකා"]),
    c("mm", "Birmanie", AS, &["mm"]),
    c("mn", "Mongolie", AS, &["mn", "мон"]),
    c("mo", "Macao", AS, &["mo"]),
    c("mv", "Maldives", AS, &["mv"]),
    c("my", "Malaisie", AS, &["my"]),
    c("np", "Népal", AS, &["np"]),
    c("ph", "Philippines", AS, &["ph"]),
    c("pk", "Pakistan", AS, &["pk"]),
    c("sg", "Singapour", AS, &["sg", "新加坡"]),
    c("th", "Thaïlande", AS, &["th", "ไทย"]),
    c("tj", "Tadjikistan", AS, &["tj"]),
    c("tl", "Timor oriental", AS, &["tl"]),
    c("tm", "Turkménistan", AS, &["tm"]),
    c("tw", "Taïwan", AS, &["tw", "台灣", "台湾"]),
    c("uz", "Ouzbékistan", AS, &["uz"]),
    c("vn", "Viêt Nam", AS, &["vn"]),
    // Afrique.
    c("ac", "Île de l'Ascension", AF, &["ac"]),
    c("ao", "Angola", AF, &["ao"]),
    c("bf", "Burkina Faso", AF, &["bf"]),
    c("bi", "Burundi", AF, &["bi"]),
    c("bj", "Bénin", AF, &["bj"]),
    c("bw", "Botswana", AF, &["bw"]),
    c("cd", "République démocratique du Congo", AF, &["cd"]),
    c("cf", "Centrafrique", AF, &["cf"]),
    c("cg", "Congo", AF, &["cg"]),
    c("ci", "Côte d'Ivoire", AF, &["ci"]),
    c("cm", "Cameroun", AF, &["cm"]),
    c("cv", "Cap-Vert", AF, &["cv"]),
    c("dj", "Djibouti", AF, &["dj"]),
    c("dz", "Algérie", AF, &["dz", "الجزائر"]),
    c("eg", "Égypte", AF, &["eg", "مصر"]),
    c("er", "Érythrée", AF, &["er"]),
    c("et", "Éthiopie", AF, &["et"]),
    c("ga", "Gabon", AF, &["ga"]),
    c("gh", "Ghana", AF, &["gh"]),
    c("gm", "Gambie", AF, &["gm"]),
    c("gn", "Guinée", AF, &["gn"]),
    c("gq", "Guinée équatoriale", AF, &["gq"]),
    c("gw", "Guinée-Bissau", AF, &["gw"]),
    c("ke", "Kenya", AF, &["ke"]),
    c("km", "Comores", AF, &["km"]),
    c("lr", "Liberia", AF, &["lr"]),
    c("ls", "Lesotho", AF, &["ls"]),
    c("ly", "Libye", AF, &["ly"]),
    c("ma", "Maroc", AF, &["ma", "المغرب"]),
    c("mg", "Madagascar", AF, &["mg"]),
    c("ml", "Mali", AF, &["ml"]),
    c("mr", "Mauritanie", AF, &["mr"]),
    c("mu", "Maurice", AF, &["mu"]),
    c("mw", "Malawi", AF, &["mw"]),
    c("mz", "Mozambique", AF, &["mz"]),
    c("na", "Namibie", AF, &["na"]),
    c("ne", "Niger", AF, &["ne"]),
    c("ng", "Nigeria", AF, &["ng"]),
    c("re", "La Réunion", AF, &["re"]),
    c("rw", "Rwanda", AF, &["rw"]),
    c("sc", "Seychelles", AF, &["sc"]),
    c("sd", "Soudan", AF, &["sd", "سودان"]),
    c("sh", "Sainte-Hélène", AF, &["sh"]),
    c("sl", "Sierra Leone", AF, &["sl"]),
    c("sn", "Sénégal", AF, &["sn"]),
    c("so", "Somalie", AF, &["so"]),
    c("ss", "Soudan du Sud", AF, &["ss"]),
    c("st", "Sao Tomé-et-Principe", AF, &["st"]),
    c("sz", "Eswatini", AF, &["sz"]),
    c("td", "Tchad", AF, &["td"]),
    c("tg", "Togo", AF, &["tg"]),
    c("tn", "Tunisie", AF, &["tn", "تونس"]),
    c("tz", "Tanzanie", AF, &["tz"]),
    c("ug", "Ouganda", AF, &["ug"]),
    c("yt", "Mayotte", AF, &["yt"]),
    c("za", "Afrique du Sud", AF, &["za"]),
    c("zm", "Zambie", AF, &["zm"]),
    c("zw", "Zimbabwe", AF, &["zw"]),
    // Amériques.
    c("ag", "Antigua-et-Barbuda", AM, &["ag"]),
    c("ai", "Anguilla", AM, &["ai"]),
    c("ar", "Argentine", AM, &["ar"]),
    c("aw", "Aruba", AM, &["aw"]),
    c("bb", "Barbade", AM, &["bb"]),
    c("bm", "Bermudes", AM, &["bm"]),
    c("bo", "Bolivie", AM, &["bo"]),
    c("br", "Brésil", AM, &["br"]),
    c("bs", "Bahamas", AM, &["bs"]),
    c("bz", "Belize", AM, &["bz"]),
    c("ca", "Canada", AM, &["ca"]),
    c("cl", "Chili", AM, &["cl"]),
    c("co", "Colombie", AM, &["co"]),
    c("cr", "Costa Rica", AM, &["cr"]),
    c("cu", "Cuba", AM, &["cu"]),
    c("cw", "Curaçao", AM, &["cw"]),
    c("dm", "Dominique", AM, &["dm"]),
    c("do", "République dominicaine", AM, &["do"]),
    c("ec", "Équateur", AM, &["ec"]),
    c("fk", "Îles Malouines", AM, &["fk"]),
    c("gd", "Grenade", AM, &["gd"]),
    c("gf", "Guyane", AM, &["gf"]),
    c("gl", "Groenland", AM, &["gl"]),
    c("gp", "Guadeloupe", AM, &["gp"]),
    c("gs", "Géorgie du Sud", AM, &["gs"]),
    c("gt", "Guatemala", AM, &["gt"]),
    c("gy", "Guyana", AM, &["gy"]),
    c("hn", "Honduras", AM, &["hn"]),
    c("ht", "Haïti", AM, &["ht"]),
    c("jm", "Jamaïque", AM, &["jm"]),
    c("kn", "Saint-Christophe-et-Niévès", AM, &["kn"]),
    c("ky", "Îles Caïmans", AM, &["ky"]),
    c("lc", "Sainte-Lucie", AM, &["lc"]),
    c("mq", "Martinique", AM, &["mq"]),
    c("ms", "Montserrat", AM, &["ms"]),
    c("mx", "Mexique", AM, &["mx"]),
    c("ni", "Nicaragua", AM, &["ni"]),
    c("pa", "Panama", AM, &["pa"]),
    c("pe", "Pérou", AM, &["pe"]),
    c("pm", "Saint-Pierre-et-Miquelon", AM, &["pm"]),
    c("pr", "Porto Rico", AM, &["pr"]),
    c("py", "Paraguay", AM, &["py"]),
    c("sr", "Suriname", AM, &["sr"]),
    c("sv", "Salvador", AM, &["sv"]),
    c("sx", "Saint-Martin (partie néerlandaise)", AM, &["sx"]),
    c("tc", "Îles Turques-et-Caïques", AM, &["tc"]),
    c("tt", "Trinité-et-Tobago", AM, &["tt"]),
    c("us", "États-Unis", AM, &["us"]),
    c("uy", "Uruguay", AM, &["uy"]),
    c("vc", "Saint-Vincent-et-les-Grenadines", AM, &["vc"]),
    c("ve", "Venezuela", AM, &["ve"]),
    c("vg", "Îles Vierges britanniques", AM, &["vg"]),
    c("vi", "Îles Vierges des États-Unis", AM, &["vi"]),
    // Océanie et Antarctique.
    c("aq", "Antarctique", OC, &["aq"]),
    c("as", "Samoa américaines", OC, &["as"]),
    c("au", "Australie", OC, &["au"]),
    c("cc", "Îles Cocos", OC, &["cc"]),
    c("ck", "Îles Cook", OC, &["ck"]),
    c("cx", "Île Christmas", OC, &["cx"]),
    c("fj", "Fidji", OC, &["fj"]),
    c("fm", "Micronésie", OC, &["fm"]),
    c("gu", "Guam", OC, &["gu"]),
    c("hm", "Îles Heard-et-MacDonald", OC, &["hm"]),
    c("ki", "Kiribati", OC, &["ki"]),
    c("mh", "Îles Marshall", OC, &["mh"]),
    c("mp", "Îles Mariannes du Nord", OC, &["mp"]),
    c("nc", "Nouvelle-Calédonie", OC, &["nc"]),
    c("nf", "Île Norfolk", OC, &["nf"]),
    c("nr", "Nauru", OC, &["nr"]),
    c("nu", "Niue", OC, &["nu"]),
    c("nz", "Nouvelle-Zélande", OC, &["nz"]),
    c("pf", "Polynésie française", OC, &["pf"]),
    c("pg", "Papouasie-Nouvelle-Guinée", OC, &["pg"]),
    c("pn", "Îles Pitcairn", OC, &["pn"]),
    c("pw", "Palaos", OC, &["pw"]),
    c("sb", "Îles Salomon", OC, &["sb"]),
    c("tf", "Terres australes françaises", OC, &["tf"]),
    c("tk", "Tokelau", OC, &["tk"]),
    c("to", "Tonga", OC, &["to"]),
    c("tv", "Tuvalu", OC, &["tv"]),
    c("vu", "Vanuatu", OC, &["vu"]),
    c("wf", "Wallis-et-Futuna", OC, &["wf"]),
    c("ws", "Samoa", OC, &["ws"]),
];

/// Présélection du propriétaire : Russie (`.ru`, `.su`, `.рф`), Biélorussie
/// (`.by`, `.бел`), Corée du Nord, Cuba, Iran, Syrie, Lettonie, Estonie,
/// Roumanie (domaines latins ; les IDN de ces pays restent à cocher).
pub const DEFAULT_BLOCKED: &[&str] =
    &["ru", "su", "рф", "by", "бел", "kp", "cu", "ir", "sy", "lv", "ee", "ro"];

/// Racines alternatives (hors ICANN) et dark web : toujours bloquées.
pub const DARK_ROOTS: &[&str] = &[
    "onion", "i2p", "loki", "exit", "bit", "zkey", "oz", "gnu", "tor", "bazar", "coin", "lib", "emc", "null", "free",
];

/// Passerelles web connues vers Tor / I2P (domaine et sous-domaines).
pub const GATEWAYS: &[&str] = &[
    "onion.ws", "onion.ly", "onion.pet", "onion.to", "onion.cab", "onion.city", "onion.direct", "onion.link",
    "onion.nu", "onion.sh", "onion.dog", "onion.rip", "onion.lu", "onion.si", "onion.top", "onion.re",
    "onion.moe", "onion.casa", "onion.guide", "onion.lt", "onion.in.net", "onion.live", "onion.plus",
    "onion.foundation", "onion.glass", "onion.press", "onion.run", "onion.nz", "onion.ink", "onion.gq",
    "onion.cx", "onion.ms", "darknet.to", "tor2web.org", "tor2web.io", "tor2web.fi", "tor2web.xyz",
    "tor2web.link", "torlink.co", "i2p.rocks", "i2p.xyz", "i2p.link", "i2p.mk", "i2p.net.ua", "inr.i2p.rocks",
];

/// Domaine de premier niveau ASCII (punycode) d'une forme affichée.
fn ascii_tld(tld: &str) -> String {
    idna::domain_to_ascii(tld).unwrap_or_else(|_| tld.to_owned())
}

/// Index domaine ASCII → pays (calculé une fois).
fn index() -> &'static [(String, usize)] {
    static INDEX: OnceLock<Vec<(String, usize)>> = OnceLock::new();
    INDEX.get_or_init(|| {
        COUNTRIES
            .iter()
            .enumerate()
            .flat_map(|(i, c)| c.tlds.iter().map(move |t| (ascii_tld(t), i)))
            .collect()
    })
}

/// Pays d'un domaine de premier niveau ASCII (`ru`, `xn--p1ai`).
pub fn country_of(tld: &str) -> Option<&'static Country> {
    index().iter().find(|(t, _)| t == tld).map(|(_, i)| &COUNTRIES[*i])
}

/// Forme affichée d'un domaine de premier niveau ASCII (`xn--p1ai` → `рф`).
pub fn display_tld(tld: &str) -> String {
    let (u, _) = idna::domain_to_unicode(tld);
    u
}

/// Ensemble des domaines nationaux bloqués (ASCII, minuscules).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Blocked {
    tlds: HashSet<String>,
}

impl Blocked {
    /// Présélection [`DEFAULT_BLOCKED`].
    pub fn defaults() -> Self {
        Self { tlds: DEFAULT_BLOCKED.iter().map(|t| ascii_tld(t)).collect() }
    }

    /// Une entrée par ligne (forme affichée ou punycode, avec ou sans
    /// point) ; seuls les domaines nationaux connus sont retenus.
    pub fn parse(text: &str) -> Self {
        let tlds = text
            .split(['\n', ',', ' '])
            .map(|l| ascii_tld(l.trim().trim_start_matches('.').to_lowercase().as_str()))
            .filter(|t| country_of(t).is_some())
            .collect();
        Self { tlds }
    }

    /// Une ligne par domaine (ASCII), triée : format du fichier local.
    pub fn to_text(&self) -> String {
        let mut v: Vec<&String> = self.tlds.iter().collect();
        v.sort();
        v.into_iter().map(|t| format!("{t}\n")).collect()
    }

    pub fn contains(&self, tld: &str) -> bool {
        self.tlds.contains(tld)
    }

    pub fn len(&self) -> usize {
        self.tlds.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tlds.is_empty()
    }

    /// Ajoute / retire un domaine (forme affichée ou ASCII).
    pub fn set(&mut self, tld: &str, on: bool) {
        let t = ascii_tld(tld.trim().trim_start_matches('.').to_lowercase().as_str());
        if country_of(&t).is_none() {
            return;
        }
        if on {
            self.tlds.insert(t);
        } else {
            self.tlds.remove(&t);
        }
    }
}

/// Pourquoi un hôte est interdit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hard {
    /// Racine alternative ou passerelle (`.onion`, `x.onion.ws`).
    Dark { root: String },
    /// Domaine national bloqué dans les réglages.
    Country { tld: String, country: &'static Country },
}

impl Hard {
    pub fn kind(&self) -> &'static str {
        match self {
            Hard::Dark { .. } => "darkweb",
            Hard::Country { .. } => "tld",
        }
    }

    /// Phrase pour les alertes (français).
    pub fn explain(&self) -> String {
        match self {
            Hard::Dark { root } => format!("Site bloqué : {root} (réseau anonyme ou racine non officielle), toujours bloqué par Nyx"),
            Hard::Country { tld, country } => format!(
                "Site bloqué : domaine .{} ({}) bloqué dans vos réglages",
                display_tld(tld),
                country.name
            ),
        }
    }

    pub fn to_json(&self) -> String {
        match self {
            Hard::Dark { root } => serde_json::json!({"kind": "darkweb", "tld": root, "why": self.explain()}).to_string(),
            Hard::Country { tld, country } => serde_json::json!({
                "kind": "tld",
                "tld": format!(".{}", display_tld(tld)),
                "country": country.name,
                "flag": country.flag(),
                "why": self.explain(),
            })
            .to_string(),
        }
    }
}

/// Adresse onion (v2 : 16, v3 : 56 caractères base32).
fn onion_address(label: &str) -> bool {
    matches!(label.len(), 16 | 56) && label.bytes().all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
}

/// Racine alternative ou passerelle pour `host` (normalisé, ASCII).
pub fn dark(host: &str) -> Option<Hard> {
    let host = host.trim_end_matches('.');
    let labels: Vec<&str> = host.split('.').collect();
    let last = *labels.last()?;
    if DARK_ROOTS.contains(&last) {
        return Some(Hard::Dark { root: format!(".{last}") });
    }
    if let Some(g) = GATEWAYS.iter().find(|g| url::host_matches(host, g)) {
        return Some(Hard::Dark { root: (*g).to_owned() });
    }
    // `*.tor2web.*`, adresse onion ou I2P suivie d'un autre domaine.
    for (i, l) in labels.iter().enumerate().take(labels.len() - 1) {
        let next = labels.get(i + 1).copied().unwrap_or("");
        if l.starts_with("tor2web") || (*l == "onion" && i > 0 && onion_address(labels[i - 1])) || (*l == "b32" && next == "i2p") {
            return Some(Hard::Dark { root: format!("{l}.{}", labels[i + 1..].join(".")) });
        }
    }
    None
}

/// Domaine interdit pour `host` : passerelle / racine alternative, ou
/// domaine national de `blocked`. Hôtes internes et IP : jamais.
pub fn hard(host: &str, blocked: &Blocked) -> Option<Hard> {
    let host = host.trim().trim_end_matches('.').to_lowercase();
    if host.is_empty() || host.parse::<IpAddr>().is_ok() || host.starts_with('[') || is_internal(&host) {
        return None;
    }
    let ascii = if host.is_ascii() { host } else { idna::domain_to_ascii(&host).ok()? };
    if let Some(d) = dark(&ascii) {
        return Some(d);
    }
    let tld = ascii.rsplit('.').next()?;
    if !ascii.contains('.') || !blocked.contains(tld) {
        return None;
    }
    Some(Hard::Country { tld: tld.to_owned(), country: country_of(tld)? })
}

/// Hôtes des pages internes de Nyx (Android, Windows) : jamais bloqués.
fn is_internal(host: &str) -> bool {
    matches!(host, "appassets.androidplatform.net" | "nyx.localhost" | "nyxui.localhost")
}

/// Adresse IP publique brute (pas de nom) dans une URL http(s) : l'IP, ou
/// `None` (nom de domaine, plage privée / locale).
pub fn public_ip(u: &str) -> Option<String> {
    if !matches!(url::scheme_of(u).as_deref(), Some("http" | "https")) {
        return None;
    }
    let host = url::host_of(u)?;
    let ip: IpAddr = host.trim_start_matches('[').trim_end_matches(']').parse().ok()?;
    (!url::is_local_ip(&ip)).then(|| if ip.is_ipv6() { format!("[{ip}]") } else { ip.to_string() })
}

/// Réglages : régions → pays → domaines, cochés selon `blocked`.
pub fn countries_json(blocked: &Blocked) -> String {
    let regions: Vec<serde_json::Value> = Region::ALL
        .iter()
        .map(|r| {
            let countries: Vec<serde_json::Value> = COUNTRIES
                .iter()
                .filter(|c| c.region == *r)
                .map(|c| {
                    let tlds: Vec<serde_json::Value> = c
                        .tlds
                        .iter()
                        .map(|t| {
                            let a = ascii_tld(t);
                            serde_json::json!({"tld": a, "label": format!(".{t}"), "on": blocked.contains(&a)})
                        })
                        .collect();
                    serde_json::json!({"iso": c.iso, "name": c.name, "flag": c.flag(), "tlds": tlds})
                })
                .collect();
            serde_json::json!({"region": r.name(), "countries": countries})
        })
        .collect();
    serde_json::Value::Array(regions).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_consistent() {
        let mut seen = HashSet::new();
        for c in COUNTRIES {
            assert_eq!(c.iso.len(), 2, "{}", c.name);
            assert_eq!(c.flag().chars().count(), 2, "{}", c.name);
            for t in c.tlds {
                let a = ascii_tld(t);
                assert!(a.is_ascii() && !a.is_empty(), "{t}");
                assert!(seen.insert(a.clone()), "domaine en double : {t}");
            }
        }
        assert!(COUNTRIES.len() > 240, "{}", COUNTRIES.len());
        assert_eq!(country_of("xn--p1ai").unwrap().name, "Russie");
        assert_eq!(country_of("xn--90ais").unwrap().name, "Biélorussie");
        assert_eq!(country_of("uk").unwrap().flag(), "🇬🇧");
        assert_eq!(display_tld("xn--p1ai"), "рф");
        for t in DEFAULT_BLOCKED {
            assert!(country_of(&ascii_tld(t)).is_some(), "{t}");
        }
    }

    #[test]
    fn defaults_and_text_round_trip() {
        let d = Blocked::defaults();
        assert_eq!(d.len(), DEFAULT_BLOCKED.len());
        assert!(d.contains("xn--p1ai") && d.contains("xn--90ais") && d.contains("ro") && !d.contains("fr"));
        let back = Blocked::parse(&d.to_text());
        assert_eq!(back, d);
        // Formes tolérées, inconnues ignorées.
        let p = Blocked::parse(".RU\nрф, .cn  zz\ncom\n");
        assert!(p.contains("ru") && p.contains("xn--p1ai") && p.contains("cn"));
        assert_eq!(p.len(), 3);
        let mut m = Blocked::default();
        m.set(".бел", true);
        m.set("com", true);
        assert!(m.contains("xn--90ais") && m.len() == 1);
        m.set("xn--90ais", false);
        assert!(m.is_empty());
    }

    #[test]
    fn country_blocking_matches_suffix() {
        let d = Blocked::defaults();
        let tld = |h: &str| hard(h, &d).map(|x| x.kind());
        assert_eq!(tld("yandex.ru"), Some("tld"));
        assert_eq!(tld("WWW.Mail.RU."), Some("tld"));
        assert_eq!(tld("kremlin.su"), Some("tld"));
        assert_eq!(tld("президент.рф"), Some("tld"));
        assert_eq!(tld("xn--d1abbgf6aiiy.xn--p1ai"), Some("tld"));
        assert_eq!(tld("gov.by"), Some("tld"));
        assert_eq!(tld("sub.example.ro"), Some("tld"));
        assert_eq!(tld("site.co.ir"), Some("tld"));
        // Pas un suffixe : jamais.
        assert_eq!(tld("ru.example.com"), None);
        assert_eq!(tld("example.ru.com"), None, ".ru.com n'est pas .ru");
        assert_eq!(tld("russia.com"), None);
        assert_eq!(tld("example.fr"), None);
        assert_eq!(tld("ru"), None, "étiquette seule");
        assert_eq!(tld("nyx.localhost"), None);
        assert_eq!(tld("appassets.androidplatform.net"), None);
        assert_eq!(tld("95.213.0.1"), None);
        let h = hard("mail.ru", &d).unwrap();
        assert!(h.explain().contains(".ru (Russie)"), "{}", h.explain());
        let j = hard("пример.рф", &d).unwrap().to_json();
        assert!(j.contains("\"tld\":\".рф\"") && j.contains("🇷🇺"), "{j}");
        assert_eq!(hard("mail.ru", &Blocked::default()), None);
    }

    #[test]
    fn dark_web_always() {
        let none = Blocked::default();
        let dw = |h: &str| hard(h, &none).map(|x| x.kind());
        for h in [
            "facebookcorewwwi.onion", "x.i2p", "a.loki", "b.bit", "c.zkey", "d.null", "e.free", "f.lib", "g.coin",
            "abc.onion.ws", "xyz.onion.ly", "q.onion.pet", "duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion.to",
            "www.tor2web.org", "abc.tor2web.anything", "facebookcorewwwi.onion.example.net", "aaaa.b32.i2p.rocks",
            "zzz.b32.i2p.example.org",
        ] {
            assert_eq!(dw(h), Some("darkweb"), "{h}");
        }
        for h in ["onion.com", "theonion.com", "www.onion.com", "torproject.org", "gnu.org", "coin.example.com", "freebox.fr", "free.fr", "bit.ly", "lib.rs", "exitnode.example"] {
            assert_eq!(dw(h), None, "{h}");
        }
    }

    #[test]
    fn public_ips_only() {
        assert_eq!(public_ip("http://95.213.4.5/x").as_deref(), Some("95.213.4.5"));
        assert_eq!(public_ip("https://[2a00:1450::1]/").as_deref(), Some("[2a00:1450::1]"));
        for u in [
            "http://192.168.1.20:8080/", "http://10.0.0.1/", "http://172.16.4.4/", "http://127.0.0.1/",
            "http://169.254.1.1/", "http://100.64.1.1/", "http://[::1]/", "http://[fd00::1]/", "http://[fe80::1]/",
            "https://example.com/", "nyx://settings", "http://0.0.0.0/",
        ] {
            assert_eq!(public_ip(u), None, "{u}");
        }
    }

    #[test]
    fn settings_json() {
        let j = countries_json(&Blocked::defaults());
        let v: serde_json::Value = serde_json::from_str(&j).unwrap();
        assert_eq!(v.as_array().unwrap().len(), Region::ALL.len());
        assert_eq!(v[0]["region"], "Europe");
        let ru = v[0]["countries"].as_array().unwrap().iter().find(|c| c["iso"] == "ru").unwrap();
        assert_eq!(ru["flag"], "🇷🇺");
        assert_eq!(ru["tlds"].as_array().unwrap().len(), 3);
        assert!(ru["tlds"].as_array().unwrap().iter().all(|t| t["on"] == true));
        let fr = v[0]["countries"].as_array().unwrap().iter().find(|c| c["iso"] == "fr").unwrap();
        assert_eq!(fr["tlds"][0]["on"], false);
    }
}
