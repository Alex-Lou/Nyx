//! Protocole chrome (JS) ↔ Rust — pur, testé sur l'hôte.
//!
//! Entrant : `window.ipc.postMessage(JSON)` depuis la barre d'outils,
//! désérialisé en [`ChromeMsg`] (enum fermé ; champs inconnus refusés pour
//! les commandes à paramètres, ignorés pour les commandes nues).
//! Sortant : un [`ChromeState`] sérialisé en JSON et injecté via
//! `evaluate_script` — jamais de concaténation de chaînes non échappées.
//!
//! Les passphrases n'arrivent QUE par ce canal (origine `nyxui` vérifiée par
//! `app::build_chrome`), dans des [`Secret`] jamais affichés ni journalisés.

use nyx_core::security::MasterOp;
use serde::{Deserialize, Serialize};

use crate::menu::{MenuCmd, MenuView};
use crate::pw_import::{PwAction, PwStage, PwView};
use crate::secret::Secret;
use crate::tabs::TabId;
use crate::update::{Banner, UpdateCmd};

/// Taille max d'un message chrome : une barre d'adresse n'a aucune raison
/// d'envoyer plus. Au-delà, le message est ignoré.
pub const MAX_MESSAGE_LEN: usize = 16 * 1024;

/// Commande envoyée par le chrome.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase", deny_unknown_fields)]
pub enum ChromeMsg {
    /// Le chrome est chargé : renvoyer l'état complet.
    Ready,
    /// Saisie de la barre d'adresse (URL ou recherche).
    Navigate { text: String },
    Back,
    Forward,
    Reload,
    Stop,
    Home,
    NewTab,
    CloseTab { id: TabId },
    SelectTab { id: TabId },
    /// Ouvre la page des téléchargements de Nyx (`telechargements`).
    Downloads,
    /// Animation d'ouverture terminée (fondu fini, contexte WebGL rendu) :
    /// le chrome peut reprendre sa hauteur.
    SplashDone,
    /// Étoile : ajoute / retire la page courante des favoris.
    ToggleBookmark,
    /// Réponse à la question affichée (enregistrer un mot de passe, site
    /// dangereux, dialogue d'une page). `value` : saisie d'un `prompt()`
    /// ou identifiant demandé par un site ; `secret` : son mot de passe.
    #[serde(rename_all = "camelCase")]
    PromptAnswer {
        id: u32,
        yes: bool,
        #[serde(default)]
        value: Option<String>,
        #[serde(default)]
        secret: Secret,
    },
    /// Déverrouillage par le mot de passe principal.
    Unlock { passphrase: Secret },
    /// Création du coffre (premier lancement). `master` faux : « Plus tard »,
    /// clé d'appareil (DPAPI), `passphrase`/`confirm` ignorés. Import
    /// optionnel de la capsule avec SA passphrase (vide = clé d'appareil de
    /// la capsule, si lisible).
    #[serde(rename_all = "camelCase")]
    Create {
        #[serde(default)]
        master: bool,
        #[serde(default)]
        passphrase: Secret,
        #[serde(default)]
        confirm: Secret,
        #[serde(default)]
        import_capsule: bool,
        #[serde(default)]
        capsule_passphrase: Secret,
    },
    /// Import de la capsule depuis les réglages (coffre déjà ouvert).
    ImportCapsule { passphrase: Secret },
    /// Réglages : définir un mot de passe principal (clé d'appareil → mot de passe).
    SetMaster { passphrase: Secret, confirm: Secret },
    /// Réglages : changer le mot de passe principal.
    ChangeMaster { old: Secret, passphrase: Secret, confirm: Secret },
    /// Réglages : retirer le mot de passe principal (`passphrase` = l'actuel).
    RemoveMaster { passphrase: Secret },
    /// Sonder à nouveau la capsule (après `wsl -d NyxCapsule -e true`).
    RetryCapsule,
    /// Fermer le panneau ouvert (import, mot de passe, appairage — qui est
    /// alors annulé —, confirmation de retrait).
    CloseOverlay,
    /// Confirmation du retrait d'un appareil lié (panneau `revoke`).
    ConfirmRevoke { id: String },
    /// Quitter Nyx (écran de déverrouillage).
    Quit,
    /// Menu ⋮ ouvert / fermé (Échap, clic à côté, perte du focus).
    Menu { open: bool },
    /// Entrée du menu ⋮ choisie.
    MenuItem { item: MenuCmd },
    /// Bouton du bandeau de mise à jour.
    Update { action: UpdateCmd },
    /// Panneau d'import des mots de passe (fichier CSV).
    PwImport { action: PwAction },
    // ── Import depuis un autre navigateur (`app::browser_import`) ───────
    /// Bouton de l'écran ; `items` : éléments cochés (action `start`).
    BrowserImport {
        action: crate::browser_import::Action,
        #[serde(default)]
        items: Vec<crate::browser_import::Choice>,
    },
    // ────────────────────────────────────────────────────────────────────
    /// Sauvegarde du coffre : phrase de passe (export : + confirmation).
    BackupPassphrase {
        passphrase: Secret,
        #[serde(default)]
        confirm: Secret,
    },
    // ── Onglets : privés, vue d'ensemble, fermés récemment, suggestions
    // (`app::onglets`) ──────────────────────────────────────────────────
    /// ⋮ › « Nouvel onglet privé » (Ctrl+Maj+N).
    NewPrivateTab,
    /// Vue des onglets (grille) : ouvrir / fermer (Ctrl+Maj+A).
    TabGrid,
    /// Rouvrir l'onglet fermé `index` (0 = le plus récent ; Ctrl+Maj+T).
    ReopenClosed { index: u32 },
    /// Texte de la barre d'adresse à compléter (`seq` : numéro de la
    /// requête, les réponses plus anciennes sont ignorées ; `left`/`width` :
    /// position du champ, px CSS, pour la liste déroulante).
    Suggest { text: String, seq: u32, left: u32, width: u32 },
    /// Liste des suggestions fermée (Échap, perte du focus, choix fait).
    SuggestClose,
    // ── NyxGuard : bouclier de la barre d'adresse (`app::guard`) ─────────
    /// Bulle du bouclier ouverte / fermée (`left` : position du bouclier, px CSS).
    Shield {
        open: bool,
        #[serde(default)]
        left: u32,
    },
    /// Commande de la bulle.
    ShieldAction { action: crate::bouclier::ShieldCmd },
    // ── Messages de Nyx : bulles (`messages`, `app::messages`) ───────────
    /// Zone occupée par une bulle (px CSS) : `full` = bulle modale sur
    /// toute la fenêtre ; rien (tout à zéro) = plus aucune bulle.
    Bubble {
        #[serde(default)]
        full: bool,
        #[serde(default)]
        x: u32,
        #[serde(default)]
        y: u32,
        #[serde(default)]
        w: u32,
        #[serde(default)]
        h: u32,
    },
    /// Bulle de plantage : « Rouvrir mes onglets » (réveille l'onglet actif d'avant).
    CrashReopen,
    // ── Menu du clic droit (`ctxmenu`, `app::ctxmenu`) ──────────────────
    /// Entrée choisie dans le menu `id`.
    CtxItem { id: u32, item: crate::ctxmenu::CtxCmd },
    /// Menu fermé sans choix (Échap, clic à côté).
    CtxClose,
    // ── Recherche dans la page (`app::recherche`) ───────────────────────
    /// Texte cherché (vide : surlignage retiré).
    Find { text: String },
    /// Résultat suivant (`forward`) ou précédent.
    FindStep { forward: bool },
    /// Barre de recherche fermée (Échap, ✕).
    FindClose,
}

