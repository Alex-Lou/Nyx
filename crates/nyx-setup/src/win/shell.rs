//! Dossiers connus (Bureau, menu Démarrer), raccourcis `.lnk`
//! (IShellLinkW + IPersistFile), boîtes de message.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};

use windows::core::{Interface, GUID, HSTRING};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO,
};

pub use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs};

/// COM initialisé sur ce fil (et libéré à la fin si c'est nous).
struct Com(bool);
impl Com {
    fn init() -> Self {
        // SAFETY : initialisation COM du fil courant, appariée dans Drop.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY : apparié avec un CoInitializeEx réussi sur ce fil.
            unsafe { CoUninitialize() };
        }
    }
}

/// Dossier connu de l'utilisateur (`FOLDERID_*`).
pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY : chaîne rendue par le shell, libérée par CoTaskMemFree.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.filter(|s| !s.is_empty()).map(PathBuf::from)
    }
}

/// Crée (ou remplace) le raccourci `lnk` vers `target`.
pub fn shortcut(lnk: &Path, target: &Path, workdir: &Path) -> Result<(), String> {
    let _com = Com::init();
    let err = |e: windows::core::Error| format!("Raccourci {} : {}", lnk.display(), e.message());
    // SAFETY : objets COM du shell, chaînes possédées le temps des appels.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(err)?;
        link.SetPath(&HSTRING::from(target.as_os_str())).map_err(err)?;
        link.SetWorkingDirectory(&HSTRING::from(workdir.as_os_str())).map_err(err)?;
        link.SetDescription(&HSTRING::from("Nyx, le web sans pubs ni traqueurs")).map_err(err)?;
        link.SetIconLocation(&HSTRING::from(target.as_os_str()), 0).map_err(err)?;
        if let Some(dir) = lnk.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let file: IPersistFile = link.cast().map_err(err)?;
        file.Save(&HSTRING::from(lnk.as_os_str()), true).map_err(err)?;
    }
    Ok(())
}

pub fn error_box(text: &str) {
    // SAFETY : appel Win32 synchrone, chaînes possédées le temps de l'appel.
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("Nyx · installation"), MB_OK | MB_ICONERROR);
    }
}

pub fn info_box(text: &str) {
    // SAFETY : idem.
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("Nyx · installation"), MB_OK | MB_ICONINFORMATION);
    }
}

/// Oui / Non.
pub fn ask(text: &str) -> bool {
    // SAFETY : idem.
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("Nyx · installation"), MB_YESNO | MB_ICONWARNING) == IDYES }
}
