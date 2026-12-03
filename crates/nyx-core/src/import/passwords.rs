//! Export CSV du gestionnaire de mots de passe de Chrome ou Brave
//! (`chrome://password-manager/settings`, `brave://password-manager/settings`,
//! ou l'export des applis Android). Colonnes mappées par nom d'en-tête, dans
//! n'importe quel ordre : `name,url,username,password,note` (Chrome et
//! Brave), sans `note` (anciens exports), ou des variantes courantes.
//!
//! Les champs lus sont effacés (au mieux, cf. [`wipe_string`]) dès que les
//! identifiants utiles en ont été extraits.

use super::csv;
use crate::url::{host_of, scheme_of};

/// Identifiant importable. `Debug` ne montre jamais le mot de passe ; il est
/// effacé à la destruction.
#[derive(PartialEq, Eq)]
pub struct Login {
    pub host: String,
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Login")
            .field("host", &self.host)
            .field("username", &self.username)
            .field("password", &"***")
            .finish()
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        wipe_string(&mut self.password);
        wipe_string(&mut self.username);
    }
}

/// Met à zéro le contenu d'une chaîne puis la vide, en code sûr (pas de
/// `zeroize` dans l'arbre) : `black_box` décourage l'élimination de
/// l'écriture. Les copies faites ailleurs (réallocations, JNI, WebView)
/// échappent à ce contrôle : effacement « au mieux ».
pub fn wipe_string(s: &mut String) {
    let mut bytes = std::mem::take(s).into_bytes();
    wipe_bytes(&mut bytes);
}

/// Met des octets à zéro de façon (raisonnablement) non éliminable.
pub fn wipe_bytes(bytes: &mut [u8]) {
    bytes.iter_mut().for_each(|b| *b = 0);
    std::hint::black_box(bytes);
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ParsedLogins {
    pub logins: Vec<Login>,
    /// Lignes inutilisables (hôte web ou mot de passe absent, `android://…`).
    pub skipped: usize,
    /// En-tête reconnu (colonnes adresse ET mot de passe trouvées).
    pub header_ok: bool,
}

/// Noms d'en-tête acceptés, par rôle (casse et espaces ignorés).
const URL_COLUMNS: &[&str] = &["url", "origin", "origin_url", "website", "login_uri"];
const USER_COLUMNS: &[&str] = &["username", "login", "login_username", "user"];
const PASSWORD_COLUMNS: &[&str] = &["password", "login_password"];

/// Parse le CSV. Sans colonnes adresse et mot de passe dans l'en-tête →
/// vide (`header_ok` faux).
pub fn parse(input: &str) -> ParsedLogins {
    let rows = csv::parse(input);
    let mut it = rows.into_iter();
    let Some(header) = it.next() else { return ParsedLogins::default() };
    let col = |names: &[&str]| {
        header.iter().position(|h| names.iter().any(|n| h.trim().eq_ignore_ascii_case(n)))
    };
    let (Some(iu), Some(ip)) = (col(URL_COLUMNS), col(PASSWORD_COLUMNS)) else {
        it.for_each(|mut row| row.iter_mut().for_each(wipe_string));
        return ParsedLogins::default();
    };
    let iname = col(USER_COLUMNS);

    let mut out = ParsedLogins { header_ok: true, ..ParsedLogins::default() };
    for mut row in it {
        let get = |i: usize| row.get(i).map(String::as_str).unwrap_or("");
        let url = get(iu).trim();
        // Seulement http(s) : les entrées `android://…` n'ont pas d'hôte web.
        let web = matches!(scheme_of(url).as_deref(), Some("http" | "https"));
        let host = if web { host_of(url).map(|h| h.into_owned()) } else { None };
        let password = get(ip);
        match host {
            Some(host) if !password.is_empty() => out.logins.push(Login {
                host,
                username: iname.map(get).unwrap_or("").to_string(),
                password: password.to_string(),
            }),
            _ => out.skipped += 1,
        }
        row.iter_mut().for_each(wipe_string);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const HDR: &str = "name,url,username,password,note\n";

    fn login(host: &str, username: &str, password: &str) -> Login {
        Login { host: host.into(), username: username.into(), password: password.into() }
    }

    #[test]
    fn basic_row() {
        let p = parse(&format!("{HDR}gh,https://github.com/login,me,s3cret,\n"));
        assert_eq!(p.skipped, 0);
        assert!(p.header_ok);
        assert_eq!(p.logins, vec![login("github.com", "me", "s3cret")]);
    }
    #[test]
    fn password_with_comma_quote_and_crlf() {
        let p = parse("name,url,username,password,note\r\nx,https://a.com,u,\"p,\"\"w\"\"d\",\r\n");
        assert_eq!(p.logins[0].password, "p,\"w\"d");
    }
    #[test]
    fn columns_reordered_and_bom() {
        let p = parse("\u{feff}username,password,url\nme,pw,https://B.com/x\n");
        assert_eq!(p.logins[0].host, "b.com");
        assert_eq!(p.logins[0].username, "me");
    }
    #[test]
    fn skips_missing_host_or_password() {
        let p = parse(&format!("{HDR}a,,u,pw,\nb,https://b.com,u,,\nc,android://xyz,u,pw,\n"));
        assert!(p.logins.is_empty());
        assert_eq!(p.skipped, 3);
    }
    #[test]
    fn no_username_column() {
        let p = parse("url,password\nhttps://a.com,pw\n");
        assert_eq!(p.logins[0].username, "");
    }
    #[test]
    fn bad_header_or_empty() {
        assert_eq!(parse("foo,bar\n1,2\n"), ParsedLogins::default());
        assert_eq!(parse(""), ParsedLogins::default());
    }
    #[test]
    fn header_aliases_and_spacing() {
        let p = parse(" Login_URI , Login_Username ,Login_Password\nhttps://x.org,bob,pw\n");
        assert!(p.header_ok);
        assert_eq!(p.logins, vec![login("x.org", "bob", "pw")]);
    }
    #[test]
    fn debug_hides_password() {
        let l = login("a.com", "u", "hunter2");
        assert!(!format!("{l:?}").contains("hunter2"));
    }
    #[test]
    fn wipe_clears() {
        let mut s = String::from("secret");
        wipe_string(&mut s);
        assert!(s.is_empty());
        let mut b = *b"abc";
        wipe_bytes(&mut b);
        assert_eq!(b, [0, 0, 0]);
    }
}
