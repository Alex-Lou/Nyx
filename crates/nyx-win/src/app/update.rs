//! Mises à jour intégrées côté application (Windows) : threads réseau
//! (manifeste signé, téléchargement en flux), bandeau, remplacement de
//! l'exe et relance. Toute décision de confiance vient de `nyx_update` ;
//! le modèle (étapes, chemins, échange de l'exe) de `crate::update`.
//!
//! Rien n'est fait — aucun appel réseau — si aucune clé publique n'est
//! compilée (`nyx_update::embedded_key()` = `None`).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nyx_core::sec_log::{self, Level};
use nyx_update::{Asset, Manifest, PublicKey};
use tao::event_loop::EventLoopProxy;

use super::{App, UserEvent};
use crate::update::{self, Event, Stage, SwapError, UpdateCmd, UpdateOp};

/// En-tête User-Agent générique (aucune donnée sur l'utilisateur).
const USER_AGENT: &str = "Nyx-Updater";

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub(super) fn current_version() -> String {
    nyx_update::build_version().map(|v| v.tag()).unwrap_or_default()
}

/// Client HTTPS seulement (redirections GitHub → stockage des fichiers
/// comprises), délais bornés, proxy système des variables d'environnement.
fn agent(global: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(5)
        .user_agent(USER_AGENT)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .timeout_global(Some(global))
        .build()
        .new_agent()
}

/// Manifeste + signature (tailles plafonnées), vérifiés par `nyx_update`.
fn fetch_manifest(key: &PublicKey, current: &str) -> Result<Option<Manifest>, String> {
    let agent = agent(Duration::from_secs(60));
    let get = |url: &str, limit: usize| -> Result<Vec<u8>, String> {
        agent
            .get(url)
            .call()
            .and_then(|mut r| r.body_mut().with_config().limit(limit as u64).read_to_vec())
            .map_err(|e| format!("serveur de mises à jour injoignable ({e})"))
    };
    let manifest = get(nyx_update::MANIFEST_URL, nyx_update::MAX_MANIFEST_BYTES)?;
    let sig = get(nyx_update::SIGNATURE_URL, nyx_update::MAX_SIGNATURE_BYTES)?;
    let sig = String::from_utf8(sig).map_err(|_| nyx_update::Error::SignatureEncoding.to_string())?;
    nyx_update::check(&manifest, &sig, key, current).map_err(|e| {
        sec_log::emit(Level::Warn, &format!("mise à jour refusée : {e}"));
        e.to_string()
    })
}

/// Télécharge vers `dest` (via `dest.part`) en vérifiant au fil de l'eau :
/// jamais plus que la taille annoncée, empreinte comparée à la fin. Le
/// fichier final n'existe que s'il est conforme.
fn download(asset: &Asset, dest: &Path, proxy: &EventLoopProxy<UserEvent>) -> Result<(), String> {
    let part = dest.with_extension("part");
    let result = download_to(asset, &part, proxy).and_then(|()| {
        std::fs::rename(&part, dest).map_err(|e| format!("enregistrement impossible : {e}"))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn download_to(asset: &Asset, part: &Path, proxy: &EventLoopProxy<UserEvent>) -> Result<(), String> {
    if let Some(dir) = part.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("dossier de téléchargement : {e}"))?;
    }
    let mut response = agent(Duration::from_secs(60 * 60))
        .get(&asset.url)
        .call()
        .map_err(|e| format!("téléchargement impossible ({e})"))?;
    let mut reader = response.body_mut().with_config().limit(asset.size.saturating_add(1)).reader();
    let mut file = std::fs::File::create(part).map_err(|e| format!("écriture impossible : {e}"))?;
    let mut hasher = nyx_update::StreamHasher::new(asset);
    let mut buf = vec![0u8; 64 * 1024];
    let mut shown = 0u8;
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("téléchargement interrompu ({e})")),
        };
        hasher.update(&buf[..n]).map_err(|e| e.to_string())?;
        file.write_all(&buf[..n]).map_err(|e| format!("écriture impossible : {e}"))?;
        let pct = update::percent(hasher.len(), asset.size);
        if pct != shown {
            shown = pct;
            let _ = proxy.send_event(UserEvent::Update(Event::Progress(pct)));
        }
    }
    file.sync_all().map_err(|e| format!("écriture impossible : {e}"))?;
    drop(file);
    hasher.finish(asset).map_err(|e| {
        sec_log::emit(Level::Warn, &format!("téléchargement de mise à jour rejeté : {e}"));
        e.to_string()
    })
}

