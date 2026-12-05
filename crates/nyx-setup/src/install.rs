//! Déroulé de l'installation et de la désinstallation, étape par étape,
//! avec la VRAIE progression (0 → 1) envoyée à la fenêtre.
//!
//! Les fichiers passent par `std::fs` (testés partout sur des dossiers
//! temporaires) ; ce qui touche Windows lui-même (fermer Nyx, raccourcis,
//! registre HKCU) passe par le trait [`Os`] : `win::Windows` en vrai, un
//! faux qui enregistre les appels dans les tests.

use std::path::Path;

use crate::fsops;
use crate::plan::{self, Options, Places, RegValue};

/// Effets sur Windows (hors fichiers).
pub trait Os {
    /// Ferme Nyx s'il tourne depuis `exe` (WM_CLOSE, attente) ; erreur
    /// (message pour l'utilisateur) s'il reste ouvert.
    fn close_nyx(&mut self, exe: &Path) -> Result<(), String>;
    /// Crée (ou remplace) le raccourci `lnk` vers `target`.
    fn shortcut(&mut self, lnk: &Path, target: &Path, workdir: &Path) -> Result<(), String>;
    /// Écrit la clé HKCU `key` (créée au besoin) avec ces valeurs.
    fn write_key(&mut self, key: &str, values: &[(&'static str, RegValue)]) -> Result<(), String>;
    /// Supprime la clé HKCU `key` et ses sous-clés (absente = réussi).
    fn delete_key(&mut self, key: &str) -> Result<(), String>;
    /// Valeur `name` de la clé HKCU `key` : écrite, ou supprimée si `None`.
    fn set_value(&mut self, key: &str, name: &str, value: Option<&str>) -> Result<(), String>;
}

/// Progression : (fraction 0..=1, étape affichée).
pub type Progress<'a> = &'a mut dyn FnMut(f32, &str);

/// Installe (ou met à niveau). `exe` : Nyx.exe déjà vérifié ou à vérifier
/// (appelé une fois, au début) ; `setup_self` : l'installateur en cours,
/// copié dans le dossier d'installation pour la désinstallation.
pub fn install(
    places: &Places,
    options: &Options,
    version: &str,
    exe: &mut dyn FnMut() -> Result<Vec<u8>, String>,
    setup_self: Option<&Path>,
    os: &mut dyn Os,
    progress: Progress,
) -> Result<(), String> {
    progress(0.04, "Vérification de Nyx…");
    let bytes = exe()?;
    progress(0.35, "Fermeture de Nyx s'il est ouvert…");
    let target = places.exe();
    os.close_nyx(&target)?;

    progress(0.45, "Mise en place de Nyx…");
    let dir = places.install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Création de {} impossible : {e}", dir.display()))?;
    let old = dir.join(plan::LEFTOVERS[0]);
    fsops::write_atomic(&target, &bytes, Some(&old))
        .map_err(|e| format!("Écriture de {} impossible : {e}", target.display()))?;
    drop(bytes);
    progress(0.68, "Mise en place de Nyx…");
    let setup_copy = places.setup_copy();
    if let Some(src) = setup_self {
        fsops::copy_atomic(src, &setup_copy)
            .map_err(|e| format!("Copie du désinstalleur impossible ({}) : {e}", setup_copy.display()))?;
    }
    fsops::cleanup_leftovers(&dir);

    progress(0.78, "Raccourcis Bureau et menu Démarrer…");
    for (want, lnk) in [(options.desktop, places.desktop_lnk()), (options.start_menu, places.start_lnk())] {
        let Some(lnk) = lnk else { continue };
        if want {
            os.shortcut(&lnk, &target, &dir)?;
        } else {
            // Décoché à la mise à niveau : l'ancien raccourci s'en va.
            let _ = fsops::remove_file(&lnk);
        }
    }

    progress(0.88, "Inscription dans Windows…");
    let size = plan::estimated_size(fsops::file_size(&target), fsops::file_size(&setup_copy));
    os.write_key(plan::UNINSTALL_KEY, &plan::uninstall_values(places, version, size))?;
    // Ancienne entrée Inno Setup : une seule ligne dans « Applications installées ».
    os.delete_key(plan::INNO_KEY)?;
    let run = options.autostart.then(|| plan::run_command(places));
    os.set_value(plan::RUN_KEY, plan::RUN_VALUE, run.as_deref())?;

    progress(0.95, "Dernière touche…");
    let request = options.request();
    if !request.is_empty() {
        let file = places.request_file();
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Création de {} impossible : {e}", parent.display()))?;
        }
        fsops::write_atomic(&file, request.render().as_bytes(), None)
            .map_err(|e| format!("Écriture de {} impossible : {e}", file.display()))?;
    }
    progress(1.0, "Terminé");
    Ok(())
}

/// Désinstalle. Les fichiers d'abord (si Nyx.exe résiste, rien d'autre
/// n'est touché), puis raccourcis et registre, puis les données si
/// `keep_data` est faux.
pub fn uninstall(places: &Places, keep_data: bool, os: &mut dyn Os, progress: Progress) -> Result<(), String> {
    progress(0.05, "Fermeture de Nyx…");
    let exe = places.exe();
    os.close_nyx(&exe)?;

    progress(0.3, "Retrait de Nyx…");
    let dir = places.install_dir();
    fsops::remove_file(&exe).map_err(|e| format!("Suppression de {} impossible : {e}", exe.display()))?;
    let _ = fsops::remove_file(&places.setup_copy());
    fsops::cleanup_leftovers(&dir);
    fsops::remove_dir_if_empty(&dir);

    progress(0.55, "Raccourcis et inscription dans Windows…");
    for lnk in [places.desktop_lnk(), places.start_lnk()].into_iter().flatten() {
        let _ = fsops::remove_file(&lnk);
    }
    os.set_value(plan::RUN_KEY, plan::RUN_VALUE, None)?;
    os.delete_key(plan::UNINSTALL_KEY)?;
    os.delete_key(plan::INNO_KEY)?;

    if keep_data {
        // Demande d'une installation jamais lancée : sans objet désormais.
        let _ = fsops::remove_file(&places.request_file());
    } else {
        progress(0.75, "Effacement de tes données…");
        for d in places.data_dirs() {
            if !plan::is_data_dir(places, &d) {
                continue;
            }
            match std::fs::remove_dir_all(&d) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("Effacement de {} incomplet : {e}", d.display()));
                }
                _ => {}
            }
        }
    }
    progress(1.0, "Terminé");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsops::tests::Tmp;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    /// Faux Windows : registre en mémoire, raccourcis écrits en fichiers.
    #[derive(Default)]
    struct FakeOs {
        reg: BTreeMap<String, Vec<(&'static str, RegValue)>>,
        values: BTreeMap<(String, String), String>,
        closed: Vec<PathBuf>,
        still_open: bool,
    }
    impl Os for FakeOs {
        fn close_nyx(&mut self, exe: &Path) -> Result<(), String> {
            self.closed.push(exe.to_path_buf());
            if self.still_open {
                Err("Nyx est encore ouvert".into())
            } else {
                Ok(())
            }
        }
        fn shortcut(&mut self, lnk: &Path, target: &Path, _: &Path) -> Result<(), String> {
            std::fs::create_dir_all(lnk.parent().expect("p")).map_err(|e| e.to_string())?;
            std::fs::write(lnk, target.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
        }
        fn write_key(&mut self, key: &str, values: &[(&'static str, RegValue)]) -> Result<(), String> {
            self.reg.insert(key.into(), values.to_vec());
            Ok(())
        }
        fn delete_key(&mut self, key: &str) -> Result<(), String> {
            self.reg.remove(key);
            Ok(())
        }
        fn set_value(&mut self, key: &str, name: &str, value: Option<&str>) -> Result<(), String> {
            let k = (key.to_owned(), name.to_owned());
            match value {
                Some(v) => self.values.insert(k, v.into()),
                None => self.values.remove(&k),
            };
            Ok(())
        }
    }

    fn places(t: &Tmp) -> Places {
        Places {
            local_appdata: t.0.join("Local"),
            appdata: Some(t.0.join("Roaming")),
            desktop: Some(t.0.join("Desktop")),
            programs: Some(t.0.join("Programs")),
        }
    }

    fn run_install(p: &Places, o: &Options, os: &mut FakeOs, setup: Option<&Path>) -> (Result<(), String>, Vec<f32>) {
        let mut steps = Vec::new();
        let mut exe = || Ok(b"MZ nouveau Nyx".to_vec());
        let r = install(p, o, "v0.18.0", &mut exe, setup, os, &mut |f, _| steps.push(f));
        (r, steps)
    }

    #[test]
    fn installation_neuve_puis_desinstallation_en_gardant_les_donnees() {
        let t = Tmp::new("flow");
        let p = places(&t);
        let setup = t.0.join("Telechargements").join("Nyx-Setup.exe");
        std::fs::create_dir_all(setup.parent().expect("p")).expect("dl");
        std::fs::write(&setup, b"MZ installateur").expect("setup");
        let mut os = FakeOs::default();
        let o = Options { autostart: true, ..Options::default() };
        let (r, steps) = run_install(&p, &o, &mut os, Some(&setup));
        r.expect("install");
        assert!(steps.windows(2).all(|w| w[0] <= w[1]) && steps.last() == Some(&1.0), "{steps:?}");
        assert_eq!(std::fs::read(p.exe()).expect("exe"), b"MZ nouveau Nyx");
        assert_eq!(std::fs::read(p.setup_copy()).expect("copie"), b"MZ installateur");
        assert!(p.desktop_lnk().expect("b").exists() && p.start_lnk().expect("m").exists());
        assert_eq!(os.closed, [p.exe()]);
        let key = &os.reg[plan::UNINSTALL_KEY];
        assert!(key.iter().any(|(n, v)| *n == "DisplayVersion" && *v == RegValue::Sz("0.18.0".into())));
        assert!(key.iter().any(|(n, v)| *n == "EstimatedSize" && *v == RegValue::Dword(1)));
        let run = &os.values[&(plan::RUN_KEY.to_owned(), "Nyx".to_owned())];
        assert!(run.ends_with("Nyx.exe\""));
        assert!(!p.request_file().exists(), "options par défaut de Nyx : pas de demande");
        assert!(!p.local_appdata.join("Nyx").exists(), "données jamais créées à l'installation");

        // Données de Nyx, puis désinstallation qui les garde.
        let vault = p.appdata.as_ref().expect("a").join("Nyx").join("vault.db");
        std::fs::create_dir_all(vault.parent().expect("p")).expect("d");
        std::fs::write(&vault, b"coffre").expect("v");
        let mut steps = Vec::new();
        uninstall(&p, true, &mut os, &mut |f, _| steps.push(f)).expect("uninstall");
        assert_eq!(steps.last(), Some(&1.0));
        assert!(!p.install_dir().exists(), "dossier d'installation retiré");
        assert!(!p.desktop_lnk().expect("b").exists() && !p.start_lnk().expect("m").exists());
        assert!(os.reg.is_empty() && os.values.is_empty());
        assert!(vault.exists(), "données gardées");
    }

    #[test]
    fn mise_a_niveau_depuis_inno_et_options_decochees() {
        let t = Tmp::new("upgrade");
        let p = places(&t);
        let dir = p.install_dir();
        std::fs::create_dir_all(&dir).expect("dir");
        for (f, body) in [("Nyx.exe", "ancien"), ("unins000.exe", "inno"), ("unins000.dat", "inno"), ("Nyx.new.exe", "x")] {
            std::fs::write(dir.join(f), body).expect("f");
        }
        let desktop = p.desktop_lnk().expect("b");
        std::fs::create_dir_all(desktop.parent().expect("p")).expect("d");
        std::fs::write(&desktop, b"ancien raccourci").expect("lnk");
        let mut os = FakeOs::default();
        os.reg.insert(plan::INNO_KEY.into(), vec![("DisplayName", RegValue::Sz("Nyx".into()))]);
        os.values.insert((plan::RUN_KEY.into(), "Nyx".into()), "ancien".into());
        assert!(p.upgrade(Path::exists));
        let o = Options {
            desktop: false,
            auto_update: false,
            import: vec!["chrome".into(), "edge".into()],
            ..Options::default()
        };
        run_install(&p, &o, &mut os, None).0.expect("install");
        let mut left: Vec<String> =
            std::fs::read_dir(&dir).expect("ls").flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["Nyx.exe"], "restes Inno et de mise à jour retirés");
        assert!(!desktop.exists(), "raccourci Bureau décoché : retiré");
        assert!(!os.reg.contains_key(plan::INNO_KEY) && os.reg.contains_key(plan::UNINSTALL_KEY), "une seule entrée");
        assert!(os.values.is_empty(), "« Ouvrir avec Windows » décoché : valeur retirée");
        let req = crate::setup_request::Request::parse(&std::fs::read_to_string(p.request_file()).expect("demande"));
        assert_eq!((req.auto_update, req.import), (Some(false), vec!["chrome".to_owned(), "edge".to_owned()]));
    }

    #[test]
    fn nyx_reste_ouvert_ou_charge_abimee() {
        let t = Tmp::new("errors");
        let p = places(&t);
        let mut os = FakeOs { still_open: true, ..FakeOs::default() };
        let (r, _) = run_install(&p, &Options::default(), &mut os, None);
        assert_eq!(r, Err("Nyx est encore ouvert".into()));
        assert!(!p.install_dir().exists(), "rien écrit");

        let mut os = FakeOs::default();
        let mut bad = || Err::<Vec<u8>, _>("abîmé".to_owned());
        let r = install(&p, &Options::default(), "v1", &mut bad, None, &mut os, &mut |_, _| {});
        assert_eq!(r, Err("abîmé".into()));
        assert!(os.closed.is_empty() && os.reg.is_empty(), "vérifié AVANT de toucher quoi que ce soit");

        let mut os = FakeOs { still_open: true, ..FakeOs::default() };
        std::fs::create_dir_all(p.install_dir()).expect("d");
        std::fs::write(p.exe(), b"x").expect("exe");
        assert!(uninstall(&p, true, &mut os, &mut |_, _| {}).is_err());
        assert!(p.exe().exists(), "Nyx ouvert : rien retiré");
    }

    #[test]
    fn desinstallation_qui_efface_les_donnees() {
        let t = Tmp::new("wipe");
        let p = places(&t);
        let mut os = FakeOs::default();
        run_install(&p, &Options { auto_update: false, ..Options::default() }, &mut os, None).0.expect("install");
        for d in p.data_dirs() {
            std::fs::create_dir_all(d.join("WebView2")).expect("d");
            std::fs::write(d.join("vault.db"), b"x").expect("f");
        }
        let voisin = p.local_appdata.join("Autre").join("garder.txt");
        std::fs::create_dir_all(voisin.parent().expect("p")).expect("d");
        std::fs::write(&voisin, b"x").expect("f");
        uninstall(&p, false, &mut os, &mut |_, _| {}).expect("uninstall");
        for d in p.data_dirs() {
            assert!(!d.exists(), "{}", d.display());
        }
        assert!(voisin.exists(), "rien d'autre n'est touché");
        assert!(p.local_appdata.exists() && p.appdata.as_ref().expect("a").exists());
    }
}
