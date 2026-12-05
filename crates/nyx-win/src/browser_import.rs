//! Réglages › « Importer depuis un autre navigateur » — logique pure
//! (testée partout avec de vrais coffres SQLCipher et de faux profils).
//!
//! Un écran : les navigateurs détectés (`nyx_core::import::browsers`), avec
//! pour chacun des cases Favoris / Historique / Mots de passe. Puis :
//! 1. favoris et historique, une tâche après l'autre, un pas par événement
//!    de la boucle UI (barre par tâche, Annuler entre deux pas). Les bases
//!    sont lues sur une copie temporaire supprimée aussitôt
//!    (`vault::foreign`) ; jamais les cookies ni les identifiants ;
//! 2. mots de passe : pour chaque navigateur coché, un guide (étapes
//!    numérotées, « Ouvrir <navigateur> » sur sa page des mots de passe),
//!    puis le fichier CSV exporté (sélecteur ou glisser-déposer) importé par
//!    lots via [`crate::pw_import::Job`] ; résumé et suppression sûre du
//!    fichier proposée ;
//! 3. résumé final.
//!
//! Les identifiants des navigateurs et des profils viennent de l'interface :
//! ils ne désignent qu'un élément de la liste détectée (jamais un chemin).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use nyx_core::import::browsers::{self, Detected, Engine, Roots};
use nyx_core::import::{chrome, firefox};
use nyx_core::state::bookmarks::{self, Bookmarks};
use serde::{Deserialize, Serialize};
use vault::Vault;

use crate::pw_import::{Job, PwStage, PwView};

/// Visites lues par profil : le coffre n'en garde de toute façon que 5 000
/// (les plus récentes, cf. `vault::history`).
pub const HISTORY_LIMIT: usize = 5000;
/// Visites insérées par pas (une transaction).
pub const HISTORY_BATCH: usize = 500;
/// Identifiant du pseudo-navigateur « Autre gestionnaire » (CSV seul).
pub const OTHER_ID: &str = "other";

/// Racines Windows (variables d'environnement).
pub fn env_roots() -> Roots {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    Roots {
        local: var("LOCALAPPDATA"),
        roaming: var("APPDATA"),
        program_files: var("ProgramFiles"),
        program_files_x86: var("ProgramFiles(x86)"),
    }
}

// ── Messages de l'interface ─────────────────────────────────────────────

/// Choix d'un navigateur à l'écran de départ.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Choice {
    /// Identifiant du catalogue, ou [`OTHER_ID`].
    pub browser: String,
    /// Rang du profil dans la liste détectée.
    #[serde(default)]
    pub profile: usize,
    #[serde(default)]
    pub bookmarks: bool,
    #[serde(default)]
    pub history: bool,
    #[serde(default)]
    pub passwords: bool,
}

/// Bouton de l'écran (`{"cmd":"browserImport","action":"…"}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// Lancer l'import des éléments cochés (`items`).
    Start,
    /// Arrêter entre deux pas (favoris/historique, ou lots de mots de passe).
    Cancel,
    /// Mots de passe : « Ouvrir <navigateur> » sur sa page des mots de passe.
    Open,
    /// Mots de passe : « Choisir le fichier CSV ».
    Pick,
    /// Mots de passe : passer ce navigateur.
    Skip,
    /// Mots de passe : navigateur suivant (ou résumé final).
    Next,
    /// Mots de passe : supprimer le fichier exporté (confirmation).
    Delete,
    DeleteConfirmed,
    /// Retour au résumé du fichier (suppression refusée).
    Back,
}

// ── État ────────────────────────────────────────────────────────────────

/// Étape de l'écran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    Choose,
    /// Favoris et historique en cours.
    Running,
    /// Guide + import d'un fichier de mots de passe.
    Passwords,
    Summary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskKind {
    Bookmarks,
    History,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum TaskState {
    Pending,
    Running {
        #[serde(rename = "perMille")]
        per_mille: u32,
    },
    Done { count: usize },
    Failed { error: String },
    Cancelled,
}

#[derive(Debug)]
struct Task {
    browser: usize,
    profile: usize,
    kind: TaskKind,
    state: TaskState,
    /// Historique lu, en attente d'insertion (par lots).
    pending: Vec<(String, String, i64)>,
    read: usize,
    added: usize,
}

/// Cible d'un guide « Mots de passe ».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Browser(usize),
    Other,
}

#[derive(Debug)]
struct Guide {
    target: Target,
    stage: PwStage,
    job: Option<Job>,
    error: String,
}

