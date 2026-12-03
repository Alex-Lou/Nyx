//! Import des données Chrome — parsers purs (aucun GTK, aucune base de données).
//!
//! - `csv` : parseur CSV minimal (RFC 4180) ;
//! - `chrome` : favoris JSON, timestamps, découverte des profils ;
//! - `passwords` : export CSV du gestionnaire de mots de passe Chrome/Brave ;
//! - `password_import` : import par lots de cet export (progression,
//!   dédoublonnage, annulation), commun à Android et Windows.
//!
//! Le HTML Netscape est déjà géré par `state::bookmarks::import_netscape`.

pub mod chrome;
pub mod csv;
pub mod password_import;
pub mod passwords;
