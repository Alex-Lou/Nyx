//! Charge utile : `Nyx.exe` embarqué au build (cf. `build.rs`), compressé
//! (zlib). Décompressé en mémoire, sa taille et son SHA-256 sont revérifiés
//! avant toute écriture sur le disque.

use std::io::Read;

use sha2::{Digest, Sha256};

/// Nyx.exe embarqué.
#[derive(Debug, Clone, Copy)]
pub struct Embedded {
    /// Contenu compressé (zlib).
    pub packed: &'static [u8],
    /// SHA-256 (hex minuscule) du Nyx.exe d'origine.
    pub sha256: &'static str,
    /// Taille du Nyx.exe d'origine, en octets.
    pub size: u64,
}

include!(concat!(env!("OUT_DIR"), "/payload.rs"));

/// Message affiché par un installateur construit sans `NYX_SETUP_PAYLOAD`.
pub const MISSING: &str = "Cet installateur a été construit sans Nyx.exe (variable NYX_SETUP_PAYLOAD absente au build).\n\
Télécharge Nyx-Setup.exe depuis la page de Nyx.";

#[derive(Debug, PartialEq, Eq)]
pub enum PayloadError {
    Corrupt,
    Size { expected: u64, found: u64 },
    Hash,
}

impl std::fmt::Display for PayloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Corrupt => f.write_str("Nyx.exe embarqué est illisible : l'installateur est abîmé. Télécharge-le à nouveau."),
            Self::Size { expected, found } => write!(
                f,
                "Nyx.exe embarqué n'a pas la bonne taille ({found} octets au lieu de {expected}) : l'installateur est abîmé. Télécharge-le à nouveau."
            ),
            Self::Hash => f.write_str("Nyx.exe embarqué ne correspond pas à son empreinte SHA-256 : l'installateur est abîmé. Télécharge-le à nouveau."),
        }
    }
}

/// SHA-256 en hex minuscule.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

impl Embedded {
    /// Taille d'origine en Mo (arrondie, au moins 1), pour l'accueil.
    pub fn size_mo(&self) -> u64 {
        self.size.div_ceil(1024 * 1024).max(1)
    }

    /// Décompresse et vérifie (taille exacte, SHA-256).
    pub fn unpack(&self) -> Result<Vec<u8>, PayloadError> {
        unpack(self.packed, self.sha256, self.size)
    }
}

/// Décompresse `packed` (jamais plus de `size` + 1 octets lus) et vérifie.
pub fn unpack(packed: &[u8], sha256: &str, size: u64) -> Result<Vec<u8>, PayloadError> {
    let mut out = Vec::with_capacity(usize::try_from(size).unwrap_or(0).min(256 * 1024 * 1024));
    flate2::read::ZlibDecoder::new(packed)
        .take(size.saturating_add(1))
        .read_to_end(&mut out)
        .map_err(|_| PayloadError::Corrupt)?;
    if out.len() as u64 != size {
        return Err(PayloadError::Size { expected: size, found: out.len() as u64 });
    }
    if !sha256.eq_ignore_ascii_case(&sha256_hex(&out)) {
        return Err(PayloadError::Hash);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn pack(bytes: &[u8]) -> Vec<u8> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(bytes).expect("z");
        z.finish().expect("z")
    }

    #[test]
    fn verifie_taille_et_empreinte() {
        let exe = b"MZ\x90\x00 faux Nyx.exe".repeat(100);
        let packed = pack(&exe);
        let sha = sha256_hex(&exe);
        assert_eq!(unpack(&packed, &sha, exe.len() as u64).as_deref(), Ok(&exe[..]));
        assert_eq!(unpack(&packed, &sha.to_uppercase(), exe.len() as u64).map(|v| v.len()), Ok(exe.len()));
        assert_eq!(
            unpack(&packed, &sha, exe.len() as u64 - 1),
            Err(PayloadError::Size { expected: exe.len() as u64 - 1, found: exe.len() as u64 })
        );
        assert_eq!(unpack(&packed, &sha256_hex(b"autre"), exe.len() as u64), Err(PayloadError::Hash));
        let mut broken = packed.clone();
        let mid = broken.len() / 2;
        broken[mid] ^= 0xff;
        assert!(unpack(&broken, &sha, exe.len() as u64).is_err());
        assert_eq!(unpack(b"pas du zlib", &sha, 3), Err(PayloadError::Corrupt));
        assert!(PayloadError::Hash.to_string().contains("SHA-256"));
    }

    #[test]
    fn taille_affichee() {
        let e = Embedded { packed: &[], sha256: "", size: 9 * 1024 * 1024 + 1 };
        assert_eq!(e.size_mo(), 10);
        assert_eq!(Embedded { size: 10, ..e }.size_mo(), 1);
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }

    #[test]
    fn sans_charge_utile_au_build() {
        // `cargo test` ne fixe pas NYX_SETUP_PAYLOAD : message clair à l'exécution.
        if EMBEDDED.is_none() {
            assert!(MISSING.contains("NYX_SETUP_PAYLOAD"));
        }
    }
}
