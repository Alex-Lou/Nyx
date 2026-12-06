//! DNS chiffré et nom de site caché, comme Chrome — pur, testé sur l'hôte.
//!
//! Chrome ouvre des sites que le moteur de Nyx n'atteignait pas : certains
//! fournisseurs lisent le nom du site demandé (requête DNS en clair, ou nom
//! visible au début de la connexion chiffrée, « SNI ») et coupent la
//! connexion. Chrome y échappe par défaut ; WebView2, non. Nyx fait pareil :
//! • DNS chiffré (DNS-over-HTTPS) : préférences `dns_over_https` du fichier
//!   `Local State` du dossier WebView2, écrites AVANT que le moteur démarre ;
//!   serveurs Cloudflare puis Quad9 (sans journal des requêtes) ;
//! • nom du site caché dans la connexion (Encrypted Client Hello) et
//!   enregistrements DNS HTTPS : arguments du runtime ([`FEATURES`]).
//! Rien d'autre n'est modifié dans `Local State`.

use serde_json::{json, Map, Value};

/// Serveurs DNS chiffrés (séparés par une espace, essayés dans l'ordre).
pub const TEMPLATES: &str = "https://chrome.cloudflare-dns.com/dns-query https://dns.quad9.net/dns-query";

#[cfg_attr(not(test), allow(dead_code))]
/// Fonctions du moteur à activer (ajoutées à `--enable-features`).
pub const FEATURES: &str = "EncryptedClientHello,UseDnsHttpsSvcb,UseDnsHttpsSvcbAlpn";

/// `Local State` mis à jour : DNS chiffré imposé (`secure`). Contenu
/// illisible ou absent : nouveau document avec ces seules préférences.
pub fn merged_local_state(existing: Option<&str>) -> String {
    let mut root = existing
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| Value::Object(Map::new()));
    if let Some(obj) = root.as_object_mut() {
        obj.insert("dns_over_https".into(), json!({ "mode": "secure", "templates": TEMPLATES }));
    }
    root.to_string()
}

/// Déjà en place ? (évite de réécrire le fichier à chaque lancement)
pub fn already_set(existing: Option<&str>) -> bool {
    existing
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .and_then(|v| v.get("dns_over_https").cloned())
        .is_some_and(|d| d.get("mode") == Some(&json!("secure")) && d.get("templates") == Some(&json!(TEMPLATES)))
}

#[cfg_attr(not(windows), allow(dead_code))]
/// Écrit les préférences dans `<dossier WebView2>/EBWebView/Local State`.
pub fn apply(webview_data: &std::path::Path) {
    let dir = webview_data.join("EBWebView");
    let path = dir.join("Local State");
    let existing = std::fs::read_to_string(&path).ok();
    if already_set(existing.as_deref()) {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    let tmp = dir.join("Local State.nyx-tmp");
    if std::fs::write(&tmp, merged_local_state(existing.as_deref())).is_ok() && std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garde_le_reste_et_impose_le_dns_chiffre() {
        let before = r#"{"browser":{"enabled_labs_experiments":[]},"dns_over_https":{"mode":"off"}}"#;
        let after: Value = serde_json::from_str(&merged_local_state(Some(before))).unwrap();
        assert_eq!(after["browser"]["enabled_labs_experiments"], json!([]));
        assert_eq!(after["dns_over_https"]["mode"], "secure");
        assert_eq!(after["dns_over_https"]["templates"], TEMPLATES);
        assert!(already_set(Some(&after.to_string())));
        assert!(!already_set(Some(before)));
    }

    #[test]
    fn arguments_du_moteur_alignes() {
        assert!(crate::media::BROWSER_ARGS.contains(FEATURES));
    }

    #[test]
    fn fichier_absent_ou_abime() {
        for input in [None, Some("pas du json"), Some("[1,2]")] {
            let v: Value = serde_json::from_str(&merged_local_state(input)).unwrap();
            assert_eq!(v["dns_over_https"]["mode"], "secure");
        }
    }
}
