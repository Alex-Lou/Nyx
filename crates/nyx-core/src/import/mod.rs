//! Import depuis les autres navigateurs — parsers purs (aucun GTK, aucune
//! base de données).
//!
//! - `csv` : parseur CSV minimal (RFC 4180, séparateur deviné) ;
//! - `chrome` : favoris JSON, timestamps, découverte des profils (desktop) ;
//! - `firefox` : `profiles.ini`, arbre des marque-pages de `places.sqlite` ;
//! - `browsers` : catalogue Windows (Chrome, Brave, Edge, Opera, Opera GX,
//!   Vivaldi, Firefox…), détection des profils, guides d'export ;
//! - `passwords` : exports CSV de mots de passe (famille Chromium, Firefox,
//!   Safari, Bitwarden, 1Password, KeePass), format reconnu à l'en-tête ;
//! - `password_import` : import par lots de ces exports (progression,
//!   dédoublonnage, annulation), commun à Android et Windows.
//!
//! Le HTML Netscape est déjà géré par `state::bookmarks::import_netscape`.

pub mod browsers;
pub mod chrome;
pub mod csv;
pub mod firefox;
pub mod password_import;
pub mod passwords;
