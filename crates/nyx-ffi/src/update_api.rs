//! Mises à jour intégrées (Android) — helpers purs, testés sur l'hôte.
//! Toute décision de confiance vient de `nyx_update` (manifeste signé
//! Ed25519, anti-retour arrière, SHA-256) ; Kotlin ne fait que télécharger
//! et appeler ceci (`jni_exports::update`, objet `io.nyx.browser.NyxUpdate`).

use nyx_update::{Asset, PublicKey};
use serde_json::json;

/// Clé compilée ? Sinon les mises à jour sont désactivées : aucun appel
/// réseau côté Kotlin.
pub fn enabled() -> bool {
    nyx_update::enabled()
}

/// Vérifie `latest.json` + signature avec la clé compilée.
/// `{"ok":true,"newer":bool,"manifest":{…}}` ou `{"ok":false,"error":"…"}`.
pub fn verify_json(manifest: &[u8], sig: &str, current: &str) -> String {
    verify_json_with(nyx_update::embedded_key().as_ref(), manifest, sig, current)
}

/// [`verify_json`] avec une clé explicite (tests).
pub fn verify_json_with(key: Option<&PublicKey>, manifest: &[u8], sig: &str, current: &str) -> String {
    let Some(key) = key else {
        return error("mises à jour intégrées désactivées dans cette version");
    };
    match nyx_update::verify(manifest, sig, key) {
        Ok(m) => json!({ "ok": true, "newer": nyx_update::is_newer(current, &m), "manifest": m }).to_string(),
        Err(e) => error(&e.to_string()),
    }
}

/// Manifeste refusé avant toute copie (trop gros).
pub fn too_large() -> String {
    error(&nyx_update::Error::TooLarge.to_string())
}

fn error(message: &str) -> String {
    json!({ "ok": false, "error": message }).to_string()
}

/// Le fichier `path` a-t-il exactement la taille et l'empreinte annoncées
/// par le manifeste vérifié ? (lecture en flux)
pub fn verify_file(path: &str, sha256: &str, size: i64) -> bool {
    let Ok(size) = u64::try_from(size) else { return false };
    if path.is_empty() || size == 0 || size > nyx_update::MAX_ASSET_BYTES || sha256.len() != 64 {
        return false;
    }
    let asset = Asset { url: String::new(), sha256: sha256.to_string(), size };
    nyx_update::verify_file(std::path::Path::new(path), &asset).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Vecteur OpenSSL de nyx-update (même commande que la CI).
    const MANIFEST: &[u8] = include_bytes!("../../nyx-update/src/testdata/openssl-latest.json");
    const SIG: &str = include_str!("../../nyx-update/src/testdata/openssl-latest.json.sig");
    const PUBKEY: &str = include_str!("../../nyx-update/src/testdata/openssl-pubkey.txt");

    fn parse(s: &str) -> serde_json::Value {
        serde_json::from_str(s).expect("json")
    }

    #[test]
    fn verify_reports_newer_and_errors() {
        let key = PublicKey::from_base64(PUBKEY).expect("clé");
        let ok = parse(&verify_json_with(Some(&key), MANIFEST, SIG, "0.3.2"));
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["newer"], true);
        assert_eq!(ok["manifest"]["version"], "v0.3.3");
        assert_eq!(ok["manifest"]["android"]["size"], 1);
        assert!(ok["manifest"]["android"]["url"].as_str().is_some_and(|u| u.ends_with("/v0.3.3/Nyx.apk")));

        let same = parse(&verify_json_with(Some(&key), MANIFEST, SIG, "0.3.3"));
        assert_eq!((same["ok"].clone(), same["newer"].clone()), (true.into(), false.into()));

        let mut tampered = MANIFEST.to_vec();
        tampered[20] ^= 1;
        let bad = parse(&verify_json_with(Some(&key), &tampered, SIG, "0.3.2"));
        assert_eq!(bad["ok"], false);
        assert!(bad["error"].as_str().is_some_and(|e| e.contains("signature")));

        assert_eq!(parse(&too_large())["ok"], false);
        let off = parse(&verify_json_with(None, MANIFEST, SIG, "0.3.2"));
        assert_eq!(off["ok"], false);
        // Fichier livré vide → désactivé ; une clé valide → activé.
        assert_eq!(enabled(), nyx_update::embedded_key().is_some());
        // Le vecteur de test n'est jamais signé par la clé compilée.
        assert_eq!(parse(&verify_json(MANIFEST, SIG, "0.3.2"))["ok"], false);
    }

    #[test]
    fn file_checks() {
        let dir = std::env::temp_dir().join(format!("nyx-ffi-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("Nyx.apk");
        std::fs::write(&path, b"a").expect("write");
        let p = path.to_string_lossy();
        let sha = "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb";
        assert!(verify_file(&p, sha, 1));
        assert!(!verify_file(&p, sha, 2));
        assert!(!verify_file(&p, sha, -1));
        assert!(!verify_file(&p, sha, 0));
        assert!(!verify_file(&p, &sha.replace('c', "d"), 1));
        assert!(!verify_file(&p, "abc", 1));
        assert!(!verify_file("", sha, 1));
        assert!(!verify_file(&dir.join("absent").to_string_lossy(), sha, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
