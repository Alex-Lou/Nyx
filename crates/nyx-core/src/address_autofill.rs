//! Remplissage des adresses postales — **politique pure**, partagée par
//! Windows (WebView2) et Android (WebView). Même découpage que les mots de
//! passe (`vault_autofill`) : ici les décisions, un pont JS mince
//! (`assets/address_autofill.js`, [`BRIDGE_JS`]) qui décrit les champs, et
//! des coquilles minces qui affichent la suggestion.
//!
//! Règles :
//! • reconnaissance par l'attribut `autocomplete` d'abord (`street-address`,
//!   `address-line1`, `postal-code`, `address-level2`, `country`, `tel`,
//!   `email`, `name`…), puis une heuristique PRUDENTE sur le nom, l'id et
//!   le libellé (exclusions : recherche, identifiant, carte, coupon…) ;
//! • un formulaire n'est « d'adresse » qu'avec au moins deux champs parmi
//!   rue / code postal / ville (ou un seul déclaré par `autocomplete`
//!   accompagné d'un autre champ d'adresse) : un champ e-mail ou nom seul
//!   ne suffit jamais ;
//! • suggestion seulement sur une page https (ou http de bouclage), cadre
//!   principal, émetteur = hôte de la page, domaine non dangereux, jamais en
//!   navigation privée ; remplissage UNIQUEMENT après un appui ;
//! • proposition d'enregistrement après l'envoi d'un formulaire d'adresse
//!   (rue + code postal ou ville), désactivable ([`OFFER_SAVE_SETTING`]).

use serde_json::Value;

use crate::domain_risk::{analyze_url, Risk};
use crate::url::{host_of, is_loopback_url, origin_of, scheme_of};
use crate::vault_autofill::js_literal;

/// Pont JS injecté dans le cadre principal (même texte sur les deux
/// coquilles ; Android le reçoit par JNI).
pub const BRIDGE_JS: &str = include_str!("../../../assets/address_autofill.js");

/// Réglage synchronisé : `"0"` coupe la proposition d'enregistrement.
pub const OFFER_SAVE_SETTING: &str = "addresses.offer_save";

/// Taille maximale d'un message du pont.
pub const MAX_MESSAGE_LEN: usize = 48 * 1024;
/// Champs lus au plus par message.
pub const MAX_FIELDS: usize = 40;

/// Champ d'adresse reconnu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AddrField {
    Name,
    GivenName,
    FamilyName,
    /// Rue complète (souvent un `textarea`, `street-address`).
    Street,
    Line1,
    Line2,
    Line3,
    PostalCode,
    City,
    Country,
    Tel,
    Email,
}

impl AddrField {
    /// Cœur d'une adresse (au moins deux requis pour un formulaire d'adresse).
    fn is_core(self) -> bool {
        matches!(self, Self::Street | Self::Line1 | Self::PostalCode | Self::City)
    }
}

/// Description d'un champ, telle que postée par le pont.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldDesc {
    pub ac: String,
    pub name: String,
    pub id: String,
    pub label: String,
    /// Type d'`input`, ou `select` / `textarea`.
    pub kind: String,
    /// Valeur (messages d'envoi seulement).
    pub value: String,
}

/// Message du pont.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// Un champ a reçu le focus : proposer de remplir.
    Focus { fields: Vec<FieldDesc> },
    /// Formulaire envoyé : proposer d'enregistrer.
    Submit { fields: Vec<FieldDesc> },
}

fn s(v: &Value, k: &str, max: usize) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").chars().take(max).collect()
}

/// Lit un message du pont (`None` : ignoré — trop gros, mal formé, autre).
pub fn parse_message(raw: &str) -> Option<Message> {
    if raw.len() > MAX_MESSAGE_LEN {
        return None;
    }
    let v: Value = serde_json::from_str(raw).ok()?;
    if v.get("nyx")?.as_str()? != "address" {
        return None;
    }
    let fields: Vec<FieldDesc> = v
        .get("fields")?
        .as_array()?
        .iter()
        .take(MAX_FIELDS)
        .map(|f| FieldDesc {
            ac: s(f, "ac", 60),
            name: s(f, "name", 60),
            id: s(f, "id", 60),
            label: s(f, "label", 80),
            kind: s(f, "type", 20).to_ascii_lowercase(),
            value: s(f, "value", 512),
        })
        .collect();
    match v.get("kind")?.as_str()? {
        "focus" => Some(Message::Focus { fields }),
        "submit" => Some(Message::Submit { fields }),
        _ => None,
    }
}

