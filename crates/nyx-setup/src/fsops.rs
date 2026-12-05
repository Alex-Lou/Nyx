//! Opérations de fichiers (std seulement, testées partout sur de vrais
//! dossiers temporaires) : écriture atomique, ménage des restes.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::plan;

/// `<fichier>.setup-tmp`, à côté de la cible (même volume : rename atomique).
pub fn tmp_path(target: &Path) -> PathBuf {
    let mut s = target.as_os_str().to_owned();
    s.push(plan::TMP_SUFFIX);
    PathBuf::from(s)
}

/// Supprime un fichier ; absent = réussi.
pub fn remove_file(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

/// Remplace `target` par un fichier temporaire déjà écrit. Si la cible est
/// verrouillée (exécutable encore chargé), elle est d'abord renommée en
/// `fallback` (Windows autorise le renommage d'un exe en cours
/// d'exécution ; Nyx supprime `Nyx.old.exe` à son lancement suivant).
/// Renommage avec quelques nouvelles tentatives : sous Windows, l'antivirus
/// (Defender) verrouille souvent un `.exe` tout juste écrit pendant qu'il
/// l'analyse, et le renommage échoue alors en « Accès refusé ».
fn rename_patiently(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut wait = 50u64;
    for _ in 0..8 {
        match std::fs::rename(from, to) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                std::thread::sleep(std::time::Duration::from_millis(wait));
                wait = (wait * 2).min(800);
            }
            other => return other,
        }
    }
    std::fs::rename(from, to)
}

fn replace(tmp: &Path, target: &Path, fallback: Option<&Path>) -> std::io::Result<()> {
    match rename_patiently(tmp, target) {
        Ok(()) => Ok(()),
        Err(first) => {
            let Some(old) = fallback.filter(|_| target.exists()) else {
                let _ = std::fs::remove_file(tmp);
                return Err(first);
            };
            let _ = remove_file(old);
            let result = rename_patiently(target, old).and_then(|()| rename_patiently(tmp, target));
            if result.is_err() {
                let _ = std::fs::remove_file(tmp);
            }
            result
        }
    }
}

/// Écriture atomique : fichier temporaire écrit et synchronisé, puis
/// renommé sur la cible. Jamais de Nyx.exe à moitié écrit.
pub fn write_atomic(target: &Path, bytes: &[u8], fallback: Option<&Path>) -> std::io::Result<()> {
    let tmp = tmp_path(target);
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    replace(&tmp, target, fallback)
}

/// Copie atomique de `src` sur `target` (rien à faire si c'est le même
/// fichier : installateur relancé depuis le dossier d'installation).
pub fn copy_atomic(src: &Path, target: &Path) -> std::io::Result<()> {
    if same_file(src, target) {
        return Ok(());
    }
    let tmp = tmp_path(target);
    if let Err(e) = std::fs::copy(src, &tmp).and_then(|_| {
        // Écriture requise : sous Windows, FlushFileBuffers sur un fichier
        // ouvert en lecture seule échoue en « Accès refusé ».
        std::fs::OpenOptions::new().write(true).open(&tmp)?.sync_all()
    }) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    replace(&tmp, target, None)
}

/// Même fichier (chemins canoniques égaux).
pub fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Ménage du dossier d'installation : restes d'une mise à jour intégrée
/// (`Nyx.old.exe`, `Nyx.new.exe`), fichiers temporaires de l'installateur,
/// désinstalleur de l'ancien Inno Setup (`unins000.*`). Erreurs ignorées
/// (un `Nyx.old.exe` encore chargé partira au prochain lancement).
pub fn cleanup_leftovers(dir: &Path) {
    for name in plan::LEFTOVERS {
        let _ = remove_file(&dir.join(name));
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let ours = plan::is_inno_leftover(&name) || name.ends_with(plan::TMP_SUFFIX);
        if ours && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Supprime le dossier s'il est vide (jamais les fichiers d'un autre).
pub fn remove_dir_if_empty(dir: &Path) {
    let _ = std::fs::remove_dir(dir);
}

/// Taille d'un fichier (0 si illisible).
pub fn file_size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Dossier temporaire supprimé à la fin du test.
    pub(crate) struct Tmp(pub PathBuf);
    impl Tmp {
        pub(crate) fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("nyx_setup_{}_{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).expect("dir");
            Self(d)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn ecriture_atomique() {
        let t = Tmp::new("atomic");
        let exe = t.0.join("Nyx.exe");
        write_atomic(&exe, b"v1", None).expect("v1");
        write_atomic(&exe, b"v2", None).expect("v2");
        assert_eq!(std::fs::read(&exe).expect("read"), b"v2");
        assert!(!tmp_path(&exe).exists(), "aucun temporaire laissé");
        assert!(tmp_path(&exe).to_string_lossy().ends_with("Nyx.exe.setup-tmp"));
        // Dossier absent : erreur, rien d'écrit.
        assert!(write_atomic(&t.0.join("absent").join("Nyx.exe"), b"x", None).is_err());
        // Cible impossible à remplacer (un dossier) sans repli : erreur propre.
        let dir_target = t.0.join("dossier");
        std::fs::create_dir_all(dir_target.join("plein")).expect("dir");
        assert!(write_atomic(&dir_target, b"x", None).is_err());
        assert!(!tmp_path(&dir_target).exists());
    }

    #[test]
    fn copie_et_menage() {
        let t = Tmp::new("copy");
        let src = t.0.join("Nyx-Setup-source.exe");
        std::fs::write(&src, b"setup").expect("src");
        let dst = t.0.join("Nyx-Setup.exe");
        copy_atomic(&src, &dst).expect("copy");
        copy_atomic(&dst, &dst).expect("même fichier : rien à faire");
        assert_eq!(std::fs::read(&dst).expect("read"), b"setup");
        assert!(same_file(&dst, &t.0.join(".").join("Nyx-Setup.exe")));
        assert!(!same_file(&src, &dst));

        for f in ["Nyx.old.exe", "Nyx.new.exe", "unins000.exe", "unins000.dat", "Nyx.exe.setup-tmp", "garder.txt"] {
            std::fs::write(t.0.join(f), b"x").expect("f");
        }
        std::fs::create_dir_all(t.0.join("unins000.dat.d")).expect("d");
        cleanup_leftovers(&t.0);
        let mut left: Vec<String> =
            std::fs::read_dir(&t.0).expect("ls").flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["Nyx-Setup-source.exe", "Nyx-Setup.exe", "garder.txt", "unins000.dat.d"]);
        assert_eq!(file_size(&dst), 5);
        assert_eq!(file_size(&t.0.join("absent")), 0);
        remove_file(&t.0.join("absent")).expect("absent : ok");

        let empty = t.0.join("vide");
        std::fs::create_dir(&empty).expect("vide");
        remove_dir_if_empty(&empty);
        assert!(!empty.exists());
        remove_dir_if_empty(&t.0);
        assert!(t.0.exists(), "dossier non vide gardé");
    }
}
