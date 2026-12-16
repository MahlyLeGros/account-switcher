//! Cœur de l'account switcher : indépendant de l'interface (CLI ou GUI).
//!
//! Principe : chaque launcher garde la session « se souvenir de moi » dans
//! quelques fichiers locaux. Pour basculer de compte, on ferme le launcher,
//! on remplace ces fichiers par la copie sauvegardée du compte voulu, puis
//! on relance le launcher.

pub mod crypto;
pub mod error;
mod files;
pub mod log;
pub mod process;
pub mod providers;
#[cfg(all(test, windows))]
mod regression;
mod snapshot;
pub mod store;
mod transaction;

pub use error::{Error, Result};
pub use providers::{all_providers, Provider, SessionItem};
pub use store::Store;
