//! Chrome du navigateur (onglets + barre d'outils + écran de
//! déverrouillage du coffre) : petite UI HTML/CSS/JS embarquée, servie par
//! le protocole `nyxui` à sa propre WebView.

/// Hauteur logique (px CSS) du chrome : onglets 36 + barre 44.
pub const HEIGHT: f64 = 80.0;
/// Hauteur de la barre de question (enregistrer un mot de passe…).
pub const PROMPT_HEIGHT: f64 = 40.0;
/// Hauteur du bandeau de mise à jour (`#update` dans chrome.css).
pub const BANNER_HEIGHT: f64 = 40.0;
/// Hauteur de la barre de recherche dans la page (`#find` dans chrome.css).
pub const FIND_HEIGHT: f64 = 40.0;

pub const INDEX_HTML: &str = include_str!("index.html");
pub const CSS: &str = include_str!("chrome.css");
pub const JS: &str = include_str!("chrome.js");
/// Onglets (suggestions, vue des onglets, onglets privés, annonce « Onglet
/// fermé ») : fichiers à part, chargés avant `chrome.js`.
pub const ONGLETS_CSS: &str = include_str!("onglets.css");
pub const ONGLETS_JS: &str = include_str!("onglets.js");
/// NyxGuard : bouclier de la barre d'adresse (compteur, bulle). Chargé
/// avant `chrome.js`.
pub const BOUCLIER_CSS: &str = include_str!("bouclier.css");
pub const BOUCLIER_JS: &str = include_str!("bouclier.js");
/// « Importer depuis un autre navigateur » (écran plein, `browser_import`).
pub const IMPORT_CSS: &str = include_str!("import.css");
pub const IMPORT_JS: &str = include_str!("import.js");
/// Animation d'ouverture au démarrage : calque plein écran du chrome
/// (scènes de `assets/splash/splash.js`, servi à `/splash.js`).
pub const OUVERTURE_JS: &str = include_str!("ouverture.js");
/// Messages de Nyx : bulles de verre (plantage, fermeture évitée, petites
/// infos). Chargé avant `chrome.js` (`window.nyx.toast` s'en sert).
pub const MESSAGES_CSS: &str = include_str!("messages.css");
pub const MESSAGES_JS: &str = include_str!("messages.js");
