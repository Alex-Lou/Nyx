//! Recherche dans les Paramètres : réglages (titres, descriptions, mots
//! clés, synonymes) et identifiants enregistrés du coffre (site ou nom
//! d'utilisateur, JAMAIS le mot de passe : il n'entre même pas ici).
//!
//! Chaque mot tapé doit se retrouver (début de mot, accents et casse
//! ignorés) ; un synonyme vaut le mot qu'il remplace (« mdp » → « mot de
//! passe », « pub » → « NyxGuard »…).

use serde::{Deserialize, Serialize};

use super::fold::{fold, starts_word, words};
use super::index::{self, Category, Entry, CATEGORIES, STOP_WORDS, SYNONYMS};

/// Identifiants montrés au plus.
pub const MAX_LOGINS: usize = 8;

/// Identifiant du coffre, sans mot de passe (`[{id, domain, username}]`,
/// forme de `NyxVault.passwordsJson`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Login {
    pub id: i64,
    pub domain: String,
    #[serde(default)]
    pub username: String,
}

/// Réglage trouvé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub id: &'static str,
    pub category: &'static str,
    pub title: &'static str,
    pub category_title: &'static str,
}

/// Identifiant trouvé : titre (site sans `www.`), site, nom d'utilisateur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LoginHit {
    pub id: i64,
    pub title: String,
    pub site: String,
    pub username: String,
}

/// Résultat d'une recherche, sérialisé tel quel pour les deux coquilles.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Results {
    /// Catégories à montrer ouvertes, dans l'ordre d'affichage.
    pub categories: Vec<&'static str>,
    /// Réglages trouvés, les plus pertinents d'abord.
    pub settings: Vec<Hit>,
    pub passwords: Vec<LoginHit>,
    /// Identifiants trouvés au-delà de [`MAX_LOGINS`].
    pub more_passwords: usize,
    /// Coffre verrouillé alors que la recherche vise les mots de passe :
    /// la coquille affiche « Déverrouillez le coffre… ».
    pub locked: bool,
}

/// Mot tapé, et les expressions qui le remplacent (synonymes).
struct Term {
    word: String,
    alts: &'static [&'static str],
}

impl Term {
    fn hits(&self, hay: &str) -> bool {
        starts_word(hay, &self.word) || self.alts.iter().any(|a| starts_word(hay, a))
    }
}

fn terms(query: &str) -> Vec<Term> {
    let all = words(query);
    let meaningful: Vec<&String> = all.iter().filter(|w| !STOP_WORDS.contains(&w.as_str())).collect();
    let kept: Vec<&String> = if meaningful.is_empty() { all.iter().collect() } else { meaningful };
    kept.into_iter()
        .map(|w| Term {
            word: w.clone(),
            alts: SYNONYMS.iter().find(|(k, _)| *k == w.as_str()).map_or(&[][..], |(_, v)| *v),
        })
        .collect()
}

/// Le mot vise-t-il les mots de passe (« mot », « mdp », « passe »…) ?
fn password_intent(word: &str) -> bool {
    const FULL: &[&str] = &["mots", "passe", "passwords", "identifiants", "logins"];
    matches!(word, "mdp" | "pwd" | "pass" | "login")
        || (word.len() >= 3 && FULL.iter().any(|f| f.starts_with(word)))
}

fn category_text(c: &Category) -> String {
    fold(&format!("{} {}", c.title, c.keywords.join(" ")))
}

/// Pertinence d'un réglage (0 : pas trouvé). Titre > mots clés > texte ;
/// le nom de sa catégorie complète une recherche (« mot de passe
/// principal ») mais ne suffit pas seul : « mot » montre la catégorie,
/// pas chacun de ses réglages.
fn score(e: &Entry, terms: &[Term]) -> u32 {
    let title = fold(e.title);
    let keys = fold(&e.keywords.join(" "));
    let desc = fold(e.desc);
    let cat = index::category(e.category).map(category_text).unwrap_or_default();
    let mut total = 0;
    let mut own = false;
    for t in terms {
        let points = if t.hits(&title) {
            4
        } else if t.hits(&keys) {
            3
        } else if t.hits(&desc) {
            2
        } else if t.hits(&cat) {
            1
        } else {
            return 0;
        };
        own |= points > 1;
        total += points;
    }
    if own {
        total
    } else {
        0
    }
}

fn login_hit(l: &Login) -> LoginHit {
    let site = l.domain.trim().to_owned();
    let title = site.strip_prefix("www.").unwrap_or(&site).to_owned();
    LoginHit { id: l.id, title, site, username: l.username.clone() }
}

