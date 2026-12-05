//! Arguments de la ligne de commande.
//!
//! - (rien) : fenêtre d'installation ;
//! - `--uninstall` : fenêtre de désinstallation (écran 5), lancée par
//!   « Applications installées » (`UninstallString`) ;
//! - `--silent` : sans fenêtre (installation avec les options par défaut,
//!   ou désinstallation qui garde les données) ;
//! - `--temp-copy` (interne) : cette instance est la copie temporaire de
//!   l'installateur, lancée pour pouvoir supprimer le dossier d'installation.

/// Ce que fait cette instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Install,
    Uninstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Args {
    pub mode: Mode,
    pub silent: bool,
    pub temp_copy: bool,
}

/// Arguments reconnus (insensibles à la casse, `/` accepté comme `--`).
pub fn parse<I, S>(args: I) -> Result<Args, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut out = Args { mode: Mode::Install, silent: false, temp_copy: false };
    for arg in args {
        let raw = arg.as_ref().trim();
        let norm = raw.trim_start_matches("--").trim_start_matches('/').to_ascii_lowercase();
        match norm.as_str() {
            "uninstall" => out.mode = Mode::Uninstall,
            "silent" | "s" | "verysilent" => out.silent = true,
            "temp-copy" => out.temp_copy = true,
            "" => {}
            _ => return Err(format!("Argument inconnu : {raw}\n\nUsage : Nyx-Setup.exe [--uninstall] [--silent]")),
        }
    }
    Ok(out)
}

/// Arguments de la copie temporaire (désinstallation).
pub fn temp_copy_args(silent: bool) -> Vec<&'static str> {
    let mut v = vec!["--uninstall", "--temp-copy"];
    if silent {
        v.push("--silent");
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defauts_et_variantes() {
        let none: [&str; 0] = [];
        assert_eq!(parse(none), Ok(Args { mode: Mode::Install, silent: false, temp_copy: false }));
        assert_eq!(parse(["--silent"]).map(|a| (a.mode, a.silent)), Ok((Mode::Install, true)));
        assert_eq!(parse(["/VERYSILENT"]).map(|a| a.silent), Ok(true));
        let u = parse(["--uninstall", "--silent"]).expect("ok");
        assert_eq!((u.mode, u.silent, u.temp_copy), (Mode::Uninstall, true, false));
        assert_eq!(parse(["/Uninstall"]).map(|a| a.mode), Ok(Mode::Uninstall));
        assert!(parse(["--nimporte"]).unwrap_err().contains("--nimporte"));
    }

    #[test]
    fn copie_temporaire() {
        let a = parse(temp_copy_args(true)).expect("ok");
        assert_eq!((a.mode, a.silent, a.temp_copy), (Mode::Uninstall, true, true));
        assert!(!parse(temp_copy_args(false)).expect("ok").silent);
    }
}
