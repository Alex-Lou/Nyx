//! URL : résolution de la barre d'adresse, parsing (host/origine) et
//! encodage. Source unique — aucun autre module ne doit re-parser une URL.

mod encode;
mod parse;

pub use encode::{form_decode, form_encode, html_escape};
pub use parse::{
    filename_of, host_matches, host_of, is_http, is_local_host, is_local_ip, is_navigable, is_loopback_host, is_loopback_url,
    is_potentially_trustworthy, origin_of, same_site, scheme_of, site_of,
};

use crate::state::settings::AppSettings;

/// Normalise une entrée barre d'adresse en URL, via le moteur configuré.
pub fn resolve_input(input: &str, prefs: &AppSettings) -> String {
    let s = input.trim();
    if s.is_empty() {
        return String::new();
    }
    for prefix in ["https://", "http://", "file://", "nyx://"] {
        if s.starts_with(prefix) {
            return s.to_string();
        }
    }
    if let Some(colon) = s.find(':') {
        let after = &s[colon + 1..];
        if !after.starts_with(|c: char| c.is_ascii_digit()) && !after.starts_with("//") {
            return prefs.search_engine.search_url(s);
        }
    }
    if !s.contains(' ') && (s.contains('.') || s.starts_with("localhost")) {
        // Réseau local (NAS, appli web du LAN) : http, jamais imposé en https.
        let authority = s.split(['/', '?', '#']).next().unwrap_or(s).to_ascii_lowercase();
        let host = match authority.rsplit_once(':') {
            Some((h, p)) if p.bytes().all(|b| b.is_ascii_digit()) => h.to_owned(),
            _ => authority,
        };
        let scheme = if parse::is_local_host(&host) { "http" } else { "https" };
        return format!("{scheme}://{s}");
    }
    prefs.search_engine.search_url(s)
}

#[cfg(test)]
mod tests {
    use super::resolve_input;
    use crate::state::settings::AppSettings;
    fn p() -> AppSettings { AppSettings::default() }

    #[test] fn passthrough_https()   { assert_eq!(resolve_input("https://x.com", &p()), "https://x.com"); }
    #[test] fn passthrough_nyx()     { assert_eq!(resolve_input("nyx://newtab", &p()), "nyx://newtab"); }
    #[test] fn bare_domain()         { assert_eq!(resolve_input("github.com", &p()), "https://github.com"); }
    #[test] fn localhost()           { assert_eq!(resolve_input("localhost:3000", &p()), "http://localhost:3000"); }
    #[test] fn lan_stays_http() {
        assert_eq!(resolve_input("192.168.1.20:8080", &p()), "http://192.168.1.20:8080");
        assert_eq!(resolve_input("10.0.0.2/admin", &p()), "http://10.0.0.2/admin");
        assert_eq!(resolve_input("nas.local", &p()), "http://nas.local");
        assert_eq!(resolve_input("93.184.216.34", &p()), "https://93.184.216.34");
        assert_eq!(resolve_input("example.com:8443", &p()), "https://example.com:8443");
    }
    #[test] fn query_to_engine()     { assert!(resolve_input("rust async", &p()).contains("duckduckgo.com")); }
    #[test] fn empty()               { assert_eq!(resolve_input("  ", &p()), ""); }
    #[test] fn javascript_neutered() { assert!(resolve_input("javascript:x", &p()).contains("duckduckgo.com")); }
    #[test] fn data_neutered()       { assert!(resolve_input("data:text/html,x", &p()).contains("duckduckgo.com")); }

    #[test]
    fn stress_fuzz_inputs() {
        let prefs = p();
        let fragments = [
            "", " ", "a", "google.com", "rust async", "http://x", "https://y.z",
            "javascript:alert(1)", "data:text/html,x", "vbscript:x", "file:///etc",
            "nyx://settings", "localhost:8080", "192.168.0.1:3000", "日本:9000",
            "a b c d", "::", "ftp://h", "mailto:a@b.c", "a.b.c.d.e.f.g",
        ];
        for i in 0..10_000 {
            let s = fragments[i % fragments.len()];
            let out = resolve_input(s, &prefs);
            assert!(!out.starts_with("javascript:"));
            assert!(!out.starts_with("data:"));
            assert!(!out.starts_with("vbscript:"));
        }
    }
}