// ── Reconnaissance des champs ─────────────────────────────────────────────

/// Jetons `autocomplete` → champ. `Err(())` : le site déclare un AUTRE
/// usage (identifiant, carte…), pas d'heuristique ; `Ok(None)` : rien de
/// déclaré, heuristique permise.
fn by_autocomplete(ac: &str) -> Result<Option<AddrField>, ()> {
    let ac = ac.to_ascii_lowercase();
    let token = ac
        .split_whitespace()
        .rfind(|t| {
            !t.starts_with("section-")
                && !matches!(*t, "shipping" | "billing" | "home" | "work" | "mobile" | "fax" | "pager" | "webauthn")
        })
        .unwrap_or("");
    Ok(Some(match token {
        "" | "on" | "off" | "nope" | "false" | "true" => return Ok(None),
        "name" => AddrField::Name,
        "given-name" => AddrField::GivenName,
        "family-name" => AddrField::FamilyName,
        "street-address" => AddrField::Street,
        "address-line1" => AddrField::Line1,
        "address-line2" => AddrField::Line2,
        "address-line3" => AddrField::Line3,
        "postal-code" => AddrField::PostalCode,
        "address-level2" => AddrField::City,
        "country" | "country-name" => AddrField::Country,
        "tel" | "tel-national" => AddrField::Tel,
        "email" => AddrField::Email,
        // Autre usage déclaré (identifiant, carte…) ou valeur inventée pour
        // couper l'autofill (« chrome-off »…) : on respecte.
        _ => return Err(()),
    }))
}

fn norm(s: &str) -> String {
    s.to_lowercase()
}

