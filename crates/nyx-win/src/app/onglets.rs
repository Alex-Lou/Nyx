//! Onglets côté application (Windows) : session restaurée au démarrage,
//! onglets en sommeil, onglets privés, « Fermé récemment » et annonce
//! « Onglet fermé — Rouvrir », suggestions de la barre d'adresse (fil
//! réseau DuckDuckGo), vue des onglets et ses vignettes.
//!
//! Toute la logique est pure et testée ailleurs (`crate::session`,
//! `crate::suggest`, `crate::overview`, `crate::private`, `crate::tabs`) ;
//! ici, seulement l'exécution sur le thread UI et les deux fils (réseau,
//! réduction des vignettes).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::time::Duration;

use nyx_core::suggest::{self as shared, Candidate, Kind as SuggestKind};
use tao::event_loop::EventLoopProxy;

use super::{App, UserEvent};
use crate::ipc::{self, Overlay};
use crate::nav::NEWTAB_URL;
use crate::overview::{self, Grid, Thumbs};
use crate::private::{self, Kind};
use crate::session::{self, ClosedTabs, Prefs, TabsOp};
use crate::suggest::{self, Dropdown};
use crate::tabs::TabId;
use crate::{content, dpapi, webview2};

/// Événement des fils des onglets.
#[derive(Debug)]
pub enum Event {
    /// Recherches proposées par DuckDuckGo pour la requête `seq`.
    Remote { seq: u32, phrases: Vec<String> },
    /// Vignette réduite de `tab` (`None` : capture impossible) ; `open_grid` :
    /// la vue des onglets attendait cette capture pour s'ouvrir.
    Thumb { tab: TabId, png: Option<Vec<u8>>, open_grid: bool },
}

/// État des onglets propre à ce module.
#[derive(Default)]
pub struct State {
    pub prefs: Prefs,
    pub closed: ClosedTabs,
    pub thumbs: Thumbs,
    pub dropdown: Dropdown,
    /// Fil d'écriture de la session (`None` tant que rien n'a été relu :
    /// rien ne peut écraser la session avant sa restauration).
    writer: Option<session::Writer>,
    /// Fil des suggestions DuckDuckGo (démarré au premier besoin).
    remote: Option<RemoteWorker>,
    /// Vue des onglets demandée, en attente de la vignette de l'actif.
    grid_pending: bool,
    /// Dernière grille envoyée au chrome.
    last_grid: Option<Grid>,
    /// Onglets déjà capturés depuis leur dernier chargement.
    captured: HashSet<TabId>,
    /// Rectangle de la liste des suggestions tel que découpé (`None` : fermée).
    last_rect: Option<(f64, f64, f64, f64)>,
}

/// Script appelant `window.nyxOnglets.<f>(value)` (JSON échappé).
fn script<T: serde::Serialize + ?Sized>(f: &str, value: &T) -> String {
    format!("window.nyxOnglets&&window.nyxOnglets.{f}({})", ipc::js_literal(value))
}

fn localappdata() -> Option<String> {
    std::env::var("LOCALAPPDATA").ok()
}

fn session_path() -> Option<PathBuf> {
    session::path(localappdata().as_deref())
}

impl App {
    // ── Démarrage : réglages, restauration ──────────────────────────────

