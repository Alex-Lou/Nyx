//! Index des Paramètres : catégories (ordre d'affichage), réglages et
//! synonymes français. Données seules ; la recherche est dans `search`.
//!
//! Chaque coquille relie les identifiants à son interface :
//! * Windows (`nyx-win/src/pages/settings.html` et sections injectées) :
//!   attribut `data-s` (liste d'identifiants séparés par des espaces) ;
//! * Android (`SettingsActivity.kt`) : `anchor("id", vue)`.
//!
//! Des tests vérifient que chaque identifiant est bien relié des deux côtés
//! (cf. `tests` de `reglages`).

/// Coquilles où un réglage existe (masque).
pub const WINDOWS: u8 = 1;
pub const ANDROID: u8 = 2;
pub const BOTH: u8 = WINDOWS | ANDROID;

/// Catégorie des Paramètres (accordéon).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Category {
    /// Identifiant stable (clé de mémoire « catégorie ouverte »).
    pub id: &'static str,
    pub title: &'static str,
    /// Mots qui désignent toute la catégorie.
    pub keywords: &'static [&'static str],
    /// Icône : tracé SVG 24 × 24 (trait, sans remplissage), repris tel
    /// quel par les drawables Android (`ic_reglages_<id>.xml`).
    pub icon: &'static str,
}

/// Réglage cherchable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub id: &'static str,
    /// Identifiant de sa catégorie.
    pub category: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    pub keywords: &'static [&'static str],
    /// [`WINDOWS`], [`ANDROID`] ou [`BOTH`].
    pub on: u8,
}

/// Catégories, dans l'ordre d'affichage (« Mises à jour » toujours en tête).
pub const CATEGORIES: &[Category] = &[
    Category {
        id: "maj",
        title: "Mises à jour",
        keywords: &["mise a jour", "update", "version", "nouvelle version", "installer"],
        icon: "M20 12a8 8 0 1 1-2.34-5.66M20 4v4h-4",
    },
    Category {
        id: "apparence",
        title: "Apparence",
        keywords: &["theme", "couleurs", "ambiance", "affichage", "look", "style"],
        icon: "M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z",
    },
    Category {
        id: "navigation",
        title: "Navigation",
        keywords: &["naviguer", "onglets", "recherche", "barre", "accueil"],
        icon: "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18zM15.5 8.5l-2 5-5 2 2-5z",
    },
    Category {
        id: "confidentialite",
        title: "Confidentialité et sécurité",
        keywords: &["vie privee", "securite", "protection", "pistage", "traqueurs", "nyxguard"],
        icon: "M12 3l7 3v5c0 4.5-3 8.5-7 10-4-1.5-7-5.5-7-10V6z",
    },
    Category {
        id: "coffre",
        title: "Mots de passe et coffre",
        keywords: &["mots de passe", "coffre", "identifiants", "comptes", "mdp", "chiffre"],
        icon: "M7 11V8a5 5 0 0 1 10 0v3M5 11h14v10H5zM12 15v2",
    },
    Category {
        id: "appareils",
        title: "Appareils liés",
        keywords: &["synchronisation", "synchro", "sync", "telephone", "ordinateur", "appairage"],
        icon: "M3 6h12v9H3zM1 18h16M18 8h4v12h-4z",
    },
    Category {
        id: "telechargements",
        title: "Téléchargements",
        keywords: &["telecharger", "fichiers", "download"],
        icon: "M12 4v11M7 10l5 5 5-5M5 20h14",
    },
    Category {
        id: "aide",
        title: "Aide et diagnostic",
        keywords: &["aide", "diagnostic", "journal", "probleme", "bug", "logs"],
        icon: "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18zM9.5 9a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .9-1 1.6V14M12 17.5v.01",
    },
    Category {
        id: "apropos",
        title: "À propos",
        keywords: &["a propos", "version", "nyx", "licence", "informations"],
        icon: "M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z",
    },
];