/// Jetons alphanumériques (camelCase découpé) en minuscules.
fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for c in s.chars() {
        if c.is_alphanumeric() {
            if c.is_uppercase() && prev_lower && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev_lower = c.is_lowercase();
            cur.extend(c.to_lowercase());
        } else {
            prev_lower = false;
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Heuristique prudente sur nom / id / libellé.
fn by_heuristic(f: &FieldDesc) -> Option<AddrField> {
    if !matches!(f.kind.as_str(), "" | "text" | "email" | "tel" | "number" | "select" | "textarea") {
        return None;
    }
    let raw = format!("{} {} {}", f.name, f.id, f.label);
    let toks = tokens(&raw);
    let compact: String = norm(&raw).chars().filter(|c| c.is_alphanumeric()).collect();
    let has = |words: &[&str]| words.iter().any(|w| compact.contains(w));
    let tok = |words: &[&str]| toks.iter().any(|t| words.contains(&t.as_str()));

    const EXCLUDED: &[&str] = &[
        "search", "recherch", "captcha", "coupon", "promo", "voucher", "card", "carte", "iban", "user", "login",
        "password", "motdepasse", "pseudo", "comment", "message", "subject", "objet", "company", "societe",
        "société", "entreprise", "organization", "organisation", "siret", "birth", "naissance", "quantity",
        "quantite", "quantité", "amount", "montant", "token",
    ];
    if has(EXCLUDED) || tok(&["cvv", "cvc", "bic", "tva", "vat", "qty", "otp"]) {
        return None;
    }
    if f.kind == "email" || has(&["email", "courriel"]) {
        return Some(AddrField::Email);
    }
    if f.kind == "tel" || has(&["phone", "telephone", "téléphone", "portable", "mobile"]) || tok(&["tel", "tél", "gsm"]) {
        return Some(AddrField::Tel);
    }
    if has(&["zip", "postal", "postcode", "codepostal", "plz"]) || tok(&["cp", "npa"]) {
        return Some(AddrField::PostalCode);
    }
    if has(&["city", "ville", "town", "locality", "localite", "localité", "commune"]) {
        return Some(AddrField::City);
    }
    if has(&["country", "pays"]) {
        return Some(AddrField::Country);
    }
    if has(&["address2", "addressline2", "line2", "adresse2", "complement", "complément", "appartement", "batiment", "bâtiment"])
        || tok(&["apt", "suite"])
    {
        return Some(AddrField::Line2);
    }
    if has(&["firstname", "prenom", "prénom", "givenname", "forename"]) {
        return Some(AddrField::GivenName);
    }
    if has(&["lastname", "surname", "familyname", "nomdefamille"]) {
        return Some(AddrField::FamilyName);
    }
    if has(&["address", "adresse", "street", "addr"]) || tok(&["rue", "voie"]) {
        return Some(if f.kind == "textarea" { AddrField::Street } else { AddrField::Line1 });
    }
    if has(&["fullname", "nomcomplet"]) || toks == ["name"] || toks == ["nom"] || (tok(&["name", "nom"]) && toks.len() <= 2) {
        return Some(AddrField::Name);
    }
    None
}

/// Champ d'adresse reconnu pour `f` (`autocomplete` d'abord).
pub fn classify(f: &FieldDesc) -> Option<AddrField> {
    if matches!(f.kind.as_str(), "password" | "hidden" | "checkbox" | "radio" | "file" | "submit" | "button") {
        return None;
    }
    match by_autocomplete(&f.ac) {
        Ok(Some(field)) => Some(field),
        Ok(None) => by_heuristic(f),
        Err(()) => None,
    }
}

/// Résultat de la reconnaissance d'un formulaire.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Detection {
    /// (indice du champ, champ reconnu), chaque champ au plus une fois.
    pub fields: Vec<(usize, AddrField)>,
    /// Formulaire d'adresse (sinon : ne rien proposer).
    pub is_address_form: bool,
}

/// Reconnaît un formulaire d'adresse.
pub fn detect(fields: &[FieldDesc]) -> Detection {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    let mut declared_core = 0;
    for (i, f) in fields.iter().enumerate().take(MAX_FIELDS) {
        let Some(kind) = classify(f) else { continue };
        if seen.contains(&kind) {
            continue; // deux « ville » : on n'en remplit qu'une
        }
        seen.push(kind);
        if kind.is_core() && matches!(by_autocomplete(&f.ac), Ok(Some(_))) {
            declared_core += 1;
        }
        out.push((i, kind));
    }
    let core = seen.iter().filter(|k| k.is_core()).count();
    let is_address_form = core >= 2 || (declared_core >= 1 && out.len() >= 2);
    Detection { fields: out, is_address_form }
}

// ── Valeurs ───────────────────────────────────────────────────────────────

/// Une adresse telle que la voit la politique (indépendante du coffre).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AddressValues {
    pub name: String,
    /// Lignes séparées par `\n`.
    pub street: String,
    pub postal_code: String,
    pub city: String,
    pub country: String,
    pub phone: String,
    pub email: String,
}

fn lines(street: &str) -> Vec<&str> {
    street.lines().map(str::trim).filter(|l| !l.is_empty()).collect()
}

/// Valeur à mettre dans un champ `field` d'un formulaire qui contient
/// `present` (une ligne 1 sans ligne 2 reçoit toute la rue).
fn value_for(field: AddrField, kind: &str, v: &AddressValues, present: &[AddrField]) -> String {
    let l = lines(&v.street);
    let (first, rest) = match v.name.trim().split_once(' ') {
        Some((a, b)) => (a.to_string(), b.trim().to_string()),
        None => (v.name.trim().to_string(), String::new()),
    };
    match field {
        AddrField::Name => v.name.trim().to_string(),
        AddrField::GivenName => first,
        AddrField::FamilyName => rest,
        AddrField::Street => {
            if kind == "textarea" {
                l.join("\n")
            } else {
                l.join(", ")
            }
        }
        AddrField::Line1 => {
            if present.contains(&AddrField::Line2) {
                l.first().map(|s| s.to_string()).unwrap_or_default()
            } else {
                l.join(", ")
            }
        }
        AddrField::Line2 => {
            if present.contains(&AddrField::Line3) {
                l.get(1).map(|s| s.to_string()).unwrap_or_default()
            } else {
                l.get(1..).map(|r| r.join(", ")).unwrap_or_default()
            }
        }
        AddrField::Line3 => l.get(2..).map(|r| r.join(", ")).unwrap_or_default(),
        AddrField::PostalCode => v.postal_code.trim().to_string(),
        AddrField::City => v.city.trim().to_string(),
        AddrField::Country => v.country.trim().to_string(),
        AddrField::Tel => v.phone.trim().to_string(),
        AddrField::Email => v.email.trim().to_string(),
    }
}

