use super::*;
use ed25519_dalek::{Signer, SigningKey};

/// Vecteur produit EXACTEMENT comme la CI : `jq -n …` puis
/// `openssl pkeyutl -sign -rawin -inkey key.pem -in latest.json | base64 -w0`
/// (OpenSSL 3.0), clé jetable générée par `openssl genpkey -algorithm
/// ed25519` puis jetée. Garantit la compatibilité OpenSSL ⇄ ed25519-dalek.
const OPENSSL_MANIFEST: &[u8] = include_bytes!("testdata/openssl-latest.json");
const OPENSSL_SIG: &str = include_str!("testdata/openssl-latest.json.sig");
const OPENSSL_PUBKEY: &str = include_str!("testdata/openssl-pubkey.txt");

const SHA_A: &str = "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"; // sha256("a")

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn public(sk: &SigningKey) -> PublicKey {
    PublicKey::from_base64(&STANDARD.encode(sk.verifying_key().as_bytes())).expect("clé")
}

fn sign(sk: &SigningKey, bytes: &[u8]) -> String {
    STANDARD.encode(sk.sign(bytes).to_bytes())
}

fn asset(tag: &str, name: &str) -> Asset {
    Asset { url: format!("{RELEASE_PREFIX}{tag}/{name}"), sha256: SHA_A.into(), size: 1 }
}

fn manifest(tag: &str, code: u32) -> Manifest {
    Manifest {
        schema: 1,
        version: tag.into(),
        version_code: code,
        published_at: "2026-11-30T12:00:00Z".into(),
        notes: "Correctifs".into(),
        android: asset(tag, "Nyx.apk"),
        windows: asset(tag, "Nyx.exe"),
    }
}

/// Manifeste signé (octets, signature, clé publique).
fn signed(m: &Manifest) -> (Vec<u8>, String, PublicKey) {
    let sk = signing_key(7);
    let bytes = serde_json::to_vec_pretty(m).expect("json");
    let sig = sign(&sk, &bytes);
    (bytes, sig, public(&sk))
}

#[test]
fn openssl_vector_verifies() {
    let key = PublicKey::from_base64(OPENSSL_PUBKEY).expect("clé openssl");
    let m = verify(OPENSSL_MANIFEST, OPENSSL_SIG, &key).expect("vecteur OpenSSL");
    assert_eq!(m.version, "v0.3.3");
    assert_eq!(m.version_code, 303);
    assert!(m.notes.contains("« divers »"));
    assert_eq!(m.android.url, format!("{RELEASE_PREFIX}v0.3.3/Nyx.apk"));
    assert_eq!(m.android.sha256, SHA_A);
    assert!(is_newer("v0.3.2", &m));
    assert!(is_newer("0.3.2", &m));
    assert!(!is_newer("v0.3.3", &m));
    assert_eq!(check(OPENSSL_MANIFEST, OPENSSL_SIG, &key, "v0.3.2").expect("check").as_ref(), Some(&m));
    assert_eq!(check(OPENSSL_MANIFEST, OPENSSL_SIG, &key, "v0.4.0").expect("check"), None);
    // Signature avec saut de ligne final (fichier édité à la main) : admise.
    assert!(verify(OPENSSL_MANIFEST, &format!("{OPENSSL_SIG}\n"), &key).is_ok());
}

#[test]
fn valid_signature() {
    let m = manifest("v1.2.3", 10203);
    let (bytes, sig, key) = signed(&m);
    assert_eq!(verify(&bytes, &sig, &key), Ok(m));
}

#[test]
fn every_tampered_byte_is_rejected() {
    let key = PublicKey::from_base64(OPENSSL_PUBKEY).expect("clé");
    for i in 0..OPENSSL_MANIFEST.len() {
        let mut bytes = OPENSSL_MANIFEST.to_vec();
        bytes[i] ^= 0x01;
        assert_eq!(verify(&bytes, OPENSSL_SIG, &key), Err(Error::BadSignature), "octet {i}");
    }
    // Ajout / retrait d'un octet (même un blanc final).
    let mut longer = OPENSSL_MANIFEST.to_vec();
    longer.push(b' ');
    assert_eq!(verify(&longer, OPENSSL_SIG, &key), Err(Error::BadSignature));
    let shorter = &OPENSSL_MANIFEST[..OPENSSL_MANIFEST.len() - 1];
    assert_eq!(verify(shorter, OPENSSL_SIG, &key), Err(Error::BadSignature));
}

