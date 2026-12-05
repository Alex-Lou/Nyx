//! Exports CSV de mots de passe des autres navigateurs et gestionnaires.
//! Le format est reconnu à l'en-tête (casse, espaces, ponctuation et ordre
//! des colonnes ignorés), puis les colonnes sont mappées par rôle :
//!
//! | Format | En-tête typique |
//! |---|---|
//! | Chrome, Brave, Edge, Opera, Vivaldi | `name,url,username,password,note` |
//! | Firefox (`about:logins`) | `url,username,password,httpRealm,formActionOrigin,guid,timeCreated,…` |
//! | Safari, Mots de passe iCloud | `Title,URL,Username,Password,Notes,OTPAuth` |
//! | Bitwarden (non chiffré) | `folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp` |
//! | 1Password | `Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes` |
//! | KeePass 2 | `Account,Login Name,Password,Web Site,Comments` |
//! | KeePassXC | `Group,Title,Username,Password,URL,Notes,TOTP,Icon,Last Modified,Created` |
//!
//! Tout autre fichier ayant une colonne adresse ET une colonne mot de passe
//! (noms anglais ou traduits : « Mot de passe », « Identifiant », « Site
//! web », `Passwort`, `Contraseña`…) est lu comme « CSV générique ». Le
//! séparateur peut être `,`, `;` ou une tabulation (cf. `csv::sniff_delimiter`).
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

/// Format d'export reconnu à l'en-tête.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsvFormat {
    /// Chrome, Brave, Edge, Opera (GX), Vivaldi, Chromium.
    Chromium,
    Firefox,
    /// Safari (macOS, iOS) et l'appli Mots de passe iCloud.
    Safari,
    Bitwarden,
    OnePassword,
    KeePass,
    KeePassXc,
    /// Colonnes adresse + mot de passe reconnues, sans signature connue.
    Generic,
}

