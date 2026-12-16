use std::fmt;
use std::path::PathBuf;

use crate::tf;

#[derive(Debug)]
pub enum Error {
    InvalidSnapshot, AlreadyExists(String), Busy,
    UnknownProvider(String),
    ProfileNotFound { provider: String, name: String },
    SessionFileMissing(PathBuf),
    OutdatedProfile(String),
    LauncherStillRunning(String),
    NoDataDir,
    InvalidName(String),
    NotLoggedIn(String),
    AccountForgotten(String),
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Error::Busy => tf!("Storage is busy. Try again.","Stockage occupé. Réessaie dans un instant."),
            Error::InvalidSnapshot => tf!("Incomplete or damaged profile.","Profil incomplet ou endommagé."),
            Error::AlreadyExists(n) => tf!("Profile {n} already exists.","Le profil {n} existe déjà."),
            Error::UnknownProvider(p) => tf!("unknown launcher: {p}", "launcher inconnu : {p}"),
            Error::ProfileNotFound { provider, name } => {
                tf!("profile not found: {provider}/{name}", "profil introuvable : {provider}/{name}")
            }
            Error::SessionFileMissing(p) => tf!(
                "session file not found: {} (is the launcher installed and signed in?)",
                "fichier de session introuvable : {} (le launcher est-il installé et connecté ?)",
                p.display()
            ),
            Error::OutdatedProfile(n) => tf!(
                "the profile \"{n}\" comes from an old version: sign in to this account and save it again",
                "le profil « {n} » vient d'une ancienne version : connecte-toi sur ce compte et sauvegarde-le à nouveau"
            ),
            Error::LauncherStillRunning(l) => tf!(
                "{l} could not be closed (administrator permission denied?). Nothing was changed.",
                "{l} n'a pas pu être fermé (autorisation administrateur refusée ?). Rien n'a été modifié."
            ),
            Error::NoDataDir => tf!("data folder not found on this system", "dossier de données introuvable sur ce système"),
            Error::InvalidName(n) => tf!("invalid profile name: {n}", "nom de profil invalide : {n}"),
            Error::NotLoggedIn(l) => tf!(
                "no account signed in to {l}: sign in with \"remember me\" ticked, then try again",
                "aucun compte connecté dans {l} : connecte-toi en cochant « se souvenir de moi », puis réessaie"
            ),
            Error::AccountForgotten(l) => tf!(
                "{l} forgot this account: sign in to it once in the launcher with \"remember me\" ticked, then save it again",
                "{l} a oublié ce compte : connecte-toi une fois dessus dans le launcher en cochant « se souvenir de moi », puis sauvegarde-le à nouveau"
            ),
            Error::Io(e) => return e.fmt(f),
        };
        f.write_str(&s)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