#[test]
fn tampered_signature_is_rejected() {
    let key = PublicKey::from_base64(OPENSSL_PUBKEY).expect("clé");
    let mut raw = STANDARD.decode(OPENSSL_SIG.trim()).expect("b64");
    for i in [0, 31, 32, 63] {
        raw[i] ^= 0x80;
        assert!(verify(OPENSSL_MANIFEST, &STANDARD.encode(&raw), &key).is_err(), "octet {i}");
        raw[i] ^= 0x80;
    }
    for bad in ["", "!!!", "AAAA", &STANDARD.encode([0u8; 63]), &STANDARD.encode([0u8; 65])] {
        assert_eq!(verify(OPENSSL_MANIFEST, bad, &key), Err(Error::SignatureEncoding), "{bad:?}");
    }
    // Signature nulle (64 zéros) : invalide.
    assert_eq!(verify(OPENSSL_MANIFEST, &STANDARD.encode([0u8; 64]), &key), Err(Error::BadSignature));
}

#[test]
fn wrong_key_is_rejected() {
    let m = manifest("v1.2.3", 10203);
    let (bytes, sig, _) = signed(&m);
    let other = public(&signing_key(8));
    assert_eq!(verify(&bytes, &sig, &other), Err(Error::BadSignature));
    let openssl = PublicKey::from_base64(OPENSSL_PUBKEY).expect("clé");
    assert_eq!(verify(&bytes, &sig, &openssl), Err(Error::BadSignature));
}

#[test]
fn signature_is_checked_before_parsing() {
    // Un JSON invalide non signé ne doit même pas être analysé.
    let key = public(&signing_key(7));
    assert_eq!(verify(b"{not json", OPENSSL_SIG, &key), Err(Error::BadSignature));
}

#[test]
fn wrong_tag_or_repo_in_url() {
    let base = "https://github.com/Alex-Lou/nyx-releases/releases/download/v1.2.3/Nyx.apk";
    let cases: [(&str, String); 13] = [
        ("autre tag", format!("{RELEASE_PREFIX}v1.2.2/Nyx.apk")),
        ("tag préfixe", format!("{RELEASE_PREFIX}v1.2.30/Nyx.apk")),
        ("sans tag", format!("{RELEASE_PREFIX}Nyx.apk")),
        ("autre dépôt", base.replace("Alex-Lou", "evil")),
        ("http", base.replace("https:", "http:")),
        ("hôte piégé", base.replace("github.com", "github.com.evil.io")),
        ("sous-dossier", format!("{RELEASE_PREFIX}v1.2.3/x/Nyx.apk")),
        ("remontée", format!("{RELEASE_PREFIX}v1.2.3/../v0.1.0/Nyx.apk")),
        ("encodage", format!("{RELEASE_PREFIX}v1.2.3/%2e%2e%2fNyx.apk")),
        ("query", format!("{base}?x=1")),
        ("fragment", format!("{base}#x")),
        ("vide", format!("{RELEASE_PREFIX}v1.2.3/")),
        ("caché", format!("{RELEASE_PREFIX}v1.2.3/.Nyx.apk")),
    ];
    assert!(base.starts_with(RELEASE_PREFIX));
    for (what, url) in cases {
        for android in [true, false] {
            let mut m = manifest("v1.2.3", 10203);
            if android {
                m.android.url = url.clone();
            } else {
                m.windows.url = url.clone();
            }
            let (bytes, sig, key) = signed(&m);
            assert!(matches!(verify(&bytes, &sig, &key), Err(Error::Url(_))), "{what} {android}");
        }
    }
}

#[test]
fn rollback_is_refused() {
    let m = manifest("v0.3.1", 301);
    assert!(!is_newer("v0.3.2", &m), "version plus ancienne");
    assert!(!is_newer("v0.3.1", &m), "même version");
    assert!(is_newer("v0.3.0", &m));
    assert!(is_newer("v0.2.99", &m));
    assert!(!is_newer("v1.0.0", &m));
    // Comparaison numérique, pas lexicographique.
    let ten = manifest("v0.10.0", 1000);
    assert!(is_newer("v0.9.9", &ten));
    assert!(!is_newer("v0.10.0", &ten));
    // Version courante illisible : jamais de mise à jour.
    for cur in ["", "dev", "v0.3", "0.3.2-beta", "v0.3.2.1"] {
        assert!(!is_newer(cur, &m), "{cur:?}");
    }
    // Un ancien manifeste signé rejoué est valide, mais jamais « plus récent ».
    let (bytes, sig, key) = signed(&m);
    assert_eq!(check(&bytes, &sig, &key, "v0.3.2"), Ok(None));
}