impl ChromeMsg {
    /// Désérialise un message brut. `None` si trop long, mal formé ou inconnu
    /// — jamais de panique sur une entrée JS.
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.len() > MAX_MESSAGE_LEN {
            return None;
        }
        serde_json::from_str(raw).ok()
    }

    /// Commandes acceptées tant que le coffre est verrouillé.
    pub fn allowed_while_locked(&self) -> bool {
        matches!(
            self,
            Self::Ready | Self::Unlock { .. } | Self::Create { .. } | Self::RetryCapsule | Self::Quit | Self::Bubble { .. }
        )
    }
}

/// Onglet tel qu'affiché dans la barre d'onglets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabView {
    pub id: TabId,
    pub title: String,
    pub active: bool,
    pub loading: bool,
    /// Onglet privé (teinte, masque).
    pub private: bool,
}

/// Question affichée sous la barre (jamais le mot de passe lui-même) :
/// bouton principal `yes`, bouton secondaire `no` (absent : un seul
/// bouton, p. ex. « OK » d'une alerte), champ de saisie `input` (valeur
/// initiale) pour un `prompt()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PromptView {
    pub id: u32,
    pub text: String,
    pub yes: std::borrow::Cow<'static, str>,
    pub no: Option<std::borrow::Cow<'static, str>>,
    pub input: Option<String>,
    /// Identifiant + mot de passe demandés par un site (authentification
    /// HTTP) : deux champs, le mot de passe revient dans `secret`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub login: bool,
}

