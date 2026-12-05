//! Normalisation du texte cherché : minuscules, sans accents, mots séparés
//! par une seule espace. « Économie d'énergie » → « economie d energie ».
//!
//! Table d'accents écrite à la main (latin, français d'abord) : aucune
//! dépendance Unicode lourde pour une recherche de quelques dizaines
//! d'entrées.

/// Lettre de base d'une lettre accentuée (déjà en minuscule), ou `None`.
fn base(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' | 'ā' => "a",
        'ç' | 'ć' | 'č' => "c",
        'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' => "e",
        'î' | 'ï' | 'í' | 'ì' | 'ī' => "i",
        'ô' | 'ö' | 'ó' | 'ò' | 'õ' | 'ø' | 'ō' => "o",
        'ù' | 'û' | 'ü' | 'ú' | 'ū' => "u",
        'ÿ' | 'ý' => "y",
        'ñ' | 'ń' => "n",
        'œ' => "oe",
        'æ' => "ae",
        'ß' => "ss",
        'ś' | 'š' => "s",
        'ź' | 'ż' | 'ž' => "z",
        'ł' => "l",
        _ => return None,
    })
}

/// Texte replié : minuscules, sans accents ; tout ce qui n'est ni lettre
/// ni chiffre devient une espace (apostrophes, tirets, points…), espaces
/// fusionnées, aucune en tête ni en fin.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = true;
    for c in text.chars().flat_map(char::to_lowercase) {
        if let Some(b) = base(c) {
            out.push_str(b);
            space = false;
        } else if c.is_alphanumeric() {
            out.push(c);
            space = false;
        } else if !space {
            out.push(' ');
            space = true;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Mots du texte replié.
pub fn words(text: &str) -> Vec<String> {
    fold(text).split(' ').filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// `needle` (déjà replié) commence-t-il un mot de `hay` (déjà replié) ?
/// Accepte une expression de plusieurs mots (« mot de passe »).
pub fn starts_word(hay: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut from = 0;
    while let Some(at) = hay[from..].find(needle) {
        let i = from + at;
        if i == 0 || hay.as_bytes()[i - 1] == b' ' {
            return true;
        }
        from = i + needle.len().max(1);
        if from >= hay.len() {
            break;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_accents_case_and_punctuation() {
        assert_eq!(fold("Économie d’énergie"), "economie d energie");
        assert_eq!(fold("  MOTS  de   Passe !"), "mots de passe");
        assert_eq!(fold("Marée"), "maree");
        assert_eq!(fold("Cœur — À propos"), "coeur a propos");
        assert_eq!(fold("NyxGuard: 1 234"), "nyxguard 1 234");
        assert_eq!(fold(""), "");
        assert_eq!(fold("ÇA"), "ca");
    }

    #[test]
    fn word_prefixes() {
        let hay = fold("Mot de passe principal");
        assert!(starts_word(&hay, "mot"));
        assert!(starts_word(&hay, "princ"));
        assert!(starts_word(&hay, "mot de passe"));
        assert!(!starts_word(&hay, "asse"), "milieu d'un mot");
        assert!(!starts_word(&hay, ""));
        assert!(starts_word("aa ab", "ab"));
        assert_eq!(words("Pays bloqués (.ru)"), vec!["pays", "bloques", "ru"]);
    }
}
