//! Registre : HKEY_CURRENT_USER uniquement (aucun droit administrateur).
#![allow(unsafe_code)]

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};

use crate::plan::RegValue;

/// Clé ouverte, fermée à la fin.
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY : clé ouverte par RegCreateKeyExW, fermée une seule fois.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn check(what: &str, err: WIN32_ERROR) -> Result<(), String> {
    if err == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("Registre ({what}) : {}", windows::core::Error::from_hresult(err.to_hresult()).message()))
    }
}

/// Chaîne REG_SZ : UTF-16 petit-boutiste, zéro final compris.
fn sz_bytes(s: &str) -> Vec<u8> {
    s.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect()
}

fn create(key: &str) -> Result<Key, String> {
    let mut h = HKEY::default();
    // SAFETY : chaînes possédées le temps de l'appel, sortie locale.
    let err = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut h,
            None,
        )
    };
    check(key, err)?;
    Ok(Key(h))
}

fn set(key: &Key, name: &str, value: &RegValue) -> Result<(), String> {
    let (kind, data) = match value {
        RegValue::Sz(s) => (REG_SZ, sz_bytes(s)),
        RegValue::Dword(d) => (REG_DWORD, d.to_le_bytes().to_vec()),
    };
    // SAFETY : clé ouverte en écriture, données possédées le temps de l'appel.
    check(name, unsafe { RegSetValueExW(key.0, &HSTRING::from(name), None, kind, Some(&data)) })
}

/// Crée `key` (HKCU) et y écrit ces valeurs.
pub fn write_key(key: &str, values: &[(&'static str, RegValue)]) -> Result<(), String> {
    let k = create(key)?;
    values.iter().try_for_each(|(name, v)| set(&k, name, v))
}

/// Supprime `key` (HKCU) et ses sous-clés ; absente = réussi.
pub fn delete_key(key: &str) -> Result<(), String> {
    // SAFETY : chaîne possédée le temps de l'appel.
    let err = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) };
    if err == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(key, err)
}

/// Valeur REG_SZ `name` de `key` (HKCU) : écrite, ou supprimée si `None`.
pub fn set_value(key: &str, name: &str, value: Option<&str>) -> Result<(), String> {
    match value {
        Some(v) => set(&create(key)?, name, &RegValue::Sz(v.to_owned())),
        None => {
            // SAFETY : chaînes possédées le temps de l'appel.
            let err = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) };
            if err == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            check(name, err)
        }
    }
}