/// Réglages, groupés par catégorie (ordre d'affichage des résultats).
pub const ENTRIES: &[Entry] = &[
    // ── Mises à jour ─────────────────────────────────────────────────────
    Entry {
        id: "maj.auto",
        category: "maj",
        title: "Vérifier les mises à jour",
        desc: "Une fois par jour au plus ; seules les versions signées sont acceptées.",
        keywords: &["automatique", "verification", "signature"],
        on: BOTH,
    },
    Entry {
        id: "maj.etat",
        category: "maj",
        title: "Vérifier maintenant",
        desc: "État de la dernière vérification, installer la nouvelle version.",
        keywords: &["installer", "disponible", "nouvelle version", "telecharger la mise a jour"],
        on: BOTH,
    },
    // ── Apparence ────────────────────────────────────────────────────────
    Entry {
        id: "apparence.splash",
        category: "apparence",
        title: "Animation d'ouverture",
        desc: "Éclipse, Constellation, Marée ou aucune, au lancement de Nyx.",
        keywords: &["splash", "demarrage", "lancement", "intro", "eclipse", "constellation", "maree", "animation", "3d"],
        on: BOTH,
    },
    Entry {
        id: "apparence.wuos",
        category: "apparence",
        title: "Suivre le thème de WuOS",
        desc: "Couleurs et polices du lanceur WuOS.",
        keywords: &["wuos", "couleurs", "palette", "police", "lanceur", "theme"],
        on: ANDROID,
    },
    Entry {
        id: "apparence.sombre",
        category: "apparence",
        title: "Assombrir les sites",
        desc: "Thème sombre pour les sites qui n'en ont pas ; exceptions par site.",
        keywords: &["sombre", "dark", "nuit", "noir", "mode sombre", "assombrir", "clair"],
        on: BOTH,
    },
    Entry {
        id: "apparence.raccourcis",
        category: "apparence",
        title: "Raccourcis de l'accueil",
        desc: "Affichage des raccourcis sur la page Nouvel onglet.",
        keywords: &["raccourcis", "accueil", "nouvel onglet", "tuiles", "sites favoris"],
        on: BOTH,
    },
    // ── Navigation ───────────────────────────────────────────────────────
    Entry {
        id: "navigation.defaut",
        category: "navigation",
        title: "Navigateur par défaut",
        desc: "Nyx ouvre tous les liens du téléphone.",
        keywords: &["defaut", "par defaut", "liens", "ouvrir avec", "navigateur", "chrome"],
        on: ANDROID,
    },
    Entry {
        id: "navigation.moteur",
        category: "navigation",
        title: "Moteur de recherche",
        desc: "DuckDuckGo, Brave Search ou Ecosia. Aucun Google.",
        keywords: &["moteur", "duckduckgo", "brave", "ecosia", "google", "chercher"],
        on: BOTH,
    },
    Entry {
        id: "navigation.accueil",
        category: "navigation",
        title: "Page d'accueil",
        desc: "Chargée par le bouton Accueil et au démarrage.",
        keywords: &["accueil", "home", "demarrage", "page de demarrage"],
        on: BOTH,
    },
    Entry {
        id: "navigation.onglets",
        category: "navigation",
        title: "Rouvrir les onglets au démarrage",
        desc: "Retrouver ses onglets au prochain lancement.",
        keywords: &["session", "restaurer", "retrouver", "onglets"],
        on: BOTH,
    },
    Entry {
        id: "navigation.ordinateur",
        category: "navigation",
        title: "Version ordinateur par défaut",
        desc: "Demander les sites dans leur version pour ordinateur.",
        keywords: &["desktop", "bureau", "pc", "version mobile"],
        on: ANDROID,
    },
    Entry {
        id: "navigation.pip",
        category: "navigation",
        title: "Vidéo en miniature",
        desc: "Une vidéo en plein écran continue en petite fenêtre.",
        keywords: &["pip", "incrustation", "picture", "video"],
        on: ANDROID,
    },
    Entry {
        id: "navigation.lecteur",
        category: "navigation",
        title: "Lecteur Nyx",
        desc: "Lire les vidéos d'une page sans pub, dans le lecteur de Nyx.",
        keywords: &["lecteur", "video", "film", "player", "sans pub", "pastille", "regarder"],
        on: ANDROID,
    },
    Entry {
        id: "navigation.barre",
        category: "navigation",
        title: "Barre d'adresse",
        desc: "En haut ou en bas, masquée en lisant.",
        keywords: &["barre d outils", "toolbar", "en bas", "en haut", "masquer", "defilement"],
        on: ANDROID,
    },
    Entry {
        id: "navigation.gestes",
        category: "navigation",
        title: "Gestes",
        desc: "Tirer pour actualiser, glisser pour changer d'onglet.",
        keywords: &["gestes", "glisser", "swipe", "tirer", "actualiser"],
        on: ANDROID,
    },
    Entry {
        id: "navigation.economie",
        category: "navigation",
        title: "Économie de données",
        desc: "Images chargées au toucher, vidéos sans lecture automatique.",
        keywords: &["donnees", "data saver", "images", "forfait", "mobile", "economiser"],
        on: BOTH,
    },
    Entry {
        id: "navigation.applis",
        category: "navigation",
        title: "Applis web installées",
        desc: "Ouvrir ou désinstaller les sites ajoutés à l'écran d'accueil.",
        keywords: &["pwa", "applis", "application", "ecran d accueil"],
        on: ANDROID,
    },
    // ── Confidentialité et sécurité ──────────────────────────────────────
    Entry {
        id: "confidentialite.nyxguard",
        category: "confidentialite",
        title: "NyxGuard",
        desc: "Bloque pubs, traqueurs, popups et sites dangereux.",
        keywords: &["pub", "pubs", "publicite", "bloqueur", "adblock", "traqueurs", "popups", "protection"],
        on: BOTH,
    },
    Entry {
        id: "confidentialite.niveau",
        category: "confidentialite",
        title: "Niveau de protection",
        desc: "Standard ou Strict (désagréments, bandeaux de cookies), listes de filtres.",
        keywords: &["standard", "strict", "listes", "filtres", "cookies", "bandeaux"],
        on: BOTH,
    },
    Entry {
        id: "confidentialite.sites",
        category: "confidentialite",
        title: "Sites autorisés",
        desc: "Sites où NyxGuard est en pause.",
        keywords: &["exceptions", "liste blanche", "autoriser", "reactiver"],
        on: BOTH,
    },
    Entry {
        id: "confidentialite.pays",
        category: "confidentialite",
        title: "Pays bloqués",
        desc: "Domaines nationaux (.ru, .рф…) bloqués partout.",
        keywords: &["pays", "domaines", "tld", "russie", "chine", "geoblocage"],
        on: BOTH,
    },
    Entry {
        id: "confidentialite.toujours",
        category: "confidentialite",
        title: "Protections toujours actives",
        desc: "HTTPS d'abord, anti-empreinte, sites dangereux et sosies signalés.",
        keywords: &["https", "chiffrement", "empreinte", "fingerprint", "anti empreinte", "hameconnage", "phishing", "sosies"],
        on: BOTH,
    },
    Entry {
        id: "confidentialite.prive",
        category: "confidentialite",
        title: "Navigation privée",
        desc: "Aucun historique enregistré, aucun pré-remplissage.",
        keywords: &["prive", "privee", "incognito", "historique"],
        on: WINDOWS,
    },
    Entry {
        id: "confidentialite.tiers",
        category: "confidentialite",
        title: "Bloquer les connexions tierces",
        desc: "Se connecter avec Google, Meta, Apple et leurs SDK.",
        keywords: &["google", "facebook", "meta", "apple", "connexion", "sso"],
        on: WINDOWS,
    },
    Entry {
        id: "confidentialite.suggestions",
        category: "confidentialite",
        title: "Suggestions de recherche DuckDuckGo",
        desc: "Envoie ce que vous tapez à DuckDuckGo pour proposer des recherches.",
        keywords: &["suggestions", "saisie", "autocompletion", "duckduckgo"],
        on: BOTH,
    },
    // ── Mots de passe et coffre ──────────────────────────────────────────
    Entry {
        id: "coffre.principal",
        category: "coffre",
        title: "Mot de passe principal",
        desc: "Demandé au lancement ; protège tout le coffre.",
        keywords: &["mot de passe", "master", "verrou", "verrouiller", "deverrouiller", "mdp"],
        on: BOTH,
    },
    Entry {
        id: "coffre.capture",
        category: "coffre",
        title: "Proposer d'enregistrer les mots de passe",
        desc: "Après une connexion, Nyx propose d'enregistrer l'identifiant.",
        keywords: &["enregistrer", "capture", "mot de passe", "identifiants", "mdp"],
        on: BOTH,
    },
    Entry {
        id: "coffre.liste",
        category: "coffre",
        title: "Mots de passe enregistrés",
        desc: "Voir, copier ou supprimer les identifiants du coffre.",
        keywords: &["mots de passe", "identifiants", "comptes", "logins", "mdp", "remplissage", "autofill"],
        on: BOTH,
    },
    Entry {
        id: "coffre.wuos",
        category: "coffre",
        title: "Envoyer mes mots de passe à WuOS",
        desc: "WuOS les garde pour tout le téléphone et les remplit partout.",
        keywords: &["wuos", "transferer", "envoyer", "mots de passe", "saisie automatique"],
        on: ANDROID,
    },
    Entry {
        id: "coffre.adresses",
        category: "coffre",
        title: "Adresses",
        desc: "Adresses postales enregistrées et remplissage des formulaires.",
        keywords: &["adresse", "formulaire", "remplissage", "autofill", "livraison"],
        on: BOTH,
    },
    Entry {
        id: "coffre.sauvegarde",
        category: "coffre",
        title: "Sauvegarde du coffre",
        desc: "Exporter ou restaurer une sauvegarde chiffrée.",
        keywords: &["sauvegarde", "backup", "export", "restaurer", "restauration"],
        on: BOTH,
    },
    Entry {
        id: "coffre.import",
        category: "coffre",
        title: "Importer des mots de passe",
        desc: "Depuis Chrome, Brave, Edge, Firefox, Bitwarden… (fichier CSV).",
        keywords: &["importer", "import", "csv", "chrome", "firefox", "bitwarden", "migrer"],
        on: BOTH,
    },
    // ── Appareils liés ───────────────────────────────────────────────────
    Entry {
        id: "appareils.lies",
        category: "appareils",
        title: "Appareils liés",
        desc: "Associer un téléphone ou un PC, synchroniser le coffre.",
        keywords: &["appairage", "qr", "synchroniser", "associer", "telephone", "pc"],
        on: BOTH,
    },
    // ── Téléchargements ──────────────────────────────────────────────────
    Entry {
        id: "telechargements.liste",
        category: "telechargements",
        title: "Fichiers téléchargés",
        desc: "Ouvrir la liste des téléchargements ; programmes vérifiés avant l'ouverture.",
        keywords: &["telechargements", "fichiers", "dossier", "download"],
        on: BOTH,
    },
    // ── Aide et diagnostic ───────────────────────────────────────────────
    Entry {
        id: "aide.journal",
        category: "aide",
        title: "Journal de diagnostic",
        desc: "Mode détaillé, consulter, partager ou effacer le journal.",
        keywords: &["journal", "logs", "diagnostic", "bug", "plantage", "erreur"],
        on: BOTH,
    },
    // ── À propos ─────────────────────────────────────────────────────────
    Entry {
        id: "apropos.version",
        category: "apropos",
        title: "Version de Nyx",
        desc: "Une lumière plus douce.",
        keywords: &["version", "numero", "nyx"],
        on: BOTH,
    },
];

