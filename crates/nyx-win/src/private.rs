//! Onglets privés — règles pures, testées sur l'hôte (même esprit que
//! `PrivateMode.kt`).
//!
//! Un onglet privé est une WebView2 créée avec `IsInPrivateModeEnabled`
//! (option `with_incognito` de wry) dans un profil nommé à part
//! ([`PROFILE`]), puis VÉRIFIÉE après coup (`webview2::is_in_private`) :
//! un runtime qui n'honore pas l'option (pas d'`ICoreWebView2Environment10`,
//! wry retombe alors sur le contrôleur par défaut) n'ouvre pas d'onglet
//! privé du tout — jamais de faux mode privé sur le profil commun.
//!
//! Ce que WebView2 garantit (documentation Microsoft, profils InPrivate) :
//! • cookies, stockage des sites (localStorage, IndexedDB, Cache Storage,
//!   service workers), cache HTTP, autorisations et historique de
//!   navigation du profil InPrivate sont gardés EN MÉMOIRE, séparés du
//!   profil normal (et des onglets normaux de Nyx) ;
//! • ils sont jetés quand la dernière WebView InPrivate de ce profil est
//!   fermée (comme une fenêtre InPrivate d'Edge) : tous les onglets privés
//!   ouverts EN MÊME TEMPS partagent donc la même session (se connecter
//!   dans l'un connecte les autres), et la quitter efface tout.
//!
//! Ce que WebView2 ne garantit PAS (limites, à dire à l'utilisateur) :
//! • les fichiers téléchargés restent sur le disque (dossier choisi) ;
//! • le processus navigateur est partagé avec les onglets normaux (même
//!   dossier de données) : cache DNS du système, connexions réseau, état
//!   HSTS du processus peuvent survivre jusqu'à la fermeture de Nyx ;
//! • le dossier de données peut contenir des fichiers techniques du profil
//!   (vides de données de navigation) ;
//! • rien ne masque l'adresse IP ni l'activité au réseau local ou au FAI.
//!
//! Ce que Nyx ajoute : aucun historique, aucune capture ni pré-remplissage
//! de mot de passe ou d'adresse (scripts non injectés, messages refusés),
//! jamais enregistré dans la session ni dans « Fermé récemment », aucune
//! vignette dans la vue des onglets, jamais de suggestion DuckDuckGo.
//! NyxGuard (blocage, alertes, anti-empreinte) et le pack de sécurité
//! s'appliquent comme ailleurs.

/// Nom du profil WebView2 des onglets privés (InPrivate).
pub const PROFILE: &str = "nyx-private";

/// Message si le runtime WebView2 ne sait pas isoler un onglet privé.
pub const UNSUPPORTED: &str = "Navigation privée indisponible : mettez à jour le runtime Microsoft Edge WebView2";

/// Nature d'un onglet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Normal,
    Private,
}

impl Kind {
    pub fn of(private: bool) -> Self {
        if private {
            Self::Private
        } else {
            Self::Normal
        }
    }

    pub fn is_private(self) -> bool {
        self == Self::Private
    }

    /// Profil WebView2 nommé (`None` : profil par défaut).
    pub fn profile(self) -> Option<&'static str> {
        self.is_private().then_some(PROFILE)
    }

    /// Visite à enregistrer dans l'historique (`global_private` : ancien
    /// réglage « Navigation privée » des Paramètres, qui vaut pour tous).
    pub fn records_history(self, global_private: bool) -> bool {
        !self.is_private() && !global_private
    }

    /// Script de capture des identifiants, pont d'adresses, messages
    /// « enregistrer ce mot de passe » acceptés.
    pub fn captures(self) -> bool {
        !self.is_private()
    }

    /// Pré-remplissage (mots de passe, adresses).
    pub fn autofills(self, global_private: bool) -> bool {
        !self.is_private() && !global_private
    }

    /// Enregistré dans la session et dans « Fermé récemment ».
    pub fn persisted(self) -> bool {
        !self.is_private()
    }

    /// Vignette gardée pour la vue des onglets.
    pub fn thumbnail(self) -> bool {
        !self.is_private()
    }

    /// Suggestions DuckDuckGo possibles (`enabled` : réglage).
    pub fn remote_suggestions(self, enabled: bool) -> bool {
        enabled && !self.is_private()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_tabs_leave_no_trace() {
        let p = Kind::of(true);
        assert!(p.is_private());
        assert_eq!(p.profile(), Some("nyx-private"));
        assert!(!p.records_history(false));
        assert!(!p.captures());
        assert!(!p.autofills(false));
        assert!(!p.persisted());
        assert!(!p.thumbnail());
        assert!(!p.remote_suggestions(true), "jamais de DuckDuckGo en privé");
    }

    #[test]
    fn normal_tabs_follow_settings() {
        let n = Kind::of(false);
        assert_eq!(n.profile(), None, "profil par défaut");
        assert!(n.records_history(false) && !n.records_history(true));
        assert!(n.autofills(false) && !n.autofills(true));
        assert!(n.captures() && n.persisted() && n.thumbnail());
        assert!(n.remote_suggestions(true) && !n.remote_suggestions(false), "coupé par défaut");
        assert!(UNSUPPORTED.contains("WebView2"));
    }
}
