//! nyx-core — logique pure du navigateur Nyx.
//!
//! Aucune dépendance GTK/WebKit : état, sécurité, résolution d'URL.
//! Le compilateur enforce cette frontière (pas de `gtk` dans Cargo.toml).

pub mod address_autofill;
pub mod adfilter;
pub mod cookie_policy;
pub mod datasaver;
pub mod domain_risk;
pub mod download_policy;
pub mod downloads;
pub mod filter_lists;
pub mod guard_api;
pub mod hsts_policy;
pub mod home_shortcuts;
pub mod https_first;
pub mod import;
/// Journal de diagnostic : niveaux, domaines, masquage, lignes, rotation.
pub mod journal;
pub mod magic_bytes;
pub mod mode;
pub mod newtab_assets;
pub mod nyxguard;
pub mod pages;
pub mod permissions;
pub mod reader;
pub mod reader_prepare;
/// Paramètres en catégories et leur recherche (réglages, identifiants).
pub mod reglages;
pub mod sec_log;
pub mod security;
/// Choix de l'installateur Windows transmis au premier lancement.
pub mod setup_request;
pub mod site_data_policy;
/// Animation d'ouverture : choix, durées.
pub mod splash;
pub mod state;
/// Suggestions de la barre d'adresse (classement local, règles distantes).
pub mod suggest;
pub mod theme;
pub mod tld_block;
pub mod url;
pub mod vault_autofill;
pub mod webapp;