impl PromptView {
    /// Question Oui / Non.
    pub fn yes_no(id: u32, text: String) -> Self {
        Self { id, text, yes: "Oui".into(), no: Some("Non".into()), input: None, login: false }
    }
}

/// Barre de recherche dans la page (à la place de celle d'Edge) : `id`
/// change à chaque ouverture (le champ reprend alors le focus), résultat
/// actif et nombre de résultats tels que rendus par WebView2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FindView {
    pub id: u32,
    pub active: i32,
    pub count: i32,
    /// Une recherche est en cours (texte non vide).
    pub searched: bool,
}

/// État de la capsule WSL tel qu'affiché.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CapsuleView {
    Probing,
    Found,
    Missing,
    Unreachable,
}

/// Saisie demandée par le panneau « mot de passe principal ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MasterMode {
    Define,
    Change,
    Remove,
}

impl MasterMode {
    /// Saisie à proposer pour l'action `op` selon le mode courant du coffre
    /// (`None` : rien à faire, p. ex. « Retirer » sans mot de passe).
    pub fn for_op(op: MasterOp, has_master: bool) -> Option<Self> {
        match (op, has_master) {
            (MasterOp::Set, false) => Some(Self::Define),
            (MasterOp::Set, true) => Some(Self::Change),
            (MasterOp::Remove, true) => Some(Self::Remove),
            (MasterOp::Remove, false) => None,
        }
    }
}

/// Étape du panneau d'appairage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PairStage {
    /// Offre en préparation (service occupé ou démarrage).
    Starting,
    /// QR + code à saisir + adresse, compte à rebours, attente du téléphone.
    Waiting,
    /// Saisie du code : téléphone connecté, « Vérifiez que le téléphone
    /// affiche : … » ; c'est le téléphone qui confirme (ici : Annuler).
    Confirm,
    /// Terminé : `device` (succès) ou `error`.
    Done,
}

/// Panneau plein écran du chrome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Overlay {
    /// Premier lancement : bienvenue, mot de passe principal optionnel.
    Welcome { capsule: CapsuleView, error: String },
    /// Déverrouillage par mot de passe principal (`notice` : pourquoi, si la
    /// clé d'appareil n'a pas suffi).
    Unlock { notice: String, error: String },
    /// Import de la capsule depuis les réglages.
    Capsule { capsule: CapsuleView, error: String },
    /// Réglages : définir / changer / retirer le mot de passe principal.
    Master { mode: MasterMode, error: String },
    /// Appareils liés : ajout d'un téléphone. `qr` = SVG (affiché en image
    /// `data:`), `manual_code` = code à 6 chiffres à saisir sur un téléphone
    /// sans caméra, `addrs` = `ip:port` du PC (dépannage), `expires_at` en
    /// ms depuis l'epoch (compte à rebours côté JS), `code` = code de
    /// vérification (étape `confirm`), `nobody_came` : expiré sans qu'aucun
    /// téléphone n'ait pu se connecter (pare-feu probable).
    #[serde(rename_all = "camelCase")]
    Pairing {
        stage: PairStage,
        qr: String,
        manual_code: String,
        addrs: Vec<String>,
        expires_at: u64,
        code: String,
        device: String,
        error: String,
        nobody_came: bool,
    },
    /// Appareils liés : confirmer le retrait de `name`.
    Revoke { id: String, name: String, error: String },
    /// Réglages › Importer : mots de passe exportés (fichier CSV).
    PasswordImport { stage: PwStage, view: PwView, error: String },
    /// Réglages › Importer depuis un autre navigateur (`app::browser_import`).
    BrowserImport { view: Box<crate::browser_import::View>, error: String },
    /// Réglages › Sauvegarde du coffre : phrase de passe d'export (avec
    /// confirmation) ou de restauration.
    Backup { mode: BackupMode, error: String },
    /// Vue des onglets (grille plein écran) ; contenu envoyé à part
    /// (`app::onglets`, vignettes comprises).
    TabGrid,
}

/// Saisie demandée par le panneau « Sauvegarde du coffre ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BackupMode {
    Export,
    Restore,
}