/// Un champ à remplir : indice, name/id attendus (garde contre un
/// formulaire modifié entre-temps), valeur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FillItem {
    pub index: usize,
    pub name: String,
    pub id: String,
    pub value: String,
}

/// Champs à remplir avec `values` (vides ignorés). Vide si ce n'est pas un
/// formulaire d'adresse.
pub fn fill_items(fields: &[FieldDesc], values: &AddressValues) -> Vec<FillItem> {
    let det = detect(fields);
    if !det.is_address_form {
        return Vec::new();
    }
    let present: Vec<AddrField> = det.fields.iter().map(|(_, k)| *k).collect();
    det.fields
        .iter()
        .filter_map(|&(i, k)| {
            let f = &fields[i];
            let value = value_for(k, &f.kind, values, &present);
            (!value.is_empty()).then(|| FillItem { index: i, name: f.name.clone(), id: f.id.clone(), value })
        })
        .collect()
}

/// Script de remplissage (cadre principal), à exécuter APRÈS l'appui de
/// l'utilisateur. Le pont revérifie l'origine et chaque name/id.
pub fn fill_script(page_url: &str, items: &[FillItem]) -> Option<String> {
    let origin = origin_of(page_url)?;
    if items.is_empty() {
        return None;
    }
    let arr: Vec<Value> = items
        .iter()
        .map(|it| Value::Array(vec![it.index.into(), it.name.clone().into(), it.id.clone().into(), it.value.clone().into()]))
        .collect();
    // JSON (sous-ensemble de JS) rendu sûr comme `js_literal`.
    let json = Value::Array(arr).to_string();
    Some(format!("window.__nyxAddr&&window.__nyxAddr.fill({},{})", js_literal(&origin), safe_json(&json)))
}

/// JSON déjà sérialisé → littéral JS sûr (séparateurs de ligne Unicode et
/// `<` échappés, comme [`js_literal`]).
fn safe_json(json: &str) -> String {
    json.replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029").replace('<', "\\u003c")
}

/// Adresse soumise dans un formulaire d'adresse (rue + code postal ou
/// ville requis), ou `None`.
pub fn from_submission(fields: &[FieldDesc]) -> Option<AddressValues> {
    let det = detect(fields);
    if !det.is_address_form {
        return None;
    }
    let mut v = AddressValues::default();
    let (mut given, mut family) = (String::new(), String::new());
    let mut street: Vec<String> = Vec::new();
    let mut line = [String::new(), String::new(), String::new()];
    for &(i, k) in &det.fields {
        let val = fields[i].value.trim().to_string();
        if val.is_empty() {
            continue;
        }
        match k {
            AddrField::Name => v.name = val,
            AddrField::GivenName => given = val,
            AddrField::FamilyName => family = val,
            AddrField::Street => street = lines(&val).into_iter().map(String::from).collect(),
            AddrField::Line1 => line[0] = val,
            AddrField::Line2 => line[1] = val,
            AddrField::Line3 => line[2] = val,
            AddrField::PostalCode => v.postal_code = val,
            AddrField::City => v.city = val,
            AddrField::Country => v.country = val,
            AddrField::Tel => v.phone = val,
            AddrField::Email => v.email = val,
        }
    }
    if v.name.is_empty() {
        v.name = format!("{given} {family}").trim().to_string();
    }
    if street.is_empty() {
        street = line.into_iter().filter(|l| !l.is_empty()).collect();
    }
    v.street = street.join("\n");
    let ok = !v.street.is_empty() && (!v.postal_code.is_empty() || !v.city.is_empty());
    ok.then_some(v)
}

// ── Où proposer ───────────────────────────────────────────────────────────

/// Suggestion / proposition permise : page https (ou http de bouclage) non
/// dangereuse, émetteur (`source_origin`, fourni par la WebView) = hôte de
/// la page principale, hors navigation privée.
pub fn allowed(page_url: &str, source_origin: &str, private: bool) -> bool {
    if private {
        return false;
    }
    let secure = |u: &str| match scheme_of(u).as_deref() {
        Some("https") => true,
        Some("http") => is_loopback_url(u),
        _ => false,
    };
    if !secure(page_url) || !secure(source_origin) {
        return false;
    }
    let (Some(page), Some(source)) = (host_of(page_url), host_of(source_origin)) else { return false };
    if !page.eq_ignore_ascii_case(&source) {
        return false;
    }
    !matches!(analyze_url(page_url).map(|a| a.risk), Some(Risk::Dangerous))
}