    /// Coffre ouvert : relit les réglages des onglets, puis rouvre la
    /// session enregistrée (onglets en sommeil, seul l'actif chargé) ou,
    /// à défaut, la page d'accueil `home`.
    pub(super) fn open_initial_tabs(&mut self, home: &str) {
        if let Some(q) = self.vault.as_ref().and_then(|v| v.setting(session::PREFS_KEY).ok().flatten()) {
            self.onglets.prefs = Prefs::parse(&q);
        }
        let path = session_path();
        let snap = match (&path, self.onglets.prefs.restore) {
            (Some(p), true) => session::read(p, &dpapi::Dpapi),
            (Some(p), false) => {
                session::remove(p);
                None
            }
            (None, _) => None,
        };
        let restored = match (&path, self.onglets.prefs.restore, &snap) {
            (_, _, Some(snap)) => format!("{} onglet(s) et {} fermé(s) récemment relus", snap.tabs.len(), snap.closed.len()),
            (Some(p), true, None) if p.exists() => "fichier illisible (autre compte, autre machine ou abîmé) : ignoré".to_owned(),
            (_, true, None) => "aucune session enregistrée".to_owned(),
            (_, false, _) => "restauration désactivée, fichier supprimé".to_owned(),
        };
        crate::journal::info(crate::journal::area::SESSION, format!("Session au démarrage : {restored}"));
        if let Some(p) = path {
            self.onglets.writer = Some(session::Writer::spawn(p, dpapi::Dpapi, session::DEBOUNCE));
        }
        if let Some(snap) = snap {
            self.onglets.closed.restore(&snap.closed);
            if let Some(active) = session::restore_into(&mut self.tabs, &snap) {
                // Après un plantage, la page qui l'a provoqué n'est pas
                // rechargée d'office (sinon Nyx replante à chaque lancement) :
                // les onglets restent en sommeil, un onglet neuf s'ouvre.
                if crate::crash::previous_crashed() {
                    // « Rouvrir mes onglets » de la bulle de plantage.
                    self.crash_tab = Some(active);
                } else {
                    self.select(active);
                }
            }
        }
        if crate::crash::previous_crashed() && !self.tabs.is_empty() {
            crate::journal::avert(crate::journal::area::SESSION, "Plantage précédent : onglets restaurés en sommeil");
            // La bulle de plantage le dit (`app::messages`).
            if self.open_tab(home, true).is_err() {
                self.toast("Impossible d'ouvrir un onglet");
            }
        } else if self.tabs.active().is_none() && self.open_tab(home, true).is_err() {
            self.toast("Impossible d'ouvrir un onglet");
        }
        self.push_state();
        // Rapport du lancement précédent, si le chrome est déjà prêt.
        self.show_pending_crash();
    }

    /// Onglet en sommeil choisi : sa WebView est créée maintenant (cachée,
    /// zoom rétabli). `true` si l'onglet est éveillé (ou l'était déjà).
    pub(super) fn wake(&mut self, id: TabId) -> bool {
        let Some(asleep) = self.tabs.asleep(id).cloned() else { return self.tabs.contains(id) };
        let bounds = self.content_bounds();
        match content::build(&self.window, &mut self.context, &self.proxy, id, &asleep.url, bounds, false, false) {
            Ok(view) => {
                if (asleep.zoom - 1.0).abs() > f64::EPSILON {
                    view.set_zoom(asleep.zoom);
                }
                // `wake` ne rend la vue que si l'onglet n'est plus en sommeil.
                drop(self.tabs.wake(id, view));
                true
            }
            Err(e) => {
                crate::journal::erreur(crate::journal::area::ONGLETS, format!("Onglet {id} : réveil impossible : {e}"));
                self.toast("Impossible d'ouvrir un onglet");
                false
            }
        }
    }

    /// Enregistre la session (onglets normaux, fermés récents) si le
    /// réglage le permet ; le fil regroupe et ne réécrit rien d'identique.
    pub(super) fn save_session(&mut self) {
        if !self.onglets.prefs.restore || self.vault.is_none() {
            return;
        }
        let Some(writer) = self.onglets.writer.as_mut() else { return };
        // Plus aucune lecture du zoom dans WebView2 à chaque mise à jour du
        // chrome : c'est juste après cet appel, répété à chaque évènement
        // d'historique, que WebView2 arrêtait Nyx (0x80000003, v0.15). Le
        // zoom enregistré est celui que Nyx a posé (gardé côté Rust).
        let zoom = |v: &content::ContentView| v.zoom_level();
        let snap = session::snapshot(&self.tabs, zoom, &self.onglets.closed);
        writer.save(session::encode(&snap));
    }

    /// À chaque mise à jour du chrome : session, grille.
    pub(super) fn onglets_sync(&mut self) {
        self.save_session();
        self.push_grid();
    }

    // ── Onglets privés ──────────────────────────────────────────────────

    /// Onglet `id` privé ?
    pub(super) fn is_private(&self, id: TabId) -> bool {
        self.tabs.get(id).is_some_and(|t| t.private)
    }