fn update_dir() -> Option<PathBuf> {
    update::update_dir(std::env::var("LOCALAPPDATA").ok().as_deref())
}

/// Au démarrage : supprime `Nyx.old.exe` (l'ancienne instance peut mettre
/// un instant à se terminer : quelques essais) et le dossier de
/// téléchargement. Thread dédié, jamais bloquant.
pub fn cleanup_previous() {
    let Ok(exe) = std::env::current_exe() else { return };
    let _ = std::thread::Builder::new().name("nyx-update-cleanup".into()).spawn(move || {
        let dir = update_dir();
        for _ in 0..10 {
            if update::cleanup(&exe, dir.as_deref()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// Relance l'exe (désormais la nouvelle version) avec les mêmes arguments.
pub fn relaunch() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn();
    }
}

impl App {
    /// Coffre ouvert : vérification automatique si activée, clé compilée et
    /// dernière vérification réussie il y a plus de 24 h.
    pub(super) fn start_updates(&mut self) {
        let Some(vault) = &self.vault else { return };
        if !nyx_update::enabled() {
            return;
        }
        let auto = update::auto_enabled(vault.setting(update::AUTO_KEY).ok().flatten().as_deref());
        self.updater.last_check =
            vault.setting(update::LAST_KEY).ok().flatten().and_then(|s| s.trim().parse().ok());
        // Automatique : vérifiée à chaque lancement (un seul petit fichier
        // signé).
        if auto {
            self.check_updates(false);
        }
    }

    fn check_updates(&mut self, manual: bool) {
        let Some(key) = nyx_update::embedded_key() else { return };
        if self.updater.busy() || matches!(self.updater.stage, Stage::Ready(..)) {
            return;
        }
        self.updater.stage = Stage::Checking { manual };
        let proxy = self.proxy.clone();
        let current = current_version();
        let spawned = std::thread::Builder::new().name("nyx-update-check".into()).spawn(move || {
            let result = fetch_manifest(&key, &current);
            let _ = proxy.send_event(UserEvent::Update(Event::Checked { manual, result }));
        });
        if spawned.is_err() {
            self.updater.stage = Stage::Idle;
        }
    }

    fn start_download(&mut self) {
        let manifest = match &self.updater.stage {
            Stage::Available(m) | Stage::Failed(m, _) => m.clone(),
            _ => return,
        };
        let Some(dest) = update_dir().and_then(|d| update::download_path(&d, &manifest)) else {
            self.updater.stage = Stage::Failed(manifest, "dossier LOCALAPPDATA introuvable".into());
            return self.after_update_change();
        };
        let asset = manifest.windows.clone();
        self.updater.stage = Stage::Downloading(manifest, 0);
        let proxy = self.proxy.clone();
        let spawned = std::thread::Builder::new().name("nyx-update-download".into()).spawn(move || {
            let result = download(&asset, &dest, &proxy).map(|()| dest);
            let _ = proxy.send_event(UserEvent::Update(Event::Downloaded(result)));
        });
        if spawned.is_err() {
            if let Stage::Downloading(m, _) = std::mem::take(&mut self.updater.stage) {
                self.updater.stage = Stage::Failed(m, "téléchargement impossible".into());
            }
        }
        self.after_update_change();
    }

    pub(super) fn on_update_event(&mut self, event: Event) {
        match event {
            Event::Checked { manual, result } => {
                match result {
                    Ok(found) => {
                        let now = now_secs();
                        self.updater.last_check = Some(now);
                        if let Some(vault) = &self.vault {
                            let _ = vault.set_setting(update::LAST_KEY, &now.to_string());
                        }
                        match &found {
                            Some(m) => crate::journal::info(crate::journal::area::MISES_A_JOUR, format!("Vérification : {} disponible", m.version)),
                            None => crate::journal::info(crate::journal::area::MISES_A_JOUR, format!("Vérification : à jour ({})", current_version())),
                        }
                        match found {
                            Some(m) => {
                                self.updater.stage = Stage::Available(m);
                                // Automatique : téléchargée, vérifiée et posée
                                // en silence ; rien à cliquer.
                                if self.update_auto() {
                                    self.updater.dismissed = true;
                                    return self.start_download();
                                }
                                if let Some(m) = self.updater.manifest() {
                                    self.toast(&format!("Nyx {} est disponible", m.version));
                                }
                            }
                            None => {
                                self.updater.stage = Stage::Idle;
                                if manual {
                                    self.toast(&format!("Nyx est à jour ({})", current_version()));
                                }
                            }
                        }
                    }
                    Err(message) => {
                        crate::journal::avert(crate::journal::area::MISES_A_JOUR, format!("Vérification impossible : {message}"));
                        self.updater.stage = Stage::Idle;
                        if manual {
                            self.toast_error("Impossible de vérifier les mises à jour pour l'instant. Réessaie plus tard.", &message);
                        }
                    }
                }
            }
            Event::Progress(pct) => {
                if let Stage::Downloading(_, p) = &mut self.updater.stage {
                    *p = pct;
                }
                // Pas de rechargement des Paramètres à chaque pour-cent.
                return self.push_state();
            }
            Event::Downloaded(result) => {
                let Stage::Downloading(m, _) = std::mem::take(&mut self.updater.stage) else { return };
                match &result {
                    Ok(_) => crate::journal::info(crate::journal::area::MISES_A_JOUR, format!("Nyx {} téléchargé et vérifié", m.version)),
                    Err(e) => crate::journal::erreur(crate::journal::area::MISES_A_JOUR, format!("Téléchargement de {} en échec : {e}", m.version)),
                }
                let auto = self.updater.dismissed && self.update_auto();
                self.updater.stage = match result {
                    Ok(path) => Stage::Ready(m, path),
                    Err(e) => Stage::Failed(m, e),
                };
                if auto && matches!(self.updater.stage, Stage::Ready(..)) {
                    self.apply_silently();
                }
                self.updater.dismissed = false;
            }
        }
        self.after_update_change();
    }

    /// Bandeau / chrome à jour ; Paramètres ouverts → rechargés.
    fn after_update_change(&mut self) {
        self.layout();
        self.push_state();
        if let Some(tab) = self.tabs.active() {
            if tab.url.starts_with(crate::nav::SETTINGS_URL) {
                let _ = tab.view.reload();
            }
        }
    }

    /// Bouton du bandeau. `false` = quitter (redémarrage sur la nouvelle version).
    pub(super) fn on_update_cmd(&mut self, cmd: UpdateCmd) -> bool {
        match cmd {
            UpdateCmd::Install => self.start_download(),
            UpdateCmd::Later => {
                self.updater.dismissed = true;
                self.layout();
                self.push_state();
            }
            UpdateCmd::Restart => return !self.install_and_restart(),
        }
        true
    }

    /// Entrée « Mettre à jour Nyx » du menu ⋮ : bandeau ré-affiché, et
    /// téléchargement lancé s'il n'a pas commencé.
    pub(super) fn on_update_menu(&mut self) {
        self.updater.dismissed = false;
        match self.updater.stage {
            Stage::Available(_) | Stage::Failed(..) => self.start_download(),
            _ => self.after_update_change(),
        }
    }

    pub(super) fn on_update_op(&mut self, op: UpdateOp) {
        match op {
            UpdateOp::Check => {
                if nyx_update::enabled() {
                    self.check_updates(true);
                    self.after_update_change();
                }
            }
            UpdateOp::Install => self.on_update_menu(),
            UpdateOp::Auto(on) => {
                if let Some(vault) = &self.vault {
                    let _ = vault.set_setting(update::AUTO_KEY, if on { "1" } else { "0" });
                }
            }
        }
    }

    /// Remplace l'exe par la version vérifiée. `true` : fait, Nyx doit se
    /// fermer puis se relancer. Dossier non modifiable → explication +
    /// page de téléchargement.
    /// Mise à jour automatique : l'exe est remplacé tout de suite sur le
    /// disque (Windows autorise le renommage d'un exe en cours d'exécution).
    /// Nyx continue normalement ; le prochain lancement est la nouvelle
    /// version. Échec → bandeau classique, rien n'est perdu.
    fn apply_silently(&mut self) {
        let Stage::Ready(m, path) = &self.updater.stage else { return };
        let (manifest, path) = (m.clone(), path.clone());
        let Ok(exe) = std::env::current_exe() else { return };
        match update::swap_exe(&exe, &path, &manifest.windows) {
            Ok(()) => {
                crate::journal::info(
                    crate::journal::area::MISES_A_JOUR,
                    format!("Nyx {} installé en arrière-plan (actif au prochain lancement)", manifest.version),
                );
                let _ = std::fs::remove_file(&path);
                self.updater.applied = true;
                self.toast(&format!("Nyx {} est installé : il sera utilisé au prochain lancement", manifest.version));
            }
            Err(e) => {
                crate::journal::avert(
                    crate::journal::area::MISES_A_JOUR,
                    format!("Installation automatique de {} impossible : {e}", manifest.version),
                );
            }
        }
    }

    fn install_and_restart(&mut self) -> bool {
        if self.updater.applied {
            self.restart = true;
            return true;
        }
        let Stage::Ready(m, path) = &self.updater.stage else { return false };
        let (manifest, path) = (m.clone(), path.clone());
        let Ok(exe) = std::env::current_exe() else { return false };
        let swapped = update::swap_exe(&exe, &path, &manifest.windows);
        match &swapped {
            Ok(()) => crate::journal::info(crate::journal::area::MISES_A_JOUR, format!("Installation de {} : redémarrage", manifest.version)),
            Err(e) => crate::journal::erreur(crate::journal::area::MISES_A_JOUR, format!("Installation de {} impossible : {e}", manifest.version)),
        }
        match swapped {
            Ok(()) => {
                self.restart = true;
                true
            }
            Err(SwapError::NotWritable) => {
                self.updater.stage = Stage::Failed(
                    manifest,
                    "Le dossier de Nyx n'est pas modifiable : téléchargez la nouvelle version depuis la page officielle."
                        .into(),
                );
                self.after_update_change();
                if self.open_tab(nyx_update::DOWNLOAD_PAGE, true).is_err() {
                    self.toast("Impossible d'ouvrir un onglet");
                }
                false
            }
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                self.updater.stage = Stage::Failed(manifest, e.to_string());
                self.after_update_change();
                false
            }
        }
    }

    /// Vérification automatique des mises à jour (réglage du coffre).
    pub(super) fn update_auto(&self) -> bool {
        self.vault
            .as_ref()
            .is_none_or(|v| update::auto_enabled(v.setting(update::AUTO_KEY).ok().flatten().as_deref()))
    }

    /// Section « Mises à jour » des Paramètres.
    pub(super) fn updates_html(&self) -> String {
        let last = self.updater.last_check.and_then(|s| {
            let secs = i64::try_from(s).ok()?;
            let utc = chrono::DateTime::from_timestamp(secs, 0)?;
            Some(utc.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string())
        });
        update::section_html(&self.updater, nyx_update::enabled(), self.update_auto(), last.as_deref())
    }
}
