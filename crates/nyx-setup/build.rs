//! Construit la charge utile de Nyx-Setup.exe.
//!
//! `NYX_SETUP_PAYLOAD` = chemin de `Nyx.exe` (relatif : depuis la racine du
//! dépôt, ex. `NYX_SETUP_PAYLOAD=dist/Nyx.exe`). Le fichier est compressé
//! (zlib, niveau 9) dans `OUT_DIR/payload.z`, et `OUT_DIR/payload.rs`
//! décrit son SHA-256 et sa taille, revérifiés avant toute écriture.
//! Variable absente : `payload.rs` vaut `None` — le build passe (tests,
//! clippy), et l'installateur affiche une erreur claire à l'exécution.
//!
//! Sous Windows (depuis Windows), embarque aussi l'icône et les métadonnées.

use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/icons/nyx.ico");
    println!("cargo:rerun-if-env-changed=NYX_SETUP_PAYLOAD");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let code = match std::env::var_os("NYX_SETUP_PAYLOAD").filter(|v| !v.is_empty()) {
        Some(p) => {
            let path = resolve(&manifest, Path::new(&p));
            println!("cargo:rerun-if-changed={}", path.display());
            embed(&path, &out)
        }
        None => "/// Construit sans `NYX_SETUP_PAYLOAD` : aucune charge utile.\n\
                 pub const EMBEDDED: Option<Embedded> = None;\n"
            .to_owned(),
    };
    std::fs::write(out.join("payload.rs"), code).expect("payload.rs");
    resources();
}

/// Chemin relatif : depuis la racine du dépôt (deux niveaux au-dessus du
/// crate), là où la CI lance cargo.
fn resolve(manifest: &Path, p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        manifest.join("..").join("..").join(p)
    }
}

fn embed(path: &Path, out: &Path) -> String {
    let bytes = std::fs::read(path)
        .unwrap_or_else(|e| panic!("NYX_SETUP_PAYLOAD : lecture de {} impossible : {e}", path.display()));
    assert!(bytes.len() >= 2 && &bytes[..2] == b"MZ", "NYX_SETUP_PAYLOAD : {} n'est pas un exécutable Windows", path.display());
    let sha: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(&bytes).expect("compression");
    let packed = z.finish().expect("compression");
    std::fs::write(out.join("payload.z"), &packed).expect("payload.z");
    format!(
        "/// Nyx.exe embarqué (zlib), empreinte et taille d'origine.\n\
         pub const EMBEDDED: Option<Embedded> = Some(Embedded {{\n\
         \x20   packed: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/payload.z\")),\n\
         \x20   sha256: \"{sha}\",\n\
         \x20   size: {},\n\
         }});\n",
        bytes.len()
    )
}

#[cfg(windows)]
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges>
      <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
    </requestedPrivileges></security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application>
  </compatibility>
</assembly>
"#;

fn resources() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icons/nyx.ico")
            .set("ProductName", "Nyx")
            .set("FileDescription", "Installation de Nyx")
            .set("CompanyName", "Cybwu")
            .set("LegalCopyright", "Nyx")
            // Jamais de demande de droits administrateur (Windows élève
            // d'office certains exécutables nommés « *setup* » sans manifeste).
            .set_manifest(MANIFEST);
        if let Err(err) = res.compile() {
            // Pas d'icône plutôt qu'un build cassé (SDK Windows absent…).
            println!("cargo:warning=ressources Windows non embarquées : {err}");
        }
    }
}