    /// ⋮ › « Nouvel onglet privé » (Ctrl+Maj+N).
    pub(super) fn new_private_tab(&mut self) {
        match self.open_tab_kind(NEWTAB_URL, true, true) {
            Ok(()) => self.close_grid(),
            Err(e) if e.to_string().contains(private::UNSUPPORTED) => self.toast(private::UNSUPPORTED),
            Err(_) => self.toast("Impossible d'ouvrir un onglet privé"),
        }
    }

    // ── Fermés récemment ────────────────────────────────────────────────

    /// Avant la fermeture de `id` : retenu dans « Fermé récemment » si
    /// c'est un onglet normal qui montrait une vraie page ; vignette oubliée.
    /// `true` : l'annonce « Onglet fermé — Rouvrir » est à montrer.
    pub(super) fn remember_closed(&mut self, id: TabId) -> bool {
        self.onglets.thumbs.forget(id);
        self.onglets.captured.remove(&id);
        let Some(slot) = self.tabs.slots().find(|s| s.id() == id) else { return false };
        let (url, title, private) = (slot.url().to_string(), slot.raw_title().to_string(), slot.private());
        self.onglets.closed.push(&url, &title, !Kind::of(private).persisted())
    }

    /// Annonce « Onglet fermé — Rouvrir » (5 s, côté chrome).
    pub(super) fn announce_closed(&self) {
        let _ = self.chrome.evaluate_script("window.nyxOnglets&&window.nyxOnglets.closed()");
    }

    /// Rouvre l'onglet fermé `index` (0 = le plus récent), à droite de l'actif.
    pub(super) fn reopen_closed(&mut self, index: usize) {
        let Some(saved) = self.onglets.closed.take(index) else { return };
        let url = if saved.url.is_empty() { NEWTAB_URL.to_string() } else { saved.url };
        if self.open_tab(&url, true).is_err() {
            self.toast("Impossible d'ouvrir un onglet");
            return;
        }
        self.close_grid();
        if self.onglets.closed.is_empty() {
            let _ = self.chrome.evaluate_script("window.nyxOnglets&&window.nyxOnglets.hideClosed()");
        }
        self.push_state();
    }

    // ── Vue des onglets ─────────────────────────────────────────────────

    /// Ouvre ou ferme la grille. À l'ouverture, l'onglet actif (normal) est
    /// d'abord capturé : la grille s'ouvre à l'arrivée de sa vignette.
    pub(super) fn toggle_grid(&mut self) {
        if matches!(self.overlay, Some(Overlay::TabGrid)) {
            return self.close_grid();
        }
        if self.vault.is_none() || self.overlay.is_some() {
            return;
        }
        self.set_menu(false);
        let active = self.tabs.active().filter(|t| Kind::of(t.private).thumbnail()).map(|t| t.id);
        match active {
            // Deuxième demande pendant la capture : ouverture immédiate.
            Some(id) if !self.onglets.grid_pending => {
                self.onglets.grid_pending = true;
                self.capture_thumb(id, true);
            }
            _ => self.open_grid(),
        }
    }

    fn open_grid(&mut self) {
        self.onglets.grid_pending = false;
        if self.vault.is_none() || self.overlay.is_some() {
            return;
        }
        self.onglets.last_grid = None;
        self.set_overlay(Some(Overlay::TabGrid));
        let _ = self.chrome.focus();
    }

    /// Ferme la grille si elle est ouverte.
    pub(super) fn close_grid(&mut self) {
        self.onglets.grid_pending = false;
        if matches!(self.overlay, Some(Overlay::TabGrid)) {
            self.onglets.last_grid = None;
            self.set_overlay(None);
        }
    }

    /// Contenu de la grille, envoyé s'il a changé (grille ouverte).
    fn push_grid(&mut self) {
        if !matches!(self.overlay, Some(Overlay::TabGrid)) {
            return;
        }
        let grid = overview::grid(&self.tabs, &self.onglets.thumbs, &self.onglets.closed);
        if self.onglets.last_grid.as_ref() == Some(&grid) {
            return;
        }
        let _ = self.chrome.evaluate_script(&script("grid", &grid));
        self.onglets.last_grid = Some(grid);
    }

    /// Chargement de `tab` commencé / terminé : vignette prise une fois
    /// par chargement, onglet normal visible seulement (jamais en privé).
    pub(super) fn on_tab_load(&mut self, tab: TabId, loading: bool) {
        if loading {
            self.onglets.captured.remove(&tab);
            return;
        }
        // Plus de capture automatique à chaque fin de chargement (suspecte
        // d'un plantage sur PC) : l'aperçu de l'onglet affiché est pris à
        // l'ouverture de la vue des onglets seulement.
        let _ = tab;
    }