#[test]
fn oversized_inputs() {
    let key = public(&signing_key(7));
    let big = vec![b' '; MAX_MANIFEST_BYTES + 1];
    let sig = sign(&signing_key(7), &big);
    assert_eq!(verify(&big, &sig, &key), Err(Error::TooLarge), "manifeste > 16 Kio, même signé");
    let long_sig = "A".repeat(MAX_SIGNATURE_BYTES + 1);
    assert_eq!(verify(b"{}", &long_sig, &key), Err(Error::TooLarge));

    let mut m = manifest("v1.0.0", 10000);
    m.windows.size = MAX_ASSET_BYTES + 1;
    let (bytes, sig, key) = signed(&m);
    assert_eq!(verify(&bytes, &sig, &key), Err(Error::Size("Windows")));
    m.windows.size = 0;
    let (bytes, sig, key) = signed(&m);
    assert_eq!(verify(&bytes, &sig, &key), Err(Error::Size("Windows")));
    m.windows.size = MAX_ASSET_BYTES;
    let (bytes, sig, key) = signed(&m);
    assert!(verify(&bytes, &sig, &key).is_ok(), "300 Mo pile : admis");

    let mut m = manifest("v1.0.0", 10000);
    m.notes = "é".repeat(MAX_NOTES_BYTES / 2 + 1);
    let (bytes, sig, key) = signed(&m);
    assert_eq!(verify(&bytes, &sig, &key), Err(Error::Notes));
}

#[test]
fn malformed_manifests() {
    let sk = signing_key(7);
    let key = public(&sk);
    let good = serde_json::to_value(manifest("v1.2.3", 10203)).expect("json");
    let mutate = |f: &dyn Fn(&mut serde_json::Value)| {
        let mut v = good.clone();
        f(&mut v);
        let bytes = serde_json::to_vec(&v).expect("json");
        let sig = sign(&sk, &bytes);
        verify(&bytes, &sig, &key)
    };
    assert!(mutate(&|_| {}).is_ok());
    assert_eq!(mutate(&|v| v["schema"] = 2.into()), Err(Error::Schema(2)));
    for bad in ["1.2.3", "v1.2", "v1.2.3.4", "v01.2.3", "v1.2.3-rc1", "v1.100.0", "v1.2.100", "V1.2.3", "v+1.2.3", ""] {
        assert!(matches!(mutate(&|v| v["version"] = bad.into()), Err(Error::Version(_))), "{bad}");
    }
    assert_eq!(
        mutate(&|v| v["version_code"] = 10204.into()),
        Err(Error::VersionCode { expected: 10203, found: 10204 })
    );
    assert_eq!(mutate(&|v| v["published_at"] = "".into()), Err(Error::PublishedAt));
    assert_eq!(mutate(&|v| v["published_at"] = "a\u{0}b".into()), Err(Error::PublishedAt));
    for bad in ["", "abc", &SHA_A.to_uppercase(), &format!("{SHA_A}0"), &SHA_A.replace('a', "g")] {
        assert_eq!(mutate(&|v| v["android"]["sha256"] = bad.into()), Err(Error::Sha256Format("Android")), "{bad}");
    }
    // Champs inconnus, manquants, mal typés.
    assert!(matches!(mutate(&|v| v["extra"] = 1.into()), Err(Error::Malformed(_))));
    assert!(matches!(mutate(&|v| v["windows"]["exec"] = "x".into()), Err(Error::Malformed(_))));
    assert!(matches!(
        mutate(&|v| {
            v.as_object_mut().expect("obj").remove("windows");
        }),
        Err(Error::Malformed(_))
    ));
    assert!(matches!(mutate(&|v| v["android"]["size"] = (-1).into()), Err(Error::Malformed(_))));
    assert!(matches!(mutate(&|v| v["android"]["size"] = "1".into()), Err(Error::Malformed(_))));
    for raw in [&b""[..], b"null", b"[]", b"{}", b"\xff\xfe"] {
        let sig = sign(&sk, raw);
        assert!(matches!(verify(raw, &sig, &key), Err(Error::Malformed(_))), "{raw:?}");
    }
}