/// Synonymes : mot tapé → expressions cherchées à sa place (déjà repliées).
pub const SYNONYMS: &[(&str, &[&str])] = &[
    ("mdp", &["mot de passe", "mots de passe"]),
    ("pwd", &["mot de passe"]),
    ("password", &["mot de passe"]),
    ("passwords", &["mots de passe"]),
    ("pub", &["nyxguard", "publicite"]),
    ("pubs", &["nyxguard", "publicite"]),
    ("ads", &["nyxguard"]),
    ("adblock", &["nyxguard"]),
    ("bloqueur", &["nyxguard"]),
    ("tracker", &["traqueurs"]),
    ("tracking", &["traqueurs", "empreinte"]),
    ("pistage", &["traqueurs", "empreinte"]),
    ("sombre", &["assombrir", "apparence"]),
    ("dark", &["assombrir", "apparence"]),
    ("nuit", &["assombrir", "apparence"]),
    ("couleur", &["apparence", "wuos"]),
    ("couleurs", &["apparence", "wuos"]),
    ("theme", &["apparence"]),
    ("maj", &["mise a jour"]),
    ("update", &["mise a jour"]),
    ("splash", &["animation d ouverture"]),
    ("intro", &["animation d ouverture"]),
    ("sync", &["appareils lies"]),
    ("synchro", &["appareils lies"]),
    ("log", &["journal"]),
    ("logs", &["journal"]),
    ("bug", &["journal", "diagnostic"]),
    ("dl", &["telechargements"]),
    ("incognito", &["navigation privee"]),
    ("vpn", &["confidentialite"]),
    ("cookie", &["nyxguard", "strict"]),
    ("cookies", &["nyxguard", "strict"]),
];

/// Mots vides (ignorés, sauf s'ils sont seuls).
pub const STOP_WORDS: &[&str] = &["de", "des", "du", "d", "la", "le", "les", "l", "et", "a", "au", "en", "un", "une", "pour"];

/// Catégorie par identifiant.
pub fn category(id: &str) -> Option<&'static Category> {
    CATEGORIES.iter().find(|c| c.id == id)
}

/// Réglage par identifiant.
pub fn entry(id: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|e| e.id == id)
}

/// Réglages d'une coquille ([`WINDOWS`] ou [`ANDROID`]).
pub fn entries_for(platform: u8) -> impl Iterator<Item = &'static Entry> {
    ENTRIES.iter().filter(move |e| e.on & platform != 0)
}