impl Overlay {
    /// Panneau du coffre verrouillé (ne se ferme pas : Quitter seulement).
    pub fn is_locked_screen(&self) -> bool {
        matches!(self, Self::Welcome { .. } | Self::Unlock { .. })
    }

    pub fn set_error(&mut self, message: &str) {
        if let Self::Welcome { error, .. }
        | Self::Unlock { error, .. }
        | Self::Capsule { error, .. }
        | Self::Master { error, .. }
        | Self::Pairing { error, .. }
        | Self::Revoke { error, .. }
        | Self::PasswordImport { error, .. }
        | Self::BrowserImport { error, .. }
        | Self::Backup { error, .. } = self
        {
            *error = message.to_string();
        }
    }

    /// Panneau d'appairage vierge (en attente de l'offre du service).
    pub fn pairing() -> Self {
        Self::Pairing {
            stage: PairStage::Starting,
            qr: String::new(),
            manual_code: String::new(),
            addrs: Vec::new(),
            expires_at: 0,
            code: String::new(),
            device: String::new(),
            error: String::new(),
            nobody_came: false,
        }
    }

    pub fn set_capsule(&mut self, view: CapsuleView) {
        if let Self::Welcome { capsule, .. } | Self::Capsule { capsule, .. } = self {
            *capsule = view;
        }
    }
}

/// État complet poussé au chrome après chaque changement.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeState {
    pub tabs: Vec<TabView>,
    /// URL affichée dans la barre d'adresse (vide pour la page Nouvel onglet).
    pub url: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub bookmarked: bool,
    pub can_bookmark: bool,
    pub prompt: Option<PromptView>,
    pub overlay: Option<Overlay>,
    /// Menu ⋮ ouvert (`None` : fermé).
    pub menu: Option<MenuView>,
    /// Menu du clic droit ouvert (`None` : fermé).
    pub ctx: Option<crate::ctxmenu::CtxView>,
    /// Barre de recherche dans la page (`None` : fermée).
    pub find: Option<FindView>,
    /// Commande à lancer si la capsule est injoignable.
    pub capsule_cmd: &'static str,
    /// Bandeau « Nyx vX est disponible » (`None` : masqué).
    pub update: Option<Banner>,
    /// Pastille « ! » jaune sur le bouton ⋮ : une mise à jour attend
    /// (même après « Plus tard »).
    pub has_update: bool,
    /// Onglet actif privé : teinte de la barre d'adresse, masque.
    pub private: bool,
    /// « Rouvrir l'onglet fermé » possible (Ctrl+Maj+T).
    pub can_reopen: bool,
    /// NyxGuard : bouclier de la barre d'adresse (`None` : page interne).
    pub shield: Option<crate::bouclier::ShieldView>,
    /// Animation d'ouverture : scène à jouer (`constellation`…), `fin`
    /// (fondu demandé), ou rien (cf. `app::splash`).
    pub splash: Option<&'static str>,
}

/// Script de mise à jour du chrome.
pub fn update_script(state: &ChromeState) -> String {
    format!("window.nyx&&window.nyx.update({})", js_literal(state))
}

/// Script d'une petite info en bulle (« toast », cf. `chrome/messages.js`).
pub fn toast_script(text: &str) -> String {
    format!("window.nyx&&window.nyx.toast({})", js_literal(&text))
}

/// Script donnant le focus à la barre d'adresse (Ctrl+L).
pub const FOCUS_URLBAR_SCRIPT: &str = "window.nyx&&window.nyx.focusUrl()";

