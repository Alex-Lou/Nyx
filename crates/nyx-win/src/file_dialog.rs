//! Sélecteur de fichier natif (`IFileOpenDialog`, Windows Vista+) pour
//! l'import des mots de passe exportés d'un autre navigateur. Aucune crate en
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
    FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
    FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH,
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
        dialog.SetTitle(w!("Choisir le fichier de mots de passe exporté (CSV)")).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
        // Annulation : HRESULT_FROM_WIN32(ERROR_CANCELLED) → None.
        dialog.Show(Some(hwnd)).ok()?;
        let item = dialog.GetResult().ok()?;
        let path = take_pwstr(item.GetDisplayName(SIGDN_FILESYSPATH).ok()?);
        (!path.is_empty()).then(|| PathBuf::from(path))
    }
}

// ── Sauvegarde du coffre (`.nyxbak`) ────────────────────────────────────

/// Exécute `f` avec COM initialisé (équilibré) sur le thread UI.
fn with_com<T>(owner: &Window, f: impl FnOnce(HWND) -> Option<T>) -> Option<T> {
    let hwnd = HWND(owner.hwnd() as *mut core::ffi::c_void);
    // SAFETY : COM sur le thread UI ; initialisation équilibrée ci-dessous.
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let out = f(hwnd);
    if init.is_ok() {
        // SAFETY : équilibre le CoInitializeEx réussi ci-dessus.
        unsafe { CoUninitialize() };
    }
    out
}

/// Choisit une sauvegarde à restaurer ; `None` si annulé.
pub fn pick_backup(owner: &Window) -> Option<PathBuf> {
    with_com(owner, |hwnd| {
        let filters = [
            COMDLG_FILTERSPEC { pszName: w!("Sauvegardes Nyx (*.nyxbak)"), pszSpec: w!("*.nyxbak") },
            COMDLG_FILTERSPEC { pszName: w!("Tous les fichiers (*.*)"), pszSpec: w!("*.*") },
        ];
        // SAFETY : comme `pick` — interface locale, chaînes statiques.
        unsafe {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            dialog.SetFileTypes(&filters).ok()?;
            dialog.SetFileTypeIndex(1).ok()?;
            dialog.SetTitle(w!("Restaurer une sauvegarde du coffre")).ok()?;
            let options = dialog.GetOptions().ok()?;
            dialog.SetOptions(options | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
            dialog.Show(Some(hwnd)).ok()?;
            let item = dialog.GetResult().ok()?;
            let path = take_pwstr(item.GetDisplayName(SIGDN_FILESYSPATH).ok()?);
            (!path.is_empty()).then(|| PathBuf::from(path))
        }
    })
}

/// Demande où enregistrer la sauvegarde (`name` proposé) ; `None` si annulé.
pub fn save_backup(owner: &Window, name: &str) -> Option<PathBuf> {
    with_com(owner, |hwnd| {
        let filters = [COMDLG_FILTERSPEC { pszName: w!("Sauvegarde Nyx (*.nyxbak)"), pszSpec: w!("*.nyxbak") }];
        let name = windows::core::HSTRING::from(name);
        // SAFETY : interface locale ; `name` (HSTRING) et `filters` vivent
        // pendant les appels.
        unsafe {
            let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            dialog.SetFileTypes(&filters).ok()?;
            dialog.SetDefaultExtension(w!("nyxbak")).ok()?;
            dialog.SetFileName(&name).ok()?;
            dialog.SetTitle(w!("Exporter une sauvegarde chiffrée")).ok()?;
            let options = dialog.GetOptions().ok()?;
            dialog.SetOptions(options | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
            dialog.Show(Some(hwnd)).ok()?;
            let item = dialog.GetResult().ok()?;
            let path = take_pwstr(item.GetDisplayName(SIGDN_FILESYSPATH).ok()?);
            (!path.is_empty()).then(|| PathBuf::from(path))
        }
    })
}

// ── Journal de diagnostic (`.txt`) ──────────────────────────────────────

/// Demande où enregistrer le journal exporté (`name` proposé, `.txt`) ;
/// `None` si annulé.
pub fn save_text(owner: &Window, name: &str) -> Option<PathBuf> {
    with_com(owner, |hwnd| {
        let filters = [COMDLG_FILTERSPEC { pszName: w!("Texte (*.txt)"), pszSpec: w!("*.txt") }];
        let name = windows::core::HSTRING::from(name);
        // SAFETY : comme `save_backup` — interface locale ; `name` (HSTRING)
        // et `filters` vivent pendant les appels ; chaîne rendue libérée par
        // `take_pwstr`.
        unsafe {
            let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            dialog.SetFileTypes(&filters).ok()?;
            dialog.SetDefaultExtension(w!("txt")).ok()?;
            dialog.SetFileName(&name).ok()?;
            dialog.SetTitle(w!("Exporter le journal de diagnostic")).ok()?;
            let options = dialog.GetOptions().ok()?;
            dialog.SetOptions(options | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM).ok()?;
            dialog.Show(Some(hwnd)).ok()?;
            let item = dialog.GetResult().ok()?;
            let path = take_pwstr(item.GetDisplayName(SIGDN_FILESYSPATH).ok()?);
            (!path.is_empty()).then(|| PathBuf::from(path))
        }
    })
}