/// Identifiants dont le site ou le nom d'utilisateur contient chaque mot
/// (hors mots « mot de passe ») ; tous si la recherche ne vise que les
/// mots de passe. Triés par site.
fn match_logins(terms: &[Term], intent: bool, logins: &[Login]) -> Vec<LoginHit> {
    let filters: Vec<&str> =
        terms.iter().map(|t| t.word.as_str()).filter(|w| !(intent && password_intent(w))).collect();
    if filters.is_empty() && !intent {
        return Vec::new();
    }
    if filters.iter().any(|w| w.chars().count() < 2) {
        return Vec::new();
    }
    let mut out: Vec<LoginHit> = logins
        .iter()
        .filter(|l| {
            let hay = format!("{} {}", fold(&l.domain), fold(&l.username));
            filters.iter().all(|w| hay.contains(w))
        })
        .map(login_hit)
        .collect();
    out.sort_by(|a, b| a.title.cmp(&b.title).then_with(|| a.username.cmp(&b.username)));
    out
}

/// Cherche `query` dans les réglages de la coquille `platform`
/// (`index::WINDOWS` ou `index::ANDROID`) et, si le coffre est ouvert
/// (`logins` présent), dans ses identifiants.
pub fn search(query: &str, platform: u8, logins: Option<&[Login]>) -> Results {
    let terms = terms(query);
    if terms.is_empty() {
        return Results::default();
    }
    let mut scored: Vec<(u32, usize, &Entry)> = index::entries_for(platform)
        .enumerate()
        .filter_map(|(i, e)| Some((score(e, &terms), i, e)).filter(|(s, _, _)| *s > 0))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let settings: Vec<Hit> = scored
        .iter()
        .map(|(_, _, e)| Hit {
            id: e.id,
            category: e.category,
            title: e.title,
            category_title: index::category(e.category).map_or("", |c| c.title),
        })
        .collect();
    let categories = CATEGORIES
        .iter()
        .filter(|c| {
            settings.iter().any(|h| h.category == c.id) || {
                let text = category_text(c);
                terms.iter().all(|t| t.hits(&text))
            }
        })
        .map(|c| c.id)
        .collect();

    let intent = terms.iter().any(|t| password_intent(&t.word));
    let (passwords, more_passwords, locked) = match logins {
        Some(list) => {
            let mut found = match_logins(&terms, intent, list);
            let more = found.len().saturating_sub(MAX_LOGINS);
            found.truncate(MAX_LOGINS);
            (found, more, false)
        }
        None => (Vec::new(), 0, intent || (settings.is_empty() && fold(query).len() >= 3)),
    };
    Results { categories, settings, passwords, more_passwords, locked }
}