    /// Capture puis réduit (fil dédié) la vignette de `tab`.
    fn capture_thumb(&self, tab: TabId, open_grid: bool) {
        let Some(t) = self.tabs.get(tab) else { return };
        let proxy = self.proxy.clone();
        webview2::capture_preview(&t.view, move |png| {
            // Rappel COM : aucune panique ne doit le traverser (arrêt net).
            let send = move |png: Option<Vec<u8>>| {
                let _ = proxy.send_event(UserEvent::Onglets(Event::Thumb { tab, png, open_grid }));
            };
            match png {
                None => send(None),
                Some(png) => {
                    let spawned = std::thread::Builder::new().name("nyx-vignette".into()).spawn({
                        let send = send.clone();
                        move || send(downscale(&png))
                    });
                    if spawned.is_err() {
                        send(None);
                    }
                }
            }
        });
    }

    // ── Suggestions ─────────────────────────────────────────────────────

    /// Texte tapé : suggestions locales tout de suite, DuckDuckGo ensuite
    /// (réglage activé, onglet normal, texte admis).
    pub(super) fn on_suggest(&mut self, text: &str, seq: u32, left: u32, width: u32) {
        let private = self.tabs.active().is_some_and(|t| t.private);
        let remote_ok = Kind::of(private).remote_suggestions(self.onglets.prefs.remote);
        let query = self.onglets.dropdown.query(seq, text, left, width, remote_ok);
        if let (Some(q), Some(vault)) = (&query, &self.vault) {
            let bookmarks = vault.search_bookmarks_limited(&q.text, shared::CANDIDATES).unwrap_or_default();
            let visited = vault.search_history_grouped(&q.text, shared::CANDIDATES).unwrap_or_default();
            let mut cands: Vec<Candidate> = Vec::with_capacity(bookmarks.len() + visited.len());
            cands.extend(bookmarks.iter().map(|b| Candidate { url: &b.url, title: &b.title, kind: SuggestKind::Bookmark, visits: 0 }));
            cands.extend(visited.iter().map(|h| Candidate { url: &h.url, title: &h.title, kind: SuggestKind::History, visits: h.visits }));
            let rows = suggest::local_rows(&q.text, &cands, q.local_limit);
            self.onglets.dropdown.set_local(q.seq, rows);
        }
        if let Some(Some(text)) = query.map(|q| q.remote) {
            let proxy = self.proxy.clone();
            self.onglets.remote.get_or_insert_with(|| RemoteWorker::spawn(proxy)).ask(seq, text);
        } else if let Some(worker) = &self.onglets.remote {
            // Rien à demander : toute réponse en cours est périmée.
            worker.forget(seq);
        }
        self.refresh_dropdown();
    }

    /// Liste fermée côté chrome (Échap, perte du focus, choix fait).
    pub(super) fn on_suggest_close(&mut self) {
        self.onglets.dropdown.close();
        if let Some(worker) = &self.onglets.remote {
            worker.forget(self.onglets.dropdown.seq().wrapping_add(1));
        }
        if self.onglets.last_rect.take().is_some() {
            self.layout();
        }
    }

    /// Lignes envoyées au chrome ; chrome agrandi (découpé) si la liste
    /// s'ouvre, rétabli si elle se ferme.
    fn refresh_dropdown(&mut self) {
        let _ = self.chrome.evaluate_script(&script("suggestions", &self.onglets.dropdown.view()));
        // Découpe refaite seulement si le rectangle de la liste change.
        let rect = self.onglets.dropdown.rect(self.window_size().width, crate::chrome::HEIGHT);
        if rect != self.onglets.last_rect {
            self.onglets.last_rect = rect;
            self.layout();
        }
    }

    // ── Événements, menu, réglages ──────────────────────────────────────