/// Bilan des mots de passe d'un navigateur (résumé final).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PwResult {
    pub browser: String,
    /// `None` : étape passée.
    pub summary: Option<String>,
}

/// Session ouverte (écran affiché ou import en cours).
#[derive(Debug)]
pub struct Session {
    detected: Vec<Detected>,
    stage: Stage,
    tasks: Vec<Task>,
    cancel: bool,
    queue: VecDeque<Target>,
    guide: Option<Guide>,
    results: Vec<PwResult>,
    /// Un fichier est glissé au-dessus de la fenêtre.
    pub dragging: bool,
}

// ── Vue (sérialisée vers le chrome ; aucun secret) ──────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserView {
    pub id: String,
    pub name: String,
    pub initial: String,
    pub color: String,
    /// Exécutable trouvé (« Ouvrir » possible).
    pub installed: bool,
    pub profiles: Vec<ProfileView>,
    /// Export CSV des mots de passe possible.
    pub passwords: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView {
    pub label: String,
    pub bookmarks: bool,
    pub history: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskView {
    pub browser: String,
    pub initial: String,
    pub color: String,
    pub kind: TaskKind,
    pub profile: String,
    #[serde(flatten)]
    pub state: TaskState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuideView {
    pub browser: String,
    pub initial: String,
    pub color: String,
    pub steps: Vec<String>,
    /// Libellé du bouton « Ouvrir … » (vide : pas de bouton).
    pub open: String,
    /// Rang (1…) sur `count` navigateurs à traiter.
    pub index: usize,
    pub count: usize,
    pub stage: PwStage,
    pub view: PwView,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub stage: Stage,
    pub browsers: Vec<BrowserView>,
    pub tasks: Vec<TaskView>,
    /// Avancement global des tâches, 0..=1000.
    pub per_mille: u32,
    pub cancelling: bool,
    pub guide: Option<GuideView>,
    pub results: Vec<PwResult>,
    pub dragging: bool,
}

impl Session {
    pub fn new(detected: Vec<Detected>) -> Self {
        Self {
            detected,
            stage: Stage::Choose,
            tasks: Vec::new(),
            cancel: false,
            queue: VecDeque::new(),
            guide: None,
            results: Vec::new(),
            dragging: false,
        }
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    fn browser_index(&self, id: &str) -> Option<usize> {
        self.detected.iter().position(|d| d.kind.id == id)
    }

    /// Lance l'import des éléments cochés. Erreur (texte affiché) si rien
    /// d'utilisable n'est coché.
    pub fn start(&mut self, items: &[Choice]) -> Result<(), String> {
        if self.stage != Stage::Choose {
            return Err("Un import est déjà en cours".into());
        }
        let mut tasks = Vec::new();
        let mut queue = VecDeque::new();
        for c in items {
            if c.browser == OTHER_ID {
                if c.passwords && !queue.contains(&Target::Other) {
                    queue.push_back(Target::Other);
                }
                continue;
            }
            let Some(b) = self.browser_index(&c.browser) else { continue };
            let d = &self.detected[b];
            if let Some(p) = d.profiles.get(c.profile) {
                for (on, kind, has) in [
                    (c.bookmarks, TaskKind::Bookmarks, p.bookmarks.is_some()),
                    (c.history, TaskKind::History, p.history.is_some()),
                ] {
                    let dup = tasks.iter().any(|t: &Task| t.browser == b && t.profile == c.profile && t.kind == kind);
                    if on && has && !dup {
                        tasks.push(Task {
                            browser: b,
                            profile: c.profile,
                            kind,
                            state: TaskState::Pending,
                            pending: Vec::new(),
                            read: 0,
                            added: 0,
                        });
                    }
                }
            }
            if c.passwords && d.kind.passwords_url.is_some() && !queue.contains(&Target::Browser(b)) {
                queue.push_back(Target::Browser(b));
            }
        }
        if tasks.is_empty() && queue.is_empty() {
            return Err("Cochez au moins un élément à importer".into());
        }
        self.tasks = tasks;
        self.queue = queue;
        self.cancel = false;
        self.stage = Stage::Running;
        self.advance();
        Ok(())
    }

    /// Plus aucune tâche à faire : guide suivant, ou résumé.
    fn advance(&mut self) {
        if self.stage == Stage::Running && self.tasks.iter().any(|t| matches!(t.state, TaskState::Pending | TaskState::Running { .. })) {
            return;
        }
        match self.queue.pop_front() {
            Some(target) => {
                self.guide = Some(Guide { target, stage: PwStage::Choose, job: None, error: String::new() });
                self.stage = Stage::Passwords;
            }
            None => {
                self.guide = None;
                self.stage = Stage::Summary;
            }
        }
    }

    /// Reste-t-il un pas à faire sans intervention (tâche ou lot) ?
    pub fn is_busy(&self) -> bool {
        match self.stage {
            Stage::Running => true,
            Stage::Passwords => self.guide.as_ref().is_some_and(|g| g.job.as_ref().is_some_and(Job::is_running)),
            _ => false,
        }
    }

    pub fn request_cancel(&mut self) {
        match self.stage {
            Stage::Running => self.cancel = true,
            Stage::Passwords => {
                if let Some(job) = self.guide.as_mut().and_then(|g| g.job.as_mut()) {
                    job.request_cancel();
                }
            }
            _ => {}
        }
    }

    /// Un pas : la tâche en cours avance (lecture, ou un lot d'insertion),
    /// ou le lot de mots de passe suivant. Rend `true` s'il en reste.
    pub fn step(&mut self, bm: &Bookmarks, vault: &Vault) -> bool {
        match self.stage {
            Stage::Running => {
                self.step_task(bm, vault);
                self.advance();
            }
            Stage::Passwords => {
                if let Some(g) = &mut self.guide {
                    if let Some(job) = &mut g.job {
                        match job.step(vault) {
                            Ok(true) => {}
                            Ok(false) => g.stage = PwStage::Done,
                            Err(e) => {
                                job.request_cancel();
                                g.stage = PwStage::Done;
                                g.error = e;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        self.is_busy()
    }

    fn step_task(&mut self, bm: &Bookmarks, vault: &Vault) {
        let cancel = self.cancel;
        let Some(i) = self.tasks.iter().position(|t| matches!(t.state, TaskState::Pending | TaskState::Running { .. })) else {
            return;
        };
        if cancel {
            // « Annuler » arrête tout : pas de guide des mots de passe ensuite.
            self.queue.clear();
            for t in self.tasks.iter_mut().skip(i) {
                if matches!(t.state, TaskState::Pending | TaskState::Running { .. }) {
                    t.pending.clear();
                    t.state = TaskState::Cancelled;
                }
            }
            return;
        }
        let d = &self.detected[self.tasks[i].browser];
        let (engine, profile) = (d.kind.engine, &d.profiles[self.tasks[i].profile]);
        let task = &mut self.tasks[i];
        match (task.kind, &task.state) {
            (TaskKind::Bookmarks, _) => {
                let path = profile.bookmarks.clone().unwrap_or_default();
                task.state = match import_bookmarks(engine, &path, bm, vault) {
                    Ok(count) => TaskState::Done { count },
                    Err(error) => TaskState::Failed { error },
                };
            }
            (TaskKind::History, TaskState::Pending) => {
                let path = profile.history.clone().unwrap_or_default();
                match read_history(engine, &path) {
                    Ok(rows) => {
                        task.read = rows.len();
                        task.pending = rows;
                        // Insérées dans l'ordre du plus ancien au plus récent.
                        task.pending.reverse();
                        task.state = TaskState::Running { per_mille: 0 };
                        if task.pending.is_empty() {
                            task.state = TaskState::Done { count: 0 };
                        }
                    }
                    Err(error) => task.state = TaskState::Failed { error },
                }
            }
            (TaskKind::History, _) => {
                let n = task.pending.len().min(HISTORY_BATCH);
                let batch: Vec<_> = task.pending.drain(..n).collect();
                match vault.import_history(&batch) {
                    Ok(added) => {
                        task.added += added;
                        let done = task.read - task.pending.len();
                        task.state = if task.pending.is_empty() {
                            TaskState::Done { count: task.added }
                        } else {
                            TaskState::Running { per_mille: (done * 1000 / task.read.max(1)) as u32 }
                        };
                    }
                    Err(e) => {
                        task.pending.clear();
                        task.state = TaskState::Failed { error: format!("écriture dans le coffre impossible : {e:#}") };
                    }
                }
            }
        }
    }

    // ── Mots de passe ───────────────────────────────────────────────────

    fn guide_kind(&self) -> Option<&'static browsers::BrowserKind> {
        match self.guide.as_ref()?.target {
            Target::Browser(b) => Some(self.detected[b].kind),
            Target::Other => None,
        }
    }

    /// Le guide attend-il un fichier (choix, ou « un autre fichier ») ?
    pub fn wants_file(&self) -> bool {
        self.stage == Stage::Passwords
            && self.guide.as_ref().is_some_and(|g| matches!(g.stage, PwStage::Choose | PwStage::Done) && !self.is_busy())
    }

    /// Fichier choisi ou déposé. Rend `true` si l'import démarre.
    pub fn open_file(&mut self, path: PathBuf) -> bool {
        if !self.wants_file() {
            return false;
        }
        let Some(g) = &mut self.guide else { return false };
        match Job::open(path) {
            Ok(job) => {
                g.job = Some(job);
                g.stage = PwStage::Running;
                g.error.clear();
                true
            }
            Err(e) => {
                g.error = e;
                false
            }
        }
    }

    /// Exécutable et page des mots de passe du navigateur guidé.
    pub fn open_command(&self) -> Option<(PathBuf, &'static str)> {
        let Target::Browser(b) = self.guide.as_ref()?.target else { return None };
        let d = &self.detected[b];
        Some((d.exe.clone()?, d.kind.passwords_url?))
    }

    /// Passer au navigateur suivant (bilan noté), ou au résumé.
    pub fn next(&mut self) {
        if self.stage != Stage::Passwords || self.is_busy() {
            return;
        }
        let Some(g) = self.guide.take() else { return };
        let browser = self.guide_name(g.target);
        let summary = g.job.as_ref().map(Job::summary);
        self.results.push(PwResult { browser, summary });
        self.advance();
    }

    fn guide_name(&self, target: Target) -> String {
        match target {
            Target::Browser(b) => self.detected[b].kind.name.to_string(),
            Target::Other => "Autre gestionnaire".to_string(),
        }
    }

    pub fn ask_delete(&mut self) {
        if let Some(g) = &mut self.guide {
            if g.stage == PwStage::Done && g.job.as_ref().is_some_and(|j| !j.view().deleted) {
                g.stage = PwStage::ConfirmDelete;
            }
        }
    }

    pub fn back(&mut self) {
        if let Some(g) = &mut self.guide {
            if g.stage == PwStage::ConfirmDelete {
                g.stage = PwStage::Done;
            }
        }
    }

    /// Suppression confirmée. Rend `true` si le fichier a été supprimé.
    pub fn delete_confirmed(&mut self) -> bool {
        let Some(g) = &mut self.guide else { return false };
        if g.stage != PwStage::ConfirmDelete {
            return false;
        }
        g.stage = PwStage::Done;
        let Some(job) = &mut g.job else { return false };
        match job.delete_file() {
            Ok(()) => true,
            Err(e) => {
                g.error = e;
                false
            }
        }
    }

    pub fn set_error(&mut self, error: String) {
        if let Some(g) = &mut self.guide {
            g.error = error;
        }
    }

    // ── Vue ─────────────────────────────────────────────────────────────

    pub fn view(&self) -> View {
        let browsers = self
            .detected
            .iter()
            .map(|d| BrowserView {
                id: d.kind.id.to_string(),
                name: d.kind.name.to_string(),
                initial: d.kind.initial.to_string(),
                color: d.kind.color.to_string(),
                installed: d.exe.is_some(),
                profiles: d
                    .profiles
                    .iter()
                    .map(|p| ProfileView {
                        label: p.label.clone(),
                        bookmarks: p.bookmarks.is_some(),
                        history: p.history.is_some(),
                    })
                    .collect(),
                passwords: d.kind.passwords_url.is_some(),
            })
            .collect();
        let tasks: Vec<TaskView> = self
            .tasks
            .iter()
            .map(|t| {
                let d = &self.detected[t.browser];
                TaskView {
                    browser: d.kind.name.to_string(),
                    initial: d.kind.initial.to_string(),
                    color: d.kind.color.to_string(),
                    kind: t.kind,
                    profile: d.profiles[t.profile].label.clone(),
                    state: t.state.clone(),
                }
            })
            .collect();
        let per_mille = if tasks.is_empty() {
            1000
        } else {
            let sum: u32 = tasks
                .iter()
                .map(|t| match t.state {
                    TaskState::Pending => 0,
                    TaskState::Running { per_mille } => per_mille,
                    _ => 1000,
                })
                .sum();
            sum / tasks.len() as u32
        };
        let total = self.results.len() + usize::from(self.guide.is_some()) + self.queue.len();
        let guide = self.guide.as_ref().map(|g| {
            let kind = self.guide_kind();
            let can_open = matches!(g.target, Target::Browser(b) if self.detected[b].exe.is_some())
                && kind.is_some_and(|k| k.passwords_url.is_some());
            GuideView {
                browser: self.guide_name(g.target),
                initial: kind.map_or("…", |k| k.initial).to_string(),
                color: kind.map_or("#8a8f9e", |k| k.color).to_string(),
                steps: kind.map_or(browsers::OTHER_STEPS, |k| k.steps).iter().map(|s| s.to_string()).collect(),
                open: if can_open { format!("Ouvrir {}", self.guide_name(g.target)) } else { String::new() },
                index: self.results.len() + 1,
                count: total,
                stage: g.stage,
                view: g.job.as_ref().map(Job::view).unwrap_or_default(),
                error: g.error.clone(),
            }
        });
        View {
            stage: self.stage,
            browsers,
            tasks,
            per_mille,
            cancelling: self.cancel && self.stage == Stage::Running,
            guide,
            results: self.results.clone(),
            dragging: self.dragging,
        }
    }

    /// Résumé en une phrase (toast de fin).
    pub fn summary_text(&self) -> String {
        let count = |k: TaskKind| -> usize {
            self.tasks
                .iter()
                .filter(|t| t.kind == k)
                .map(|t| if let TaskState::Done { count } = t.state { count } else { 0 })
                .sum()
        };
        let mut parts = Vec::new();
        if self.tasks.iter().any(|t| t.kind == TaskKind::Bookmarks) {
            parts.push(format!("{} favoris", count(TaskKind::Bookmarks)));
        }
        if self.tasks.iter().any(|t| t.kind == TaskKind::History) {
            parts.push(format!("{} pages d'historique", count(TaskKind::History)));
        }
        let pw = self.results.iter().filter(|r| r.summary.is_some()).count();
        if pw > 0 {
            parts.push(format!("mots de passe de {pw} navigateur{}", if pw > 1 { "s" } else { "" }));
        }
        if parts.is_empty() { "Import terminé".into() } else { format!("Import terminé : {}", parts.join(", ")) }
    }
}

/// Favoris d'un profil → store mémoire (dédoublonné par URL) → coffre.
/// Rend le nombre de favoris ajoutés.
fn import_bookmarks(engine: Engine, path: &Path, bm: &Bookmarks, vault: &Vault) -> Result<usize, String> {
    let found = match engine {
        Engine::Chromium => {
            let len = std::fs::metadata(path).map_err(|e| format!("favoris illisibles : {e}"))?.len();
            if len > 64 * 1024 * 1024 {
                return Err("fichier des favoris trop volumineux".into());
            }
            let json = std::fs::read_to_string(path).map_err(|e| format!("favoris illisibles : {e}"))?;
            chrome::parse_bookmarks_json(&json)
        }
        Engine::Firefox => {
            let rows = vault::foreign::read_firefox_bookmarks(path)
                .map_err(|e| format!("marque-pages illisibles : {e:#}"))?;
            let items: Vec<firefox::PlacesItem> = rows
                .into_iter()
                .map(|r| firefox::PlacesItem {
                    id: r.id,
                    parent: r.parent,
                    kind: r.kind,
                    position: r.position,
                    title: r.title,
                    url: r.url,
                    guid: r.guid,
                })
                .collect();
            firefox::bookmarks_from_places(&items)
        }
    };
    // Le coffre fait foi (synchronisation) : relu avant d'ajouter.
    crate::store::load_bookmarks(bm, vault);
    let added = found.into_iter().filter(|b| bookmarks::add_in(bm, b.url.clone(), b.title.clone(), b.folder.clone())).count();
    if added > 0 {
        crate::store::persist_bookmarks(bm, vault);
    }
    Ok(added)
}

/// Historique d'un profil : `(url, titre, secondes Unix)`, navigables seuls.
fn read_history(engine: Engine, path: &Path) -> Result<Vec<(String, String, i64)>, String> {
    let (rows, to_unix): (_, fn(i64) -> Option<i64>) = match engine {
        Engine::Chromium => (vault::foreign::read_chromium_history(path, HISTORY_LIMIT), chrome::chrome_time_to_unix),
        Engine::Firefox => (vault::foreign::read_firefox_history(path, HISTORY_LIMIT), firefox::firefox_time_to_unix),
    };
    let rows = rows.map_err(|e| format!("historique illisible : {e:#}"))?;
    Ok(rows
        .into_iter()
        .filter(|(url, _, _)| nyx_core::url::is_navigable(url))
        .filter_map(|(url, title, t)| Some((url, title, to_unix(t)?)))
        .collect())
}

/// Import demandé par l'installateur (`nyx_core::setup_request`) : pour
/// chaque navigateur demandé ET détecté, son premier profil, favoris,
/// historique et guide des mots de passe. Les autres identifiants sont
/// ignorés (navigateur désinstallé entre-temps, identifiant inconnu).
pub fn setup_choices(ids: &[String], detected: &[Detected]) -> Vec<Choice> {
    ids.iter()
        .filter(|id| detected.iter().any(|d| d.kind.id == id.as_str()))
        .map(|id| Choice { browser: id.clone(), profile: 0, bookmarks: true, history: true, passwords: true })
        .collect()
}

/// Navigateurs détectés pour la section Réglages (pastilles).
pub fn settings_chips(detected: &[Detected]) -> String {
    use nyx_core::url::html_escape;
    if detected.is_empty() {
        return "<span class=\"none\">Aucun navigateur détecté — l'import d'un fichier CSV reste possible</span>".into();
    }
    detected
        .iter()
        .map(|d| {
            format!(
                "<span class=\"bchip\" title=\"{n}\"><span class=\"bdot\" style=\"background:{c}\">{i}</span>{n}</span>",
                n = html_escape(d.kind.name),
                c = html_escape(d.kind.color),
                i = html_escape(d.kind.initial)
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_core::import::browsers::{detect, Roots};

    /// Faux profils sur disque (racines Windows simulées).
    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("nyx_win_bimport_{}_{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).expect("dir");
            Self(d)
        }
        fn path(&self, rel: &str) -> PathBuf {
            rel.split('/').fold(self.0.clone(), |p, s| p.join(s))
        }
        fn file(&self, rel: &str, body: &[u8]) -> PathBuf {
            let p = self.path(rel);
            std::fs::create_dir_all(p.parent().expect("parent")).expect("dir");
            std::fs::write(&p, body).expect("write");
            p
        }
        fn roots(&self) -> Roots {
            Roots {
                local: Some(self.path("Local")),
                roaming: Some(self.path("Roaming")),
                program_files: Some(self.path("PF")),
                program_files_x86: None,
            }
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Chrome (favoris JSON + historique SQLite) et Firefox (places.sqlite).
    fn fixture(t: &Tmp) {
        t.file(
            "Local/Google/Chrome/User Data/Default/Bookmarks",
            br#"{"roots":{"bookmark_bar":{"type":"folder","children":[
                {"type":"url","name":"Rust","url":"https://rust-lang.org/"},
                {"type":"url","name":"MDN","url":"https://developer.mozilla.org/"}]}}}"#,
        );
        let hist = t.path("Local/Google/Chrome/User Data/Default/History");
        let c = rusqlite::Connection::open(&hist).expect("history");
        c.execute_batch("CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, last_visit_time INTEGER);")
            .expect("schema");
        for i in 0..1200 {
            c.execute(
                "INSERT INTO urls (url, title, last_visit_time) VALUES (?1, ?2, ?3)",
                rusqlite::params![format!("https://h{i}.example/"), format!("Page {i}"), 13_300_000_000_000_000i64 + i],
            )
            .expect("row");
        }
        drop(c);
        t.file("PF/Google/Chrome/Application/chrome.exe", b"");
        t.file(
            "Roaming/Mozilla/Firefox/profiles.ini",
            b"[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/x.default-release\nDefault=1\n",
        );
        let places = t.path("Roaming/Mozilla/Firefox/Profiles/x.default-release/places.sqlite");
        std::fs::create_dir_all(places.parent().expect("parent")).expect("dir");
        rusqlite::Connection::open(&places)
            .expect("places")
            .execute_batch(
                "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT,
                   hidden INTEGER NOT NULL DEFAULT 0, last_visit_date INTEGER);
                 CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER,
                   parent INTEGER, position INTEGER, title TEXT, guid TEXT);
                 INSERT INTO moz_places VALUES (1, 'https://www.mozilla.org/', 'Mozilla', 0, 1700000000000000),
                   (2, 'https://rust-lang.org/', 'Rust', 0, 1700000001000000);
                 INSERT INTO moz_bookmarks VALUES (1, 2, NULL, 0, 0, '', 'root________'),
                   (3, 2, NULL, 1, 0, 'toolbar', 'toolbar_____'),
                   (10, 1, 1, 3, 0, 'Mozilla', 'a'), (11, 1, 2, 3, 1, 'Rust', 'b');",
            )
            .expect("places schema");
    }

    fn choice(browser: &str, b: bool, h: bool, p: bool) -> Choice {
        Choice { browser: browser.into(), profile: 0, bookmarks: b, history: h, passwords: p }
    }

    fn run(s: &mut Session, bm: &Bookmarks, vault: &Vault) -> usize {
        let mut steps = 0;
        while s.step(bm, vault) {
            steps += 1;
            assert!(steps < 1000, "boucle");
        }
        steps
    }

    #[test]
    fn installer_request_starts_detected_browsers_only() {
        let t = Tmp::new("setup");
        fixture(&t);
        let detected = detect(&t.roots());
        let req = nyx_core::setup_request::Request::parse("import=edge,firefox,chrome\n");
        let items = setup_choices(&req.import, &detected);
        assert_eq!(items, [choice("firefox", true, true, true), choice("chrome", true, true, true)]);
        assert!(setup_choices(&["edge".into()], &detected).is_empty(), "Edge absent");
        let vault = Vault::open(&t.path("v.db"), "pw").expect("vault");
        let bm = bookmarks::new();
        let mut s = Session::new(detected);
        s.start(&items).expect("start");
        run(&mut s, &bm, &vault);
        assert_eq!(s.view().tasks.len(), 4);
        assert_eq!(s.stage(), Stage::Passwords, "guide des mots de passe ensuite");
    }

    #[test]
    fn full_flow_bookmarks_history_and_passwords() {
        let t = Tmp::new("flow");
        fixture(&t);
        let vault = Vault::open(&t.path("v.db"), "pw").expect("vault");
        let bm = bookmarks::new();
        let mut s = Session::new(detect(&t.roots()));
        let v = s.view();
        assert_eq!(v.stage, Stage::Choose);
        let ids: Vec<&str> = v.browsers.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["chrome", "firefox"]);
        assert!(v.browsers[0].installed && !v.browsers[1].installed);

        assert!(s.start(&[]).is_err());
        assert!(s.start(&[choice("netscape", true, true, true)]).is_err(), "inconnu ignoré");
        s.start(&[choice("chrome", true, true, true), choice("firefox", true, true, false), choice(OTHER_ID, true, true, true)])
            .expect("start");
        assert_eq!(s.view().tasks.len(), 4);
        assert!(s.start(&[choice("chrome", true, false, false)]).is_err(), "déjà en cours");

        // Pas à pas : favoris Chrome, historique Chrome (lecture + 3 lots).
        assert!(s.step(&bm, &vault));
        assert_eq!(s.view().tasks[0].state, TaskState::Done { count: 2 });
        s.step(&bm, &vault);
        assert_eq!(s.view().tasks[1].state, TaskState::Running { per_mille: 0 });
        s.step(&bm, &vault);
        assert_eq!(s.view().tasks[1].state, TaskState::Running { per_mille: 416 });
        run(&mut s, &bm, &vault);
        let v = s.view();
        assert_eq!(v.tasks[1].state, TaskState::Done { count: 1200 });
        assert_eq!(v.tasks[2].state, TaskState::Done { count: 1 }, "Rust déjà importé depuis Chrome");
        assert_eq!(v.tasks[3].state, TaskState::Done { count: 2 });
        assert_eq!(v.per_mille, 1000);
        assert_eq!(bm.borrow().len(), 3);
        assert_eq!(vault.list_bookmarks().expect("bm").len(), 3, "persisté au coffre");
        assert!(vault.recent_history(10).expect("h").iter().any(|h| h.url == "https://www.mozilla.org/"));

        // Mots de passe : guide Chrome (1/2), puis « Autre » (2/2).
        assert_eq!(v.stage, Stage::Passwords);
        let g = v.guide.expect("guide");
        assert_eq!((g.browser.as_str(), g.index, g.count, g.open.as_str()), ("Chrome", 1, 2, "Ouvrir Chrome"));
        assert!(g.steps[0].contains("chrome://password-manager/settings"));
        let (exe, url) = s.open_command().expect("open");
        assert!(exe.ends_with("chrome.exe") && url == "chrome://password-manager/settings");
        assert!(s.wants_file());

        assert!(!s.open_file(t.path("absent.csv")));
        assert!(s.view().guide.expect("g").error.starts_with("Fichier illisible"));
        let csv = t.file("Downloads/Chrome Passwords.csv", b"name,url,username,password,note\r\nx,https://a.example/,u,p1,\r\n");
        assert!(s.open_file(csv.clone()));
        assert!(s.is_busy() && !s.wants_file());
        run(&mut s, &bm, &vault);
        let g = s.view().guide.expect("g");
        assert_eq!((g.stage, g.view.imported, g.error.as_str()), (PwStage::Done, 1, ""));
        s.ask_delete();
        assert_eq!(s.view().guide.expect("g").stage, PwStage::ConfirmDelete);
        s.back();
        s.ask_delete();
        assert!(s.delete_confirmed());
        assert!(!csv.exists());
        s.next();

        let g = s.view().guide.expect("autre");
        assert_eq!((g.browser.as_str(), g.index, g.count, g.open.as_str()), ("Autre gestionnaire", 2, 2, ""));
        assert!(s.open_command().is_none());
        s.next(); // passé
        let v = s.view();
        assert_eq!(v.stage, Stage::Summary);
        assert_eq!(v.results.len(), 2);
        assert!(v.results[0].summary.as_deref() == Some("1 importé") && v.results[1].summary.is_none());
        assert_eq!(s.summary_text(), "Import terminé : 3 favoris, 1202 pages d'historique, mots de passe de 1 navigateur");
    }

    #[test]
    fn cancel_and_failures() {
        let t = Tmp::new("cancel");
        fixture(&t);
        // Base d'historique corrompue : tâche en échec, les autres continuent.
        t.file("Local/Google/Chrome/User Data/Default/History", b"pas du SQLite");
        let vault = Vault::open(&t.path("v.db"), "pw").expect("vault");
        let bm = bookmarks::new();
        let mut s = Session::new(detect(&t.roots()));
        s.start(&[choice("chrome", true, true, true), choice("firefox", true, true, false)]).expect("start");
        s.step(&bm, &vault);
        s.step(&bm, &vault);
        assert!(matches!(s.view().tasks[1].state, TaskState::Failed { .. }));
        s.request_cancel();
        assert!(s.view().cancelling);
        assert!(!s.step(&bm, &vault));
        let v = s.view();
        assert_eq!(v.stage, Stage::Summary);
        assert_eq!((v.tasks[2].state.clone(), v.tasks[3].state.clone()), (TaskState::Cancelled, TaskState::Cancelled));
        // Les vues ne transportent ni chemin ni secret.
        let json = serde_json::to_string(&v).expect("json");
        assert!(!json.contains(&t.0.to_string_lossy().into_owned()));
    }

    #[test]
    fn messages_and_chips() {
        let a: Action = serde_json::from_str("\"deleteConfirmed\"").expect("action");
        assert_eq!(a, Action::DeleteConfirmed);
        assert!(serde_json::from_str::<Action>("\"rm\"").is_err());
        let c: Choice = serde_json::from_str(r#"{"browser":"edge","profile":1,"history":true}"#).expect("choice");
        assert_eq!(c, Choice { browser: "edge".into(), profile: 1, bookmarks: false, history: true, passwords: false });
        assert!(serde_json::from_str::<Choice>(r#"{"browser":"edge","path":"C:\\x"}"#).is_err());
        assert!(settings_chips(&[]).contains("Aucun navigateur"));
        let t = Tmp::new("chips");
        fixture(&t);
        let html = settings_chips(&detect(&t.roots()));
        assert!(html.contains(">C</span>Chrome") && html.contains("Firefox"), "{html}");
        let v = serde_json::to_value(Session::new(Vec::new()).view()).expect("view");
        assert_eq!(v["stage"], "choose");
        assert!(v.get("perMille").is_some() && v["guide"].is_null());
        // Forme lue par import.js (et le banc tests/chrome/import.mjs).
        let task = TaskView {
            browser: "Chrome".into(),
            initial: "C".into(),
            color: "#4285f4".into(),
            kind: TaskKind::History,
            profile: "Profil principal".into(),
            state: TaskState::Running { per_mille: 416 },
        };
        assert_eq!(
            serde_json::to_value(&task).expect("task"),
            serde_json::json!({"browser":"Chrome","initial":"C","color":"#4285f4","kind":"history",
                "profile":"Profil principal","state":"running","perMille":416})
        );
        let failed = serde_json::to_value(TaskState::Failed { error: "x".into() }).expect("failed");
        assert_eq!(failed, serde_json::json!({"state":"failed","error":"x"}));
        assert_eq!(serde_json::to_value(TaskState::Done { count: 3 }).expect("done")["count"], 3);
    }
}