/// [`search`] en JSON ; `logins_json` : `[{id, domain, username}]` (coffre
/// ouvert) ou `None` (verrouillé). JSON illisible = aucun identifiant.
pub fn search_json(query: &str, platform: u8, logins_json: Option<&str>) -> String {
    let logins: Option<Vec<Login>> = logins_json.map(|j| serde_json::from_str(j).unwrap_or_default());
    serde_json::to_string(&search(query, platform, logins.as_deref())).unwrap_or_else(|_| "{}".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reglages::index::{ANDROID, WINDOWS};

    fn ids(r: &Results) -> Vec<&'static str> {
        r.settings.iter().map(|h| h.id).collect()
    }

    fn logins() -> Vec<Login> {
        vec![
            Login { id: 1, domain: "github.com".into(), username: "ada@exemple.fr".into() },
            Login { id: 2, domain: "www.impots.gouv.fr".into(), username: "1234567".into() },
            Login { id: 3, domain: "motdepasse.example".into(), username: "".into() },
            Login { id: 4, domain: "gitlab.com".into(), username: "ada".into() },
        ]
    }

    #[test]
    fn empty_query_finds_nothing() {
        assert_eq!(search("", ANDROID, None), Results::default());
        assert_eq!(search("  ’ - ", WINDOWS, Some(&logins())), Results::default());
    }

    #[test]
    fn accents_and_case_are_ignored() {
        let a = search("ECONOMIE", ANDROID, None);
        let b = search("économie", ANDROID, None);
        assert_eq!(a, b);
        assert_eq!(ids(&a).first(), Some(&"navigation.economie"));
        assert_eq!(search("Maree", WINDOWS, None).settings[0].id, "apparence.splash");
        assert_eq!(search("marée", WINDOWS, None).settings[0].id, "apparence.splash");
    }

    #[test]
    fn synonyms() {
        let mdp = search("mdp", ANDROID, None);
        assert!(ids(&mdp).contains(&"coffre.principal") && ids(&mdp).contains(&"coffre.liste"), "{mdp:?}");
        assert!(mdp.categories.contains(&"coffre"));
        let pub_ = search("pub", WINDOWS, None);
        assert_eq!(pub_.settings[0].id, "confidentialite.nyxguard", "{pub_:?}");
        let sombre = search("sombre", ANDROID, None);
        assert!(ids(&sombre).contains(&"apparence.sombre"));
        assert!(sombre.categories.contains(&"apparence"));
        assert!(ids(&search("dark", WINDOWS, None)).contains(&"apparence.sombre"));
        assert!(ids(&search("splash", ANDROID, None)).contains(&"apparence.splash"));
    }

    #[test]
    fn category_name_alone_lists_no_setting() {
        // « mot » : catégorie du coffre, et ses réglages qui parlent de mots de passe.
        let r = search("mot", WINDOWS, None);
        assert!(r.categories.contains(&"coffre"));
        assert!(ids(&r).contains(&"coffre.principal") && !ids(&r).contains(&"coffre.adresses"), "{r:?}");
        // Catégorie + réglage : « confidentialité pays ».
        assert_eq!(search("confidentialité pays", WINDOWS, None).settings[0].id, "confidentialite.pays");
    }

    #[test]
    fn every_word_must_match() {
        let r = search("page accueil", WINDOWS, None);
        assert_eq!(r.settings[0].id, "navigation.accueil");
        assert!(search("accueil zzz", WINDOWS, None).settings.is_empty());
        // Mots vides ignorés.
        assert_eq!(search("la page d'accueil", WINDOWS, None).settings[0].id, "navigation.accueil");
    }

    #[test]
    fn platform_filters_entries() {
        assert!(ids(&search("wuos", ANDROID, None)).contains(&"apparence.wuos"));
        assert!(!ids(&search("wuos", WINDOWS, None)).contains(&"apparence.wuos"));
        assert!(ids(&search("privée", WINDOWS, None)).contains(&"confidentialite.prive"));
        assert!(!ids(&search("incognito", ANDROID, None)).contains(&"confidentialite.prive"));
    }

    #[test]
    fn category_title_matches_category() {
        let r = search("téléchargements", ANDROID, None);
        assert_eq!(r.categories, vec!["telechargements"]);
        let maj = search("mises à jour", WINDOWS, None);
        assert_eq!(maj.categories.first(), Some(&"maj"));
    }

    #[test]
    fn mot_lists_passwords_when_vault_is_open() {
        let list = logins();
        let r = search("mot", ANDROID, Some(&list));
        assert!(r.categories.contains(&"coffre"));
        assert_eq!(r.passwords.len(), 4, "« mot » : tous les identifiants");
        assert_eq!(r.passwords[0].title, "github.com");
        assert!(!r.locked);
        // Titre sans « www. », site complet.
        let impots = r.passwords.iter().find(|p| p.id == 2).expect("impots");
        assert_eq!((impots.title.as_str(), impots.site.as_str()), ("impots.gouv.fr", "www.impots.gouv.fr"));
        // « mot de passe github » : filtre sur le site.
        let gh = search("mot de passe github", ANDROID, Some(&list));
        assert_eq!(gh.passwords.iter().map(|p| p.id).collect::<Vec<_>>(), vec![1]);
    }

    #[test]
    fn passwords_by_site_or_username_never_by_secret() {
        let list = logins();
        let ada = search("ada", WINDOWS, Some(&list));
        assert_eq!(ada.passwords.iter().map(|p| p.id).collect::<Vec<_>>(), vec![1, 4]);
        let gouv = search("Impôts", WINDOWS, Some(&list));
        assert_eq!(gouv.passwords.iter().map(|p| p.id).collect::<Vec<_>>(), vec![2]);
        // Aucun champ « mot de passe » dans le résultat sérialisé.
        let json = search_json("ada", WINDOWS, Some(r#"[{"id":1,"domain":"github.com","username":"ada","password":"secret"}]"#));
        assert!(json.contains("\"username\":\"ada\"") && !json.contains("secret"), "{json}");
        // Une seule lettre : pas de liste d'identifiants.
        assert!(search("a", WINDOWS, Some(&list)).passwords.is_empty());
    }

    #[test]
    fn locked_vault_asks_to_unlock() {
        let r = search("mot", ANDROID, None);
        assert!(r.locked && r.passwords.is_empty());
        assert!(search("mdp", WINDOWS, None).locked);
        // Recherche d'un réglage : pas d'invitation.
        assert!(!search("sombre", WINDOWS, None).locked);
        // Rien trouvé du tout : peut-être un site, invitation.
        assert!(search("github", WINDOWS, None).locked);
        assert!(!search("github", WINDOWS, Some(&logins())).locked);
    }

    #[test]
    fn many_passwords_are_capped() {
        let many: Vec<Login> =
            (0..20).map(|i| Login { id: i, domain: format!("site{i:02}.fr"), username: String::new() }).collect();
        let r = search("mdp", ANDROID, Some(&many));
        assert_eq!((r.passwords.len(), r.more_passwords), (MAX_LOGINS, 20 - MAX_LOGINS));
    }

    #[test]
    fn json_shape() {
        let json = search_json("mdp", ANDROID, Some("[]"));
        let v: serde_json::Value = serde_json::from_str(&json).expect("json");
        assert!(v["categories"].is_array() && v["settings"][0]["categoryTitle"].is_string(), "{json}");
        assert_eq!(v["locked"], false);
        assert_eq!(v["morePasswords"], 0);
        assert!(search_json("mdp", ANDROID, Some("pas du json")).contains("\"passwords\":[]"));
        assert!(search_json("mdp", ANDROID, None).contains("\"locked\":true"));
    }
}
