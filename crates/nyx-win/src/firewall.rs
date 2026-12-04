//! Dépannage réseau des « Appareils liés » : profil du réseau Windows
//! (« Public » = connexions entrantes bloquées) et règle de pare-feu pour
//! Nyx.
//!
//! Ajouter une règle au pare-feu Windows exige les droits administrateur.
//! Nyx ne s'élève JAMAIS en silence : le bouton « Autoriser Nyx dans le
//! pare-feu » lance `netsh` avec le verbe `runas`, Windows affiche alors son
//! invite de contrôle de compte (UAC) et l'utilisateur décide. Sans droits
//! administrateur, [`MANUAL_STEPS`] donne le chemin exact dans Windows.
//!
//! La règle est la plus étroite possible : entrée, CE programme seulement,
//! réseaux privés seulement (jamais publics).

use std::path::Path;

/// Nom de la règle de pare-feu (affiché dans « Pare-feu Windows »).
pub const RULE_NAME: &str = "Nyx - appareils liés (réseaux privés)";

/// Chemin exact, sans droits administrateur particuliers.
pub const MANUAL_STEPS: &str = "Sécurité Windows › Pare-feu et protection du réseau › \
Autoriser une application via le pare-feu › Modifier les paramètres › cochez Nyx dans la colonne « Privé » \
(« Autoriser une autre application… » s'il n'est pas dans la liste).";

/// Chemin pour passer le réseau en profil « Privé ».
pub const PRIVATE_PROFILE_STEPS: &str =
    "Paramètres Windows › Réseau et Internet › Wi-Fi (ou Ethernet) › Propriétés › Type de profil réseau › Privé.";

/// Arguments de `netsh` pour la règle (pur, testé). Le chemin est mis entre
/// guillemets ; un chemin contenant un guillemet est refusé (`None`).
pub fn netsh_args(exe: &Path) -> Option<String> {
    let exe = exe.to_str()?;
    if exe.is_empty() || exe.contains('"') {
        return None;
    }
    Some(format!(
        "advfirewall firewall add rule name=\"{RULE_NAME}\" dir=in action=allow program=\"{exe}\" \
         enable=yes profile=private"
    ))
}

/// Issue de la demande d'autorisation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllowOutcome {
    /// `netsh` lancé avec l'accord de l'utilisateur (invite UAC acceptée).
    Launched,
    /// Invite UAC refusée, ou impossible : instructions manuelles.
    Refused,
}

/// Le réseau actif de ce PC est-il en profil « Public » ? `None` : inconnu
/// (hors Windows, ou interrogation impossible).
#[cfg(windows)]
pub fn public_network() -> Option<bool> {
    imp::public_network()
}

#[cfg(not(windows))]
pub fn public_network() -> Option<bool> {
    None
}

/// Demande à Windows d'ajouter la règle (invite UAC visible). Appelé sur
/// le thread UI, à la demande explicite de l'utilisateur.
#[cfg(windows)]
pub fn request_allow() -> AllowOutcome {
    let Some(args) = std::env::current_exe().ok().and_then(|exe| netsh_args(&exe)) else {
        return AllowOutcome::Refused;
    };
    imp::run_elevated("netsh.exe", &args)
}

#[cfg(not(windows))]
pub fn request_allow() -> AllowOutcome {
    AllowOutcome::Refused
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    //! SÛRETÉ : COM initialisé (et équilibré) par appel ; interfaces COM =
    //! pointeurs intelligents libérés à la sortie ; chaînes UTF-16 terminées
    //! par un zéro, vivantes pendant l'appel.

    use super::AllowOutcome;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Networking::NetworkListManager::{
        INetwork, INetworkListManager, NetworkListManager, NLM_ENUM_NETWORK_CONNECTED, NLM_NETWORK_CATEGORY_PUBLIC,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    pub fn public_network() -> Option<bool> {
        // SAFETY : initialisation COM équilibrée ci-dessous.
        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let result = query();
        if init.is_ok() {
            // SAFETY : équilibre le CoInitializeEx réussi.
            unsafe { CoUninitialize() };
        }
        result
    }

    fn query() -> Option<bool> {
        // SAFETY : appels COM documentés, résultats vérifiés.
        unsafe {
            let nlm: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
            let networks = nlm.GetNetworks(NLM_ENUM_NETWORK_CONNECTED).ok()?;
            let mut any = false;
            loop {
                let mut slot: [Option<INetwork>; 1] = [None];
                let mut fetched = 0u32;
                if networks.Next(&mut slot, Some(&mut fetched)).is_err() || fetched == 0 {
                    break;
                }
                let Some(net) = slot[0].take() else { break };
                any = true;
                if net.GetCategory().ok() == Some(NLM_NETWORK_CATEGORY_PUBLIC) {
                    return Some(true);
                }
            }
            any.then_some(false)
        }
    }

    pub fn run_elevated(file: &str, args: &str) -> AllowOutcome {
        let (verb, file, args) = (HSTRING::from("runas"), HSTRING::from(file), HSTRING::from(args));
        // SAFETY : chaînes HSTRING vivantes pendant l'appel ; Windows
        // affiche l'invite UAC, rend > 32 si le programme est lancé.
        let r = unsafe { ShellExecuteW(None, &verb, &file, &args, PCWSTR::null(), SW_HIDE) };
        if r.0 as usize > 32 {
            AllowOutcome::Launched
        } else {
            AllowOutcome::Refused
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn regle_etroite_programme_reseaux_prives() {
        let args = netsh_args(&PathBuf::from(r"C:\Program Files\Nyx\nyx.exe")).unwrap();
        assert!(args.starts_with("advfirewall firewall add rule "));
        assert!(args.contains(r#"program="C:\Program Files\Nyx\nyx.exe""#));
        assert!(args.contains("dir=in") && args.contains("action=allow"));
        assert!(args.contains("profile=private") && !args.contains("public") && !args.contains("any"));
        assert!(netsh_args(&PathBuf::from("C:\\a\"b.exe")).is_none(), "guillemet refusé");
        assert!(netsh_args(&PathBuf::new()).is_none());
        assert!(MANUAL_STEPS.contains("Privé") && PRIVATE_PROFILE_STEPS.contains("Type de profil réseau"));
    }

    #[test]
    fn hors_windows_rien_ne_se_lance() {
        if cfg!(not(windows)) {
            assert_eq!(request_allow(), AllowOutcome::Refused);
            assert_eq!(public_network(), None);
        }
    }
}