/// JSON → littéral JS sûr. JSON est (presque) un sous-ensemble de JS : on
/// échappe en plus U+2028/U+2029 et `<` par prudence.
pub fn js_literal<T: Serialize + ?Sized>(value: &T) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| "null".into())
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
        .replace('<', "\\u003c")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_commands() {
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"ready"}"#), Some(ChromeMsg::Ready));
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"navigate","text":"rust"}"#),
            Some(ChromeMsg::Navigate { text: "rust".into() })
        );
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"closeTab","id":3}"#), Some(ChromeMsg::CloseTab { id: 3 }));
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"selectTab","id":0}"#), Some(ChromeMsg::SelectTab { id: 0 }));
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"newTab"}"#), Some(ChromeMsg::NewTab));
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"downloads"}"#), Some(ChromeMsg::Downloads));
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"splashDone"}"#), Some(ChromeMsg::SplashDone));
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"toggleBookmark"}"#), Some(ChromeMsg::ToggleBookmark));
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"promptAnswer","id":7,"yes":true}"#),
            Some(ChromeMsg::PromptAnswer { id: 7, yes: true, value: None, secret: Default::default() })
        );
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"promptAnswer","id":7,"yes":true,"value":"42"}"#),
            Some(ChromeMsg::PromptAnswer { id: 7, yes: true, value: Some("42".into()), secret: Default::default() })
        );
    }

    #[test]
    fn parses_vault_commands() {
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"unlock","passphrase":"pw"}"#),
            Some(ChromeMsg::Unlock { passphrase: Secret::new("pw".into()) })
        );
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"create","master":true,"passphrase":"a","confirm":"b"}"#),
            Some(ChromeMsg::Create {
                master: true,
                passphrase: Secret::new("a".into()),
                confirm: Secret::new("b".into()),
                import_capsule: false,
                capsule_passphrase: Secret::default(),
            })
        );
        assert!(matches!(
            ChromeMsg::parse(r#"{"cmd":"create"}"#),
            Some(ChromeMsg::Create { master: false, import_capsule: false, .. })
        ));
        let full = r#"{"cmd":"create","master":true,"passphrase":"a","confirm":"a","importCapsule":true,"capsulePassphrase":"old"}"#;
        assert!(matches!(
            ChromeMsg::parse(full),
            Some(ChromeMsg::Create { import_capsule: true, capsule_passphrase, .. }) if capsule_passphrase.expose() == "old"
        ));
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"importCapsule","passphrase":"x"}"#),
            Some(ChromeMsg::ImportCapsule { passphrase: Secret::new("x".into()) })
        );
        assert!(matches!(
            ChromeMsg::parse(r#"{"cmd":"setMaster","passphrase":"a","confirm":"a"}"#),
            Some(ChromeMsg::SetMaster { .. })
        ));
        assert!(matches!(
            ChromeMsg::parse(r#"{"cmd":"changeMaster","old":"o","passphrase":"a","confirm":"a"}"#),
            Some(ChromeMsg::ChangeMaster { old, .. }) if old.expose() == "o"
        ));
        assert!(matches!(
            ChromeMsg::parse(r#"{"cmd":"removeMaster","passphrase":"o"}"#),
            Some(ChromeMsg::RemoveMaster { .. })
        ));
        // Le PC ne valide plus rien : c'est le téléphone qui confirme.
        assert!(ChromeMsg::parse(r#"{"cmd":"pairAnswer","yes":true}"#).is_none());
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"confirmRevoke","id":"ab12"}"#),
            Some(ChromeMsg::ConfirmRevoke { id: "ab12".into() })
        );
        assert!(!ChromeMsg::ConfirmRevoke { id: "ab12".into() }.allowed_while_locked());
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"menu","open":true}"#), Some(ChromeMsg::Menu { open: true }));
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"menuItem","item":"zoomIn"}"#),
            Some(ChromeMsg::MenuItem { item: MenuCmd::ZoomIn })
        );
        for bad in [r#"{"cmd":"menu"}"#, r#"{"cmd":"menuItem","item":"eval"}"#, r#"{"cmd":"menuItem","item":1}"#] {
            assert!(ChromeMsg::parse(bad).is_none(), "{bad}");
        }
        assert!(!ChromeMsg::Menu { open: true }.allowed_while_locked());
        assert!(!ChromeMsg::MenuItem { item: MenuCmd::Settings }.allowed_while_locked());
        assert!(ChromeMsg::parse(r#"{"cmd":"confirmRevoke","id":1}"#).is_none());
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"update","action":"install"}"#),
            Some(ChromeMsg::Update { action: UpdateCmd::Install })
        );
        for bad in [r#"{"cmd":"update"}"#, r#"{"cmd":"update","action":"run"}"#, r#"{"cmd":"update","action":"later","url":"x"}"#] {
            assert!(ChromeMsg::parse(bad).is_none(), "{bad}");
        }
        assert!(!ChromeMsg::Update { action: UpdateCmd::Restart }.allowed_while_locked());
        for bare in ["retryCapsule", "closeOverlay", "quit"] {
            assert!(ChromeMsg::parse(&format!(r#"{{"cmd":"{bare}"}}"#)).is_some(), "{bare}");
        }
    }

    #[test]
    fn passphrase_never_in_debug() {
        let msg = ChromeMsg::parse(r#"{"cmd":"unlock","passphrase":"hunter2"}"#).expect("msg");
        assert!(!format!("{msg:?}").contains("hunter2"));
        let raw = r#"{"cmd":"changeMaster","old":"hunter2","passphrase":"hunter3","confirm":"hunter3"}"#;
        let msg = ChromeMsg::parse(raw).expect("msg");
        assert!(!format!("{msg:?}").contains("hunter"));
    }

    #[test]
    fn locked_gate() {
        assert!(ChromeMsg::Ready.allowed_while_locked());
        assert!(ChromeMsg::Quit.allowed_while_locked());
        assert!(ChromeMsg::Unlock { passphrase: Secret::default() }.allowed_while_locked());
        assert!(!ChromeMsg::NewTab.allowed_while_locked());
        assert!(!ChromeMsg::Navigate { text: "x".into() }.allowed_while_locked());
        assert!(!ChromeMsg::ImportCapsule { passphrase: Secret::default() }.allowed_while_locked());
        assert!(!ChromeMsg::PromptAnswer { id: 1, yes: true, value: None, secret: Secret::default() }.allowed_while_locked());
        assert!(!ChromeMsg::RemoveMaster { passphrase: Secret::default() }.allowed_while_locked());
        let set = ChromeMsg::SetMaster { passphrase: Secret::default(), confirm: Secret::default() };
        assert!(!set.allowed_while_locked());
        assert!(!ChromeMsg::PwImport { action: PwAction::Pick }.allowed_while_locked());
    }

    #[test]
    fn password_import_messages() {
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"pwImport","action":"pick"}"#),
            Some(ChromeMsg::PwImport { action: PwAction::Pick })
        );
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"pwImport","action":"deleteConfirmed"}"#),
            Some(ChromeMsg::PwImport { action: PwAction::DeleteConfirmed })
        );
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"pwImport","action":"pick","path":"C:\\x"}"#), None);
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"pwImport","action":"format"}"#), None);
        let mut o = Overlay::PasswordImport { stage: PwStage::Choose, view: PwView::default(), error: String::new() };
        o.set_error("oups");
        let json = serde_json::to_value(&o).expect("json");
        assert_eq!((json["kind"].as_str(), json["stage"].as_str(), json["error"].as_str()), (Some("passwordImport"), Some("choose"), Some("oups")));
        assert!(!o.is_locked_screen());
    }

    #[test]
    fn browser_import_messages() {
        use crate::browser_import::{Action, Choice, Session};
        let start = r#"{"cmd":"browserImport","action":"start","items":[{"browser":"firefox","profile":0,"bookmarks":true,"history":false,"passwords":true}]}"#;
        assert_eq!(
            ChromeMsg::parse(start),
            Some(ChromeMsg::BrowserImport {
                action: Action::Start,
                items: vec![Choice { browser: "firefox".into(), profile: 0, bookmarks: true, history: false, passwords: true }],
            })
        );
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"browserImport","action":"open"}"#),
            Some(ChromeMsg::BrowserImport { action: Action::Open, items: Vec::new() })
        );
        // Aucun chemin ne peut entrer par ce canal.
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"browserImport","action":"pick","path":"C:\\x"}"#), None);
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"browserImport","action":"start","items":[{"browser":"x","dir":"C:\\"}]}"#),
            None
        );
        assert!(!ChromeMsg::BrowserImport { action: Action::Cancel, items: Vec::new() }.allowed_while_locked());
        let mut o = Overlay::BrowserImport { view: Box::new(Session::new(Vec::new()).view()), error: String::new() };
        o.set_error("oups");
        let json = serde_json::to_value(&o).expect("json");
        assert_eq!((json["kind"].as_str(), json["view"]["stage"].as_str(), json["error"].as_str()), (Some("browserImport"), Some("choose"), Some("oups")));
    }

    #[test]
    fn rejects_garbage() {
        for raw in [
            "",
            "null",
            "42",
            "{}",
            r#"{"cmd":"rm -rf"}"#,
            r#"{"cmd":"navigate"}"#,
            r#"{"cmd":"navigate","text":1}"#,
            r#"{"cmd":"closeTab","id":-1}"#,
            r#"{"cmd":"closeTab","id":"1"}"#,
            r#"{"cmd":"closeTab","id":99999999999}"#,
            r#"{"cmd":"navigate","text":"x","extra":true}"#,
            r#"{"CMD":"back"}"#,
            "{\"cmd\":\"navigate\",\"text\":\"\u{0}\"",
            r#"{"cmd":"unlock"}"#,
            r#"{"cmd":"unlock","passphrase":1}"#,
            r#"{"cmd":"unlock","passphrase":"x","path":"C:\\evil.db"}"#,
            r#"{"cmd":"create","passphrase":"a","path":"x"}"#,
            r#"{"cmd":"setMaster","passphrase":"a"}"#,
            r#"{"cmd":"changeMaster","passphrase":"a","confirm":"a"}"#,
            r#"{"cmd":"removeMaster"}"#,
            r#"{"cmd":"promptAnswer","id":1}"#,
        ] {
            assert_eq!(ChromeMsg::parse(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn tab_messages() {
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"newPrivateTab"}"#), Some(ChromeMsg::NewPrivateTab));
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"tabGrid"}"#), Some(ChromeMsg::TabGrid));
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"reopenClosed","index":0}"#), Some(ChromeMsg::ReopenClosed { index: 0 }));
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"suggest","text":"rust","seq":4,"left":120,"width":600}"#),
            Some(ChromeMsg::Suggest { text: "rust".into(), seq: 4, left: 120, width: 600 })
        );
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"suggestClose"}"#), Some(ChromeMsg::SuggestClose));
        for bad in [
            r#"{"cmd":"reopenClosed"}"#,
            r#"{"cmd":"reopenClosed","index":-1}"#,
            r#"{"cmd":"suggest","text":"x","seq":1,"left":-3,"width":10}"#,
            r#"{"cmd":"suggest","text":"x","seq":1,"left":1.5,"width":10}"#,
            r#"{"cmd":"suggest","text":"x","seq":1,"left":1,"width":10,"remote":true}"#,
        ] {
            assert_eq!(ChromeMsg::parse(bad), None, "{bad}");
        }
        for m in [ChromeMsg::NewPrivateTab, ChromeMsg::TabGrid, ChromeMsg::SuggestClose, ChromeMsg::ReopenClosed { index: 0 }] {
            assert!(!m.allowed_while_locked(), "{m:?}");
        }
        assert_eq!(js_literal(&Overlay::TabGrid), r#"{"kind":"tabGrid"}"#);
        let mut grid = Overlay::TabGrid;
        grid.set_error("sans effet");
        assert_eq!(grid, Overlay::TabGrid);
        assert!(!grid.is_locked_screen());
        let js = update_script(&ChromeState { private: true, can_reopen: true, ..ChromeState::default() });
        assert!(js.contains(r#""private":true,"canReopen":true"#), "{js}");
    }

    #[test]
    fn parses_shield_commands() {
        use crate::bouclier::{ShieldCmd, ShieldView};
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"shield","open":true,"left":96}"#), Some(ChromeMsg::Shield { open: true, left: 96 }));
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"shield","open":false}"#), Some(ChromeMsg::Shield { open: false, left: 0 }));
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"shieldAction","action":"allowSite"}"#),
            Some(ChromeMsg::ShieldAction { action: ShieldCmd::AllowSite })
        );
        for bad in [r#"{"cmd":"shield"}"#, r#"{"cmd":"shield","open":true,"left":-1}"#, r#"{"cmd":"shieldAction","action":"send"}"#] {
            assert_eq!(ChromeMsg::parse(bad), None, "{bad}");
        }
        assert!(!ChromeMsg::Shield { open: true, left: 0 }.allowed_while_locked());
        let shield = ShieldView { blocked: 3, allowed: false, host: "a.example".into(), open: true };
        let js = update_script(&ChromeState { shield: Some(shield), ..ChromeState::default() });
        assert!(js.contains(r#""shield":{"blocked":3,"allowed":false,"host":"a.example","open":true}"#), "{js}");
    }

    #[test]
    fn parses_message_commands() {
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"bubble","x":400,"y":92,"w":480,"h":70}"#),
            Some(ChromeMsg::Bubble { full: false, x: 400, y: 92, w: 480, h: 70 })
        );
        assert_eq!(
            ChromeMsg::parse(r#"{"cmd":"bubble","full":true}"#),
            Some(ChromeMsg::Bubble { full: true, x: 0, y: 0, w: 0, h: 0 })
        );
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"bubble"}"#), Some(ChromeMsg::Bubble { full: false, x: 0, y: 0, w: 0, h: 0 }));
        assert_eq!(ChromeMsg::parse(r#"{"cmd":"crashReopen"}"#), Some(ChromeMsg::CrashReopen));
        for bad in [
            r#"{"cmd":"bubble","x":-1}"#,
            r#"{"cmd":"bubble","w":1.5}"#,
            r#"{"cmd":"bubble","text":"x"}"#,
        ] {
            assert_eq!(ChromeMsg::parse(bad), None, "{bad}");
        }
        // La zone d'une bulle se règle même coffre verrouillé ; rouvrir, non.
        assert!(ChromeMsg::Bubble { full: true, x: 0, y: 0, w: 0, h: 0 }.allowed_while_locked());
        assert!(!ChromeMsg::CrashReopen.allowed_while_locked());
    }

    #[test]
    fn rejects_oversized() {
        let big = format!(r#"{{"cmd":"navigate","text":"{}"}}"#, "a".repeat(MAX_MESSAGE_LEN));
        assert_eq!(ChromeMsg::parse(&big), None);
    }

    #[test]
    fn scripts_are_escaped() {
        let state = ChromeState {
            tabs: vec![TabView {
                id: 1,
                title: "</script><img onerror=x>\u{2028}\"'".into(),
                active: true,
                loading: false,
                private: false,
            }],
            url: "https://x/\u{2029}".into(),
            prompt: Some(PromptView::yes_no(1, "<b>".into())),
            ..ChromeState::default()
        };
        let js = update_script(&state);
        assert!(js.starts_with("window.nyx&&window.nyx.update({"));
        assert!(!js.contains('<'));
        assert!(!js.contains('\u{2028}') && !js.contains('\u{2029}'));
        assert!(js.contains("canGoBack") && js.contains("canBookmark"));
        assert!(js.contains(r#""yes":"Oui","no":"Non","input":null"#), "{js}");

        let toast = toast_script("a\"b<c");
        assert_eq!(toast, r#"window.nyx&&window.nyx.toast("a\"b\u003cc")"#);
    }

    #[test]
    fn overlay_serialization() {
        let state = ChromeState {
            overlay: Some(Overlay::Welcome { capsule: CapsuleView::Unreachable, error: String::new() }),
            capsule_cmd: crate::paths::START_CAPSULE_CMD,
            ..ChromeState::default()
        };
        let js = update_script(&state);
        assert!(js.contains(r#""overlay":{"kind":"welcome","capsule":"unreachable","error":""}"#), "{js}");
        assert!(js.contains("wsl -d NyxCapsule -e true"));
        let master = Overlay::Master { mode: MasterMode::Remove, error: String::new() };
        assert_eq!(js_literal(&master), r#"{"kind":"master","mode":"remove","error":""}"#);
        let mut pairing = Overlay::pairing();
        pairing.set_error("x");
        let js = js_literal(&pairing);
        assert!(js.starts_with(r#"{"kind":"pairing","stage":"starting","qr":"","manualCode":"","addrs":[],"#), "{js}");
        assert!(js.contains(r#""expiresAt":0"#) && js.contains(r#""error":"x""#), "{js}");
        assert!(js.contains(r#""nobodyCame":false"#), "{js}");
        assert!(!pairing.is_locked_screen());
        let revoke = Overlay::Revoke { id: "a".into(), name: "<Tél>".into(), error: String::new() };
        let js = js_literal(&revoke);
        assert!(js.starts_with(r#"{"kind":"revoke","id":"a","name":""#) && !js.contains('<'), "{js}");
    }

    #[test]
    fn overlay_helpers() {
        let mut o = Overlay::Unlock { notice: String::new(), error: String::new() };
        assert!(o.is_locked_screen());
        o.set_error("x");
        o.set_capsule(CapsuleView::Found);
        assert_eq!(o, Overlay::Unlock { notice: String::new(), error: "x".into() });
        let mut w = Overlay::Welcome { capsule: CapsuleView::Probing, error: String::new() };
        w.set_capsule(CapsuleView::Found);
        assert_eq!(w, Overlay::Welcome { capsule: CapsuleView::Found, error: String::new() });
        assert!(!Overlay::Master { mode: MasterMode::Define, error: String::new() }.is_locked_screen());
    }

    #[test]
    fn master_mode_follows_vault() {
        assert_eq!(MasterMode::for_op(MasterOp::Set, false), Some(MasterMode::Define));
        assert_eq!(MasterMode::for_op(MasterOp::Set, true), Some(MasterMode::Change));
        assert_eq!(MasterMode::for_op(MasterOp::Remove, true), Some(MasterMode::Remove));
        assert_eq!(MasterMode::for_op(MasterOp::Remove, false), None);
    }
}
