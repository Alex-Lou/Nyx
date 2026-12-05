//! Nyx ouvert depuis le dossier d'installation : trouvé (instantané des
//! processus, chemin complet de l'image), fermé proprement (WM_CLOSE à ses
//! fenêtres visibles : Nyx range sa session et son coffre comme si on
//! cliquait sur ✕), attendu. Jamais tué de force.
#![allow(unsafe_code)]

use std::path::Path;
use std::time::{Duration, Instant};

use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE};

/// Attente maximale de la fermeture de Nyx.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(20);

/// Poignée de processus fermée à la fin.
struct Process(HANDLE);
impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY : poignée ouverte par OpenProcess, fermée une seule fois.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

use crate::plan::same_windows_path as same_path;

/// Chemin complet de l'image d'un processus ouvert.
fn image_path(handle: HANDLE) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY : tampon local de `len` caractères, poignée valide.
    unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// Processus dont l'image est exactement `exe`.
fn find(exe: &Path) -> Vec<(u32, Process)> {
    let target = exe.to_string_lossy();
    let mut out = Vec::new();
    // SAFETY : instantané fermé ci-dessous ; structure initialisée avec sa taille.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut entry).is_ok();
        while ok {
            let name_len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..name_len]);
            if name.eq_ignore_ascii_case(crate::plan::EXE) {
                let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
                if let Ok(h) = OpenProcess(access, false, entry.th32ProcessID) {
                    let p = Process(h);
                    if image_path(p.0).is_some_and(|img| same_path(&img, &target)) {
                        out.push((entry.th32ProcessID, p));
                    }
                }
            }
            ok = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Fenêtres visibles de premier niveau de ces processus.
fn windows_of(pids: &[u32]) -> Vec<HWND> {
    struct Ctx<'a> {
        pids: &'a [u32],
        found: Vec<HWND>,
    }
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY : `lparam` pointe sur le `Ctx` vivant pendant EnumWindows.
        let ctx = unsafe { &mut *(lparam.0 as *mut Ctx) };
        let mut pid = 0u32;
        // SAFETY : fenêtre fournie par EnumWindows, sortie locale.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if ctx.pids.contains(&pid) && IsWindowVisible(hwnd).as_bool() {
                ctx.found.push(hwnd);
            }
        }
        BOOL(1)
    }
    let mut ctx = Ctx { pids, found: Vec::new() };
    // SAFETY : rappel synchrone, `ctx` survit à l'appel.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.found
}

/// Ferme Nyx s'il tourne depuis `exe`. Erreur (texte pour l'utilisateur)
/// s'il est encore ouvert après l'attente.
pub fn close_nyx(exe: &Path) -> Result<(), String> {
    let running = find(exe);
    if running.is_empty() {
        return Ok(());
    }
    let pids: Vec<u32> = running.iter().map(|(pid, _)| *pid).collect();
    for hwnd in windows_of(&pids) {
        // SAFETY : message posté (asynchrone) à une fenêtre d'un autre processus.
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    let deadline = Instant::now() + CLOSE_TIMEOUT;
    for (_, p) in &running {
        let left = deadline.saturating_duration_since(Instant::now());
        // SAFETY : poignée ouverte avec SYNCHRONIZE.
        let done = unsafe { WaitForSingleObject(p.0, left.as_millis() as u32) } == WAIT_OBJECT_0;
        if !done {
            return Err("Nyx est encore ouvert et ne s'est pas fermé tout seul.\n\
                        Ferme toutes ses fenêtres, puis clique sur « Réessayer »."
                .into());
        }
    }
    Ok(())
}
