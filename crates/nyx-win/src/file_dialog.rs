//! Sélecteur de fichier natif (`IFileOpenDialog`, Windows Vista+) pour
//! l'import des mots de passe exportés de Chrome ou Brave. Aucune crate en
//! plus : les liaisons `windows` déjà présentes (features Shell + COM).
//!
//! SÛRETÉ : appelé sur le thread UI (STA, COM déjà initialisé par
//! tao/WebView2 ; `CoInitializeEx` équilibré s'il réussit). La boîte est
//! modale sur la fenêtre principale (boucle de messages imbriquée, comme
//! toute boîte de dialogue Win32). Les interfaces COM sont des pointeurs
//! intelligents libérés à la sortie ; la chaîne rendue par
//! `GetDisplayName` est libérée par `take_pwstr`.
#![allow(unsafe_code)]

use std::path::PathBuf;

use tao::platform::windows::WindowExtWindows;
use tao::window::Window;
use webview2_com::take_pwstr;
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH,
};

/// Demande un fichier CSV ; `None` si l'utilisateur annule (ou en cas
/// d'échec COM, sans conséquence : rien n'est lu).
pub fn pick_csv(owner: &Window) -> Option<PathBuf> {
    let hwnd = HWND(owner.hwnd() as *mut core::ffi::c_void);
    // SAFETY : COM sur le thread UI ; initialisation équilibrée ci-dessous.
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let picked = pick(hwnd);
    if init.is_ok() {
        // SAFETY : équilibre le CoInitializeEx réussi ci-dessus.
        unsafe { CoUninitialize() };
    }
    picked
}

fn pick(hwnd: HWND) -> Option<PathBuf> {
    let filters = [
        COMDLG_FILTERSPEC { pszName: w!("Mots de passe exportés (*.csv)"), pszSpec: w!("*.csv") },
        COMDLG_FILTERSPEC { pszName: w!("Tous les fichiers (*.*)"), pszSpec: w!("*.*") },
    ];
    // SAFETY : interface créée ici, utilisée puis libérée (Drop) sur ce thread ;
    // les chaînes `w!` sont statiques ; `filters` vit pendant l'appel.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetFileTypes(&filters).ok()?;
        dialog.SetFileTypeIndex(1).ok()?;
        dialog.SetTitle(w!("Choisir le fichier exporté de Chrome ou Brave")).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
        // Annulation : HRESULT_FROM_WIN32(ERROR_CANCELLED) → None.
        dialog.Show(Some(hwnd)).ok()?;
        let item = dialog.GetResult().ok()?;
        let path = take_pwstr(item.GetDisplayName(SIGDN_FILESYSPATH).ok()?);
        (!path.is_empty()).then(|| PathBuf::from(path))
    }
}