/// Coupe un texte à `max` caractères (« … » ajouté).
fn ellipsize(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// Libellé d'une suggestion : « Maison — 12 rue des Lilas… » ; sans
/// étiquette : « 12 rue des Lilas, Paris ».
pub fn suggestion_label(label: &str, street: &str, city: &str) -> String {
    let first = lines(street).first().map(|s| s.to_string()).unwrap_or_default();
    let (label, city) = (label.trim(), city.trim());
    let detail = match (first.is_empty(), city.is_empty()) {
        (false, false) if label.is_empty() => format!("{first}, {city}"),
        (false, _) => first,
        (true, _) => city.to_string(),
    };
    match (label.is_empty(), detail.is_empty()) {
        (true, _) => ellipsize(&detail, 40),
        (false, true) => ellipsize(label, 40),
        (false, false) => format!("{} — {}", ellipsize(label, 20), ellipsize(&detail, 24)),
    }
}

/// Question d'enregistrement (jamais plus d'une ligne d'adresse).
pub fn save_question(v: &AddressValues) -> String {
    let first = lines(&v.street).first().map(|s| s.to_string()).unwrap_or_default();
    let place = [v.postal_code.trim(), v.city.trim()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    let what = [ellipsize(&first, 40), place].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    format!("Enregistrer cette adresse ? {what}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(ac: &str, name: &str, label: &str, kind: &str) -> FieldDesc {
        FieldDesc { ac: ac.into(), name: name.into(), id: String::new(), label: label.into(), kind: kind.into(), value: String::new() }
    }

    fn with(mut d: FieldDesc, v: &str) -> FieldDesc {
        d.value = v.into();
        d
    }

    fn maison() -> AddressValues {
        AddressValues {
            name: "Alex Martin".into(),
            street: "12 rue des Lilas\nBât. B".into(),
            postal_code: "75011".into(),
            city: "Paris".into(),
            country: "France".into(),
            phone: "0600000000".into(),
            email: "alex@example.org".into(),
        }
    }

    #[test]
    fn autocomplete_d_abord() {
        assert_eq!(classify(&f("shipping street-address", "x", "", "textarea")), Some(AddrField::Street));
        assert_eq!(classify(&f("section-a billing address-line1", "", "", "text")), Some(AddrField::Line1));
        assert_eq!(classify(&f("postal-code", "", "", "text")), Some(AddrField::PostalCode));
        assert_eq!(classify(&f("address-level2", "", "", "text")), Some(AddrField::City));
        assert_eq!(classify(&f("country", "", "", "select")), Some(AddrField::Country));
        assert_eq!(classify(&f("home tel", "", "", "tel")), Some(AddrField::Tel));
        assert_eq!(classify(&f("email", "", "", "email")), Some(AddrField::Email));
        assert_eq!(classify(&f("name", "", "", "text")), Some(AddrField::Name));
        // Le site déclare un autre usage : pas d'heuristique.
        assert_eq!(classify(&f("username", "address", "Adresse", "text")), None);
        assert_eq!(classify(&f("cc-number", "zip", "", "text")), None);
        assert_eq!(classify(&f("chrome-off", "city", "", "text")), None);
        // « off » seul : l'heuristique reste permise (beaucoup de sites).
        assert_eq!(classify(&f("off", "city", "", "text")), Some(AddrField::City));
        assert_eq!(classify(&f("postal-code", "", "", "password")), None);
    }

    #[test]
    fn heuristique_prudente() {
        assert_eq!(classify(&f("", "billing_zip", "", "text")), Some(AddrField::PostalCode));
        assert_eq!(classify(&f("", "cp", "", "text")), Some(AddrField::PostalCode));
        assert_eq!(classify(&f("", "", "Code postal", "text")), Some(AddrField::PostalCode));
        assert_eq!(classify(&f("", "ville", "", "text")), Some(AddrField::City));
        assert_eq!(classify(&f("", "addressLine2", "", "text")), Some(AddrField::Line2));
        assert_eq!(classify(&f("", "adresse", "", "text")), Some(AddrField::Line1));
        assert_eq!(classify(&f("", "adresse", "", "textarea")), Some(AddrField::Street));
        assert_eq!(classify(&f("", "firstName", "", "text")), Some(AddrField::GivenName));
        assert_eq!(classify(&f("", "nom", "", "text")), Some(AddrField::Name));
        assert_eq!(classify(&f("", "telephone", "", "text")), Some(AddrField::Tel));
        assert_eq!(classify(&f("", "", "Adresse e-mail", "text")), Some(AddrField::Email));
        assert_eq!(classify(&f("", "pays", "", "select")), Some(AddrField::Country));
        // Exclusions : jamais deviné.
        for (name, label) in [
            ("username", ""),
            ("q", "Rechercher une adresse"),
            ("search_city", ""),
            ("company_name", ""),
            ("promo_code", "Code promo"),
            ("card_zip", ""),
            ("hotel", ""),
            ("message", "Votre adresse et message"),
            ("ip_address_login", ""),
            ("vat", "Numéro de TVA"),
        ] {
            let got = classify(&f("", name, label, "text"));
            assert!(got.is_none(), "{name} {label} → {got:?}");
        }
        assert_eq!(classify(&f("", "city", "", "date")), None);
    }

    #[test]
    fn formulaire_d_adresse_ou_pas() {
        let login = [f("", "email", "", "email"), f("", "password", "", "password")];
        assert!(!detect(&login).is_address_form);
        let newsletter = [f("", "name", "", "text"), f("email", "", "", "email")];
        assert!(!detect(&newsletter).is_address_form, "nom + e-mail ne suffisent pas");
        let weather = [f("", "zip", "", "text")];
        assert!(!detect(&weather).is_address_form, "un code postal seul ne suffit pas");
        let declared = [f("postal-code", "", "", "text"), f("", "email", "", "email")];
        assert!(detect(&declared).is_address_form, "déclaré + un autre champ");
        let shop = [
            f("", "fullname", "", "text"),
            f("", "address1", "", "text"),
            f("", "address2", "", "text"),
            f("", "zip", "", "text"),
            f("", "city", "", "text"),
            f("", "city_again", "", "text"),
        ];
        let d = detect(&shop);
        assert!(d.is_address_form);
        assert_eq!(d.fields.iter().filter(|(_, k)| *k == AddrField::City).count(), 1, "une seule ville remplie");
    }

    #[test]
    fn valeurs_de_remplissage() {
        let shop = [
            f("given-name", "fn", "", "text"),
            f("family-name", "ln", "", "text"),
            f("address-line1", "a1", "", "text"),
            f("address-line2", "a2", "", "text"),
            f("postal-code", "zip", "", "text"),
            f("address-level2", "city", "", "text"),
            f("country", "country", "", "select"),
            f("", "password", "", "password"),
        ];
        let items = fill_items(&shop, &maison());
        let get = |n: &str| items.iter().find(|i| i.name == n).map(|i| i.value.as_str());
        assert_eq!(get("fn"), Some("Alex"));
        assert_eq!(get("ln"), Some("Martin"));
        assert_eq!(get("a1"), Some("12 rue des Lilas"));
        assert_eq!(get("a2"), Some("Bât. B"));
        assert_eq!(get("zip"), Some("75011"));
        assert_eq!(get("country"), Some("France"));
        assert_eq!(get("password"), None);
        // Une seule ligne de rue dans le formulaire : toute la rue.
        let one = [f("address-line1", "a", "", "text"), f("postal-code", "z", "", "text")];
        assert_eq!(fill_items(&one, &maison())[0].value, "12 rue des Lilas, Bât. B");
        let area = [f("street-address", "s", "", "textarea"), f("postal-code", "z", "", "text")];
        assert_eq!(fill_items(&area, &maison())[0].value, "12 rue des Lilas\nBât. B");
        // Pas un formulaire d'adresse : rien.
        assert!(fill_items(&[f("email", "e", "", "email")], &maison()).is_empty());
    }

    #[test]
    fn script_sur_et_echappe() {
        let items = vec![FillItem { index: 2, name: "a".into(), id: "".into(), value: "</script>\u{2028}\"x".into() }];
        let js = fill_script("https://shop.example/checkout?x=1", &items).unwrap();
        assert!(js.starts_with("window.__nyxAddr&&window.__nyxAddr.fill(\"https://shop.example\","), "{js}");
        assert!(!js.contains("</script>") && !js.contains('\u{2028}'));
        assert!(js.contains("\\u003c/script>"));
        assert!(fill_script("https://a.org/", &[]).is_none());
        assert!(fill_script("javascript:alert(1)", &items).is_none());
    }

    #[test]
    fn enregistrement_apres_envoi() {
        let fields = [
            with(f("", "name", "", "text"), "Alex Martin"),
            with(f("", "address", "", "text"), "12 rue des Lilas"),
            with(f("", "address2", "", "text"), "Bât. B"),
            with(f("", "zip", "", "text"), "75011"),
            with(f("", "city", "", "text"), "Paris"),
            with(f("", "password", "", "password"), "secret"),
        ];
        let v = from_submission(&fields).unwrap();
        assert_eq!(v.street, "12 rue des Lilas\nBât. B");
        assert_eq!((v.postal_code.as_str(), v.city.as_str(), v.name.as_str()), ("75011", "Paris", "Alex Martin"));
        assert_eq!(save_question(&v), "Enregistrer cette adresse ? 12 rue des Lilas, 75011 Paris");
        // Sans rue : rien à proposer.
        let no_street = [with(f("", "zip", "", "text"), "75011"), with(f("", "city", "", "text"), "Paris")];
        assert!(from_submission(&no_street).is_none());
        // Prénom + nom recomposés.
        let split = [
            with(f("given-name", "", "", "text"), "Alex"),
            with(f("family-name", "", "", "text"), "Martin"),
            with(f("street-address", "", "", "textarea"), "1 place X\n\n"),
            with(f("address-level2", "", "", "text"), "Lyon"),
        ];
        assert_eq!(from_submission(&split).unwrap().name, "Alex Martin");
    }

    #[test]
    fn contexte_autorise() {
        let p = "https://shop.example/checkout";
        assert!(allowed(p, "https://shop.example", false));
        assert!(!allowed(p, "https://shop.example", true), "navigation privée");
        assert!(!allowed(p, "https://evil.example", false), "autre émetteur");
        assert!(!allowed("http://shop.example/", "http://shop.example", false), "http");
        assert!(allowed("http://localhost:8080/", "http://localhost:8080", false));
        assert!(!allowed("https://pаypal.com/", "https://pаypal.com", false), "homographe");
        assert!(!allowed("file:///x.html", "file://", false));
        assert!(!allowed("", "", false));
    }

    #[test]
    fn messages_du_pont() {
        let raw = r#"{"nyx":"address","kind":"focus","focus":1,"fields":[{"ac":"postal-code","name":"z","id":"","label":"CP","type":"TEXT"}]}"#;
        let Some(Message::Focus { fields }) = parse_message(raw) else { panic!() };
        assert_eq!(fields[0].kind, "text");
        assert!(matches!(parse_message(r#"{"nyx":"address","kind":"submit","fields":[]}"#), Some(Message::Submit { .. })));
        for bad in ["", "{}", r#"{"nyx":"password"}"#, r#"{"nyx":"address","kind":"eval","fields":[]}"#, r#"{"nyx":"address","kind":"focus"}"#] {
            assert!(parse_message(bad).is_none(), "{bad}");
        }
        let many = format!(r#"{{"nyx":"address","kind":"focus","fields":[{}]}}"#, vec![r#"{"name":"x"}"#; 100].join(","));
        let Some(Message::Focus { fields }) = parse_message(&many) else { panic!() };
        assert_eq!(fields.len(), MAX_FIELDS);
        assert!(parse_message(&"x".repeat(MAX_MESSAGE_LEN + 1)).is_none());
    }

    #[test]
    fn libelles() {
        assert_eq!(suggestion_label("Maison", "12 rue des Lilas\nBât. B", "Paris"), "Maison — 12 rue des Lilas");
        assert_eq!(
            suggestion_label("Maison", "123 boulevard de la Grande Armée", "Paris"),
            "Maison — 123 boulevard de la Gra…"
        );
        assert_eq!(suggestion_label("", "", "Lyon"), "Lyon");
        assert_eq!(suggestion_label("", "1 place X", "Lyon"), "1 place X, Lyon");
        assert_eq!(suggestion_label("", "", ""), "");
        assert!(BRIDGE_JS.contains("__nyxAddr"));
    }
}