    pub(super) fn on_onglets_event(&mut self, event: Event) {
        match event {
            Event::Remote { seq, phrases } => {
                if self.onglets.dropdown.set_remote(seq, phrases) {
                    self.refresh_dropdown();
                }
            }
            Event::Thumb { tab, png, open_grid } => {
                // Onglet fermé ou devenu… privé entre-temps : rien gardé.
                if let Some(png) = png.filter(|_| self.tabs.get(tab).is_some_and(|t| Kind::of(t.private).thumbnail())) {
                    self.onglets.thumbs.put(tab, png);
                }
                if open_grid && self.onglets.grid_pending {
                    self.open_grid();
                } else {
                    self.push_grid();
                }
            }
        }
    }

    /// Paramètres › Onglets.
    pub(super) fn on_tabs_op(&mut self, op: TabsOp) {
        op.apply(&mut self.onglets.prefs);
        if let Some(vault) = &self.vault {
            let _ = vault.set_setting(session::PREFS_KEY, &self.onglets.prefs.to_query());
        }
        match op {
            TabsOp::Restore(false) => {
                if let Some(w) = self.onglets.writer.as_mut() {
                    w.discard();
                }
            }
            TabsOp::Restore(true) => self.save_session(),
            TabsOp::Remote(_) => {}
        }
    }

    /// Lignes des onglets des Paramètres : rouvrir au démarrage
    /// (Navigation), suggestions DuckDuckGo (Confidentialité).
    pub(super) fn onglets_rows(&self) -> (String, String) {
        (session::restore_row(self.onglets.prefs), session::remote_row(self.onglets.prefs))
    }
}

/// PNG de capture → vignette PNG réduite (fil dédié ; `None` si illisible).
fn downscale(png: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?;
    let (w, scaled, h) = overview::thumb_size(img.width(), img.height())?;
    let small = img.resize_exact(w, scaled, image::imageops::FilterType::Triangle).crop_imm(0, 0, w, h).into_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(small).write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

// ── Fil réseau des suggestions DuckDuckGo ───────────────────────────────

/// Délai total d'une requête (connexion comprise).
const REMOTE_TIMEOUT: Duration = Duration::from_millis(1500);

/// Fil unique : seule la requête la plus récente part ; une réponse
/// arrivée après une requête plus récente (ou une fermeture) est jetée.
struct RemoteWorker {
    tx: Sender<(u32, String)>,
    /// Numéro de la requête en cours (les autres sont périmées).
    latest: Arc<AtomicU32>,
}

impl RemoteWorker {
    fn spawn(proxy: EventLoopProxy<UserEvent>) -> Self {
        let (tx, rx) = mpsc::channel::<(u32, String)>();
        let latest = Arc::new(AtomicU32::new(0));
        let current = latest.clone();
        let _ = std::thread::Builder::new().name("nyx-suggest-net".into()).spawn(move || {
            // Sans cookie (ureq sans magasin de cookies), sans redirection,
            // HTTPS seulement, en-tête User-Agent générique, délai court.
            let agent = ureq::Agent::config_builder()
                .https_only(true)
                .max_redirects(0)
                .user_agent("Nyx")
                .timeout_global(Some(REMOTE_TIMEOUT))
                .build()
                .new_agent();
            while let Ok(mut job) = rx.recv() {
                // Requêtes accumulées : seule la dernière compte.
                while let Ok(next) = rx.try_recv() {
                    job = next;
                }
                let (seq, text) = job;
                if current.load(Ordering::SeqCst) != seq {
                    continue;
                }
                let Some(url) = shared::remote_url(&text) else { continue };
                let body = agent
                    .get(&url)
                    .header("Accept", "application/json")
                    .call()
                    .and_then(|mut r| r.body_mut().with_config().limit(shared::MAX_REMOTE_BYTES as u64).read_to_string());
                let phrases = body.map(|b| shared::parse_remote(&b, &text, suggest::MAX_ROWS)).unwrap_or_default();
                if current.load(Ordering::SeqCst) == seq {
                    let _ = proxy.send_event(UserEvent::Onglets(Event::Remote { seq, phrases }));
                }
            }
        });
        Self { tx, latest }
    }

    fn ask(&self, seq: u32, text: String) {
        self.latest.store(seq, Ordering::SeqCst);
        let _ = self.tx.send((seq, text));
    }

    /// Toute requête autre que `seq` (à venir) devient périmée.
    fn forget(&self, seq: u32) {
        self.latest.store(seq, Ordering::SeqCst);
    }
}