#[test]
fn versions() {
    assert_eq!(Version::parse_tag("v0.3.2"), Some(Version { major: 0, minor: 3, patch: 2 }));
    assert_eq!(Version::parse_tag("0.3.2"), None, "tag strict");
    assert_eq!(Version::parse("0.3.2"), Version::parse_tag("v0.3.2"));
    assert_eq!(Version::parse(" v0.3.2\n"), Version::parse_tag("v0.3.2"));
    assert_eq!(Version::parse_tag("v0.3.2").map(Version::code), Some(302));
    assert_eq!(Version::parse_tag("v12.34.56").map(Version::code), Some(123_456));
    assert_eq!(Version::parse_tag("v999.99.99").map(|v| v.tag()), Some("v999.99.99".into()));
    assert_eq!(Version::parse_tag("v1000.0.0"), None);
    assert!(Version::parse_tag("v1.0.0") > Version::parse_tag("v0.99.99"));
    let current = build_version().expect("VERSION lisible");
    assert!(current.code() > 0);
}

#[test]
fn key_file_parsing() {
    assert_eq!(parse_key_file(""), None);
    assert_eq!(parse_key_file("\n  \n"), None);
    assert_eq!(parse_key_file("# clé à venir\n"), None);
    assert_eq!(parse_key_file("REMPLACER_PAR_LA_CLE"), None);
    assert_eq!(parse_key_file(&STANDARD.encode([1u8; 31])), None);
    let k = parse_key_file(&format!("# Nyx\n{OPENSSL_PUBKEY}\n")).expect("clé");
    assert_eq!(Some(k), PublicKey::from_base64(OPENSSL_PUBKEY).ok());
    assert_eq!(parse_key_file(&format!("{OPENSSL_PUBKEY}\n{OPENSSL_PUBKEY}")), None, "deux clés");
    // Point d'ordre faible (identité) refusé.
    let mut identity = [0u8; 32];
    identity[0] = 1;
    assert_eq!(PublicKey::from_base64(&STANDARD.encode(identity)), Err(Error::BadKey));
}

/// Le fichier livré doit être vide (désactivé) OU contenir une clé valide :
/// une coquille dans la clé ferait échouer la CI au lieu de désactiver les
/// mises à jour en silence.
#[test]
fn embedded_key_file_is_empty_or_valid() {
    let meaningful = EMBEDDED_PUBKEY.lines().map(str::trim).any(|l| !l.is_empty() && !l.starts_with('#'));
    assert_eq!(embedded_key().is_some(), meaningful, "assets/update-pubkey.txt invalide");
    assert_eq!(enabled(), meaningful);
}

#[test]
fn file_hashes() {
    let a = Asset { url: String::new(), sha256: SHA_A.into(), size: 1 };
    assert_eq!(verify_reader(&b"a"[..], &a), Ok(()));
    assert_eq!(verify_reader(&b"b"[..], &a), Err(Error::HashMismatch));
    assert_eq!(verify_reader(&b""[..], &a), Err(Error::SizeMismatch { expected: 1, actual: 0 }));
    assert_eq!(verify_reader(&b"aa"[..], &a), Err(Error::TooLarge), "arrêt dès le dépassement");
    let upper = Asset { sha256: SHA_A.to_uppercase(), ..a.clone() };
    assert_eq!(verify_reader(&b"a"[..], &upper), Ok(()));

    // Flux plus gros qu'un bloc.
    let data = vec![0x5au8; 200_000];
    let sha = to_hex(&Sha256::digest(&data));
    let big = Asset { url: String::new(), sha256: sha, size: data.len() as u64 };
    assert_eq!(verify_reader(&data[..], &big), Ok(()));
    let mut h = StreamHasher::new(&big);
    for chunk in data.chunks(7_000) {
        h.update(chunk).expect("bloc");
    }
    assert_eq!(h.len(), 200_000);
    assert_eq!(h.finish(&big), Ok(()));

    let dir = std::env::temp_dir().join(format!("nyx-update-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("Nyx.exe");
    std::fs::write(&path, &data).expect("write");
    assert_eq!(verify_file(&path, &big), Ok(()));
    std::fs::write(&path, b"a").expect("write");
    assert!(verify_file(&path, &big).is_err());
    assert!(matches!(verify_file(&dir.join("absent"), &big), Err(Error::Io(_))));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn schedule() {
    assert!(check_due(None, 0));
    assert!(!check_due(Some(1_000), 1_000 + CHECK_INTERVAL_SECS - 1));
    assert!(check_due(Some(1_000), 1_000 + CHECK_INTERVAL_SECS));
    assert!(check_due(Some(5_000), 1_000), "horloge revenue en arrière");
}

#[test]
fn errors_are_displayable() {
    for e in [Error::BadSignature, Error::HashMismatch, Error::Url("Android"), Error::Schema(9)] {
        assert!(!e.to_string().is_empty());
    }
}
