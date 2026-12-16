//! Cœur de l'account switcher : indépendant de l'interface (CLI ou GUI).
//!
//! Principe : chaque launcher garde la session « se souvenir de moi » dans
//! quelques fichiers locaux. Pour basculer de compte, on ferme le launcher,
//! on remplace ces fichiers par la copie sauvegardée du compte voulu, puis
//! on relance le launcher.

pub mod crypto;
pub mod error;
pub mod lang;
pub mod log;
pub mod process;
pub mod providers;
mod files;
mod snapshot;
mod transaction;
#[cfg(all(test, windows))] mod regression;
pub mod store;
pub mod update;
pub mod wincred;

pub use error::{Error, Result};
pub use providers::{all_providers, Provider, SessionItem};
pub use store::Store;