impl CsvFormat {
    /// Identifiant stable (JSON, Kotlin).
    pub fn id(self) -> &'static str {
        match self {
            Self::Chromium => "chromium",
            Self::Firefox => "firefox",
            Self::Safari => "safari",
            Self::Bitwarden => "bitwarden",
            Self::OnePassword => "1password",
            Self::KeePass => "keepass",
            Self::KeePassXc => "keepassxc",
            Self::Generic => "generic",
        }
    }

    /// Libellé affiché (« Format reconnu : … »).
    pub fn label(self) -> &'static str {
        match self {
            Self::Chromium => "Chrome, Brave, Edge, Opera ou Vivaldi",
            Self::Firefox => "Firefox",
            Self::Safari => "Safari / Mots de passe iCloud",
            Self::Bitwarden => "Bitwarden",
            Self::OnePassword => "1Password",
            Self::KeePass => "KeePass",
            Self::KeePassXc => "KeePassXC",
            Self::Generic => "CSV générique",
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ParsedLogins {
    pub logins: Vec<Login>,
    /// Lignes inutilisables (hôte web ou mot de passe absent, `android://…`,
    /// note sécurisée ou carte d'un gestionnaire).
    pub skipped: usize,
    /// En-tête reconnu (colonnes adresse ET mot de passe trouvées).
    pub header_ok: bool,
    /// Format reconnu (`None` si l'en-tête ne l'est pas).
    pub format: Option<CsvFormat>,
}

/// Noms d'en-tête acceptés, par rôle et par priorité, déjà normalisés
/// ([`norm`] : minuscules, lettres et chiffres seulement). Les noms
/// traduits couvrent le français, l'allemand, l'espagnol, l'italien, le
/// portugais et le néerlandais.
const URL_COLUMNS: &[&str] = &[
    "url", "loginuri", "loginurl", "origin", "originurl", "website", "uri", "hostname", "adresse", "adresseweb",
    "siteweb", "site", "urldusite", "adresseurl", "webseite", "webadresse", "sitioweb", "direccion", "dirección",
    "indirizzo", "sitoweb", "endereço", "endereco", "websiteadres",
];
const USER_COLUMNS: &[&str] = &[
    "username", "loginusername", "loginname", "login", "user", "identifiant", "nomdutilisateur", "utilisateur",
    "benutzername", "benutzer", "nombredeusuario", "usuario", "nomeutente", "utente", "nomedeusuário",
    "nomedeusuario", "gebruikersnaam", "email", "courriel",
];
const PASSWORD_COLUMNS: &[&str] = &[
    "password", "loginpassword", "motdepasse", "mdp", "passwort", "kennwort", "contraseña", "contrasena",
    "clave", "senha", "wachtwoord", "pass",
];
/// Bitwarden : type d'élément (`login`, `note`, `card`, `identity`).
const TYPE_COLUMNS: &[&str] = &["type"];

/// Nom d'en-tête normalisé : BOM, casse, espaces et ponctuation ignorés
/// (« Login Name » → `loginname`, « Nom d'utilisateur » → `nomdutilisateur`).
fn norm(h: &str) -> String {
    h.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Format d'un en-tête déjà normalisé (signatures, de la plus précise à la
/// plus vague). `None` si l'en-tête n'a pas les colonnes requises.
fn detect(h: &[String]) -> Option<CsvFormat> {
    let has = |n: &str| h.iter().any(|x| x == n);
    let any = |names: &[&str]| names.iter().any(|n| has(n));
    if !any(URL_COLUMNS) || !any(PASSWORD_COLUMNS) {
        return None;
    }
    Some(if has("loginuri") || (has("loginpassword") && has("type")) {
        CsvFormat::Bitwarden
    } else if has("httprealm") || has("formactionorigin") || has("timepasswordchanged") {
        CsvFormat::Firefox
    } else if has("otpauth") && (has("archived") || has("tags") || has("favorite")) {
        CsvFormat::OnePassword
    } else if has("otpauth") {
        CsvFormat::Safari
    } else if has("loginname") && has("website") {
        CsvFormat::KeePass
    } else if has("group") && has("title") && (has("lastmodified") || has("totp")) {
        CsvFormat::KeePassXc
    } else if has("name") && has("url") && has("username") && has("password") {
        CsvFormat::Chromium
    } else {
        CsvFormat::Generic
    })
}

/// Hôte web d'une case adresse. Plusieurs adresses (Bitwarden, 1Password :
/// séparées par virgule, espace ou retour à la ligne) → la première web.
/// Sans schéma (`example.com/login`, fréquent dans KeePass) → https.
/// `android://…`, `androidapp://…`, `chrome://…` : aucun hôte web.
fn web_host(cell: &str) -> Option<String> {
    cell.split([',', ' ', '\n', '\r', '\t']).filter(|s| !s.is_empty()).find_map(|u| {
        let owned;
        let u = if u.contains("://") {
            u
        } else {
            owned = format!("https://{u}");
            &owned
        };
        if !matches!(scheme_of(u).as_deref(), Some("http" | "https")) {
            return None;
        }
        let host = host_of(u)?.into_owned();
        // Une case « adresse » sans point (« Banque », « néant ») n'est pas un hôte.
        // IPv6 : `::1` ou `[::1]` selon la normalisation.
        (host.contains('.') || host.contains(':') || host == "localhost").then_some(host)
    })
}

/// Parse le CSV. Sans colonnes adresse et mot de passe dans l'en-tête →
/// vide (`header_ok` faux, `format` absent).
pub fn parse(input: &str) -> ParsedLogins {
    let rows = csv::parse_with(input, csv::sniff_delimiter(input));
    let mut it = rows.into_iter();
    let Some(header) = it.next() else { return ParsedLogins::default() };
    let header: Vec<String> = header.iter().map(|h| norm(h)).collect();
    let col = |names: &[&str]| names.iter().find_map(|n| header.iter().position(|h| h == n));
    let (Some(format), Some(iu), Some(ip)) = (detect(&header), col(URL_COLUMNS), col(PASSWORD_COLUMNS)) else {
        it.for_each(|mut row| row.iter_mut().for_each(wipe_string));
        return ParsedLogins::default();
    };
    let iname = col(USER_COLUMNS);
    let itype = if format == CsvFormat::Bitwarden { col(TYPE_COLUMNS) } else { None };

    let mut out = ParsedLogins { header_ok: true, format: Some(format), ..ParsedLogins::default() };
    for mut row in it {
        let get = |i: usize| row.get(i).map(String::as_str).unwrap_or("");
        // Bitwarden : notes sécurisées, cartes, identités → ignorées.
        let login_item = itype.is_none_or(|i| matches!(get(i).trim(), "" | "login" | "1"));
        let host = if login_item { web_host(get(iu).trim()) } else { None };
        let password = get(ip);
        match host {
            Some(host) if !password.is_empty() => out.logins.push(Login {
                host,
                username: iname.map(get).unwrap_or("").trim().to_string(),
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

    fn triples(p: &ParsedLogins) -> Vec<(&str, &str, &str)> {
        p.logins.iter().map(|l| (l.host.as_str(), l.username.as_str(), l.password.as_str())).collect()
    }

    #[test]
    fn basic_row() {
        let p = parse(&format!("{HDR}gh,https://github.com/login,me,s3cret,\n"));
        assert_eq!(p.skipped, 0);
        assert!(p.header_ok);
        assert_eq!(p.format, Some(CsvFormat::Chromium));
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
        assert_eq!(p.format, Some(CsvFormat::Generic));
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
        assert_eq!(parse("title,link\nx,https://a\n"), ParsedLogins::default());
        assert_eq!(parse(""), ParsedLogins::default());
        assert_eq!(parse("\u{feff}"), ParsedLogins::default());
        // Adresse sans colonne mot de passe (export de favoris) : refusé.
        assert_eq!(parse("url,title\nhttps://a.com,A\n"), ParsedLogins::default());
    }
    #[test]
    fn header_aliases_and_spacing() {
        let p = parse(" Login_URI , Login_Username ,Login_Password\nhttps://x.org,bob,pw\n");
        assert!(p.header_ok);
        assert_eq!(p.logins, vec![login("x.org", "bob", "pw")]);
    }

    // ── Exports réels, un par navigateur / gestionnaire ───────────────────

    #[test]
    fn chrome_brave_edge_opera_vivaldi() {
        // Même format pour toute la famille Chromium (Edge et Opera ajoutent
        // parfois la colonne `note`, Opera l'omet sur les anciennes versions).
        for csv in [
            "name,url,username,password,note\r\nexample.com,https://example.com/login,alice,\"pa,ss\",\"ligne 1\r\nligne 2\"\r\n",
            "name,url,username,password\nexample.com,https://example.com/login,alice,\"pa,ss\"\n",
            "\u{feff}name,url,username,password,note\nexample.com,https://example.com/login,alice,\"pa,ss\",\n",
        ] {
            let p = parse(csv);
            assert_eq!(p.format, Some(CsvFormat::Chromium), "{csv}");
            assert_eq!(triples(&p), vec![("example.com", "alice", "pa,ss")]);
        }
    }
    #[test]
    fn firefox_export() {
        let csv = "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\",\"timeCreated\",\"timeLastUsed\",\"timePasswordChanged\"\r\n\
            \"https://accounts.firefox.com\",\"alice@example.org\",\"f\"\"x\",\"\",\"https://accounts.firefox.com\",\"{0b2c1a2e-7d1e-4b8e-9d3f-1f2a3b4c5d6e}\",\"1700000000000\",\"1700000000000\",\"1700000000000\"\r\n\
            \"https://intranet.example\",\"bob\",\"basic\",\"Zone protégée\",\"\",\"{x}\",\"1\",\"1\",\"1\"\r\n\
            \"chrome://FirefoxAccounts\",\"\",\"jeton\",\"Firefox Accounts credentials\",\"\",\"{y}\",\"1\",\"1\",\"1\"\r\n";
        let p = parse(csv);
        assert_eq!(p.format, Some(CsvFormat::Firefox));
        assert_eq!(triples(&p), vec![("accounts.firefox.com", "alice@example.org", "f\"x"), ("intranet.example", "bob", "basic")]);
        assert_eq!(p.skipped, 1, "chrome:// ignoré");
    }
    #[test]
    fn safari_icloud_export() {
        let csv = "Title,URL,Username,Password,Notes,OTPAuth\n\
            example.com (alice),https://example.com/,alice,s3cret,\"Code de secours :\n1234\",otpauth://totp/x?secret=ABC\n\
            Wi-Fi,,,wifi-pw,,\n";
        let p = parse(csv);
        assert_eq!(p.format, Some(CsvFormat::Safari));
        assert_eq!(triples(&p), vec![("example.com", "alice", "s3cret")]);
        assert_eq!(p.skipped, 1);
    }
    #[test]
    fn bitwarden_export() {
        let csv = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
            Perso,1,login,GitHub,,,0,\"https://github.com/login,androidapp://com.github.android\",alice,gh-pw,\n\
            ,,login,Multi,,,0,\"androidapp://com.x,https://www.multi.example/\",bob,m-pw,\n\
            ,,note,Note secrète,\"https://pas.un.login\",,0,https://pas.un.login,,note-pw,\n\
            ,,card,Carte,,,0,,,,\n";
        let p = parse(csv);
        assert_eq!(p.format, Some(CsvFormat::Bitwarden));
        assert_eq!(triples(&p), vec![("github.com", "alice", "gh-pw"), ("www.multi.example", "bob", "m-pw")]);
        assert_eq!(p.skipped, 2, "note et carte ignorées");
    }
    #[test]
    fn onepassword_export() {
        let csv = "Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\n\
            Banque,https://banque.example/connexion,12345678,\"b@nk;pw\",,false,false,finances,\n\
            Carte bleue,,,,,false,false,,\"Numéro au dos\"\n";
        let p = parse(csv);
        assert_eq!(p.format, Some(CsvFormat::OnePassword));
        assert_eq!(triples(&p), vec![("banque.example", "12345678", "b@nk;pw")]);
        assert_eq!(p.skipped, 1);
    }
    #[test]
    fn keepass_export() {
        let csv = "\"Account\",\"Login Name\",\"Password\",\"Web Site\",\"Comments\"\r\n\
            \"Messagerie\",\"alice\",\"kp-pw\",\"mail.example.org\",\"\"\r\n\
            \"Routeur\",\"admin\",\"admin-pw\",\"\",\"192.168.1.1\"\r\n";
        let p = parse(csv);
        assert_eq!(p.format, Some(CsvFormat::KeePass));
        assert_eq!(triples(&p), vec![("mail.example.org", "alice", "kp-pw")], "adresse sans schéma → https");
        assert_eq!(p.skipped, 1);
    }
    #[test]
    fn keepassxc_export() {
        let csv = "\"Group\",\"Title\",\"Username\",\"Password\",\"URL\",\"Notes\",\"TOTP\",\"Icon\",\"Last Modified\",\"Created\"\n\
            \"Racine/Web\",\"Forum\",\"carol\",\"xc-pw\",\"https://forum.example.net/login\",\"\",\"\",\"0\",\"2024-05-01T10:00:00Z\",\"2024-05-01T10:00:00Z\"\n";
        let p = parse(csv);
        assert_eq!(p.format, Some(CsvFormat::KeePassXc));
        assert_eq!(triples(&p), vec![("forum.example.net", "carol", "xc-pw")]);
    }
    #[test]
    fn localized_headers_and_semicolons() {
        let p = parse("\u{feff}Nom;Site web;Nom d'utilisateur;Mot de passe\r\nBanque;https://banque.example;alice;\"a;b\"\r\n");
        assert_eq!(p.format, Some(CsvFormat::Generic));
        assert_eq!(triples(&p), vec![("banque.example", "alice", "a;b")]);
        let p = parse("Webseite\tBenutzername\tPasswort\nhttps://beispiel.de\thans\tgeheim\n");
        assert_eq!(triples(&p), vec![("beispiel.de", "hans", "geheim")]);
        let p = parse("Sitio web,Usuario,Contraseña\nhttps://ejemplo.es,ana,clave\n");
        assert_eq!(triples(&p), vec![("ejemplo.es", "ana", "clave")]);
        let p = parse("Identifiant,URL,Mot de passe\nbob,https://x.fr,pw\n");
        assert_eq!(triples(&p), vec![("x.fr", "bob", "pw")]);
    }
    #[test]
    fn malformed_rows() {
        // Lignes trop courtes, colonnes en trop, guillemet jamais refermé.
        let p = parse("name,url,username,password,note\nshort,https://a.com\nx,https://b.com,u,pw,n,extra,extra\nz,https://c.com,u,\"jamais fermé\nreste\n");
        assert_eq!(triples(&p), vec![("b.com", "u", "pw"), ("c.com", "u", "jamais fermé\nreste\n")]);
        assert_eq!(p.skipped, 1);
        // Adresses farfelues.
        let p = parse("url,password\nBanque,pw\nhttps://,pw\njavascript:alert(1),pw\nhttp://[::1]:8080/,pw\n");
        assert_eq!(p.logins.len(), 1, "{:?}", p.logins);
        assert_eq!(p.skipped, 3);
        // Binaire / texte quelconque.
        assert!(!parse("\u{0}\u{1}\u{2},\u{3}\n\u{4}").header_ok);
        assert!(!parse("<html><body>Not a CSV</body></html>").header_ok);
    }
    #[test]
    fn labels_and_ids() {
        assert_eq!(CsvFormat::OnePassword.id(), "1password");
        assert!(CsvFormat::Chromium.label().contains("Edge"));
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
