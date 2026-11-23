use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("launcher inconnu : {0}")]
    UnknownProvider(String),
    #[error("profil introuvable : {provider}/{name}")]
    ProfileNotFound { provider: String, name: String },
    #[error("fichier de session introuvable : {0} (le launcher est-il installé et connecté ?)")]
    SessionFileMissing(PathBuf),
    #[error("le profil « {0} » vient d'une ancienne version : connecte-toi sur ce compte et sauvegarde-le à nouveau")]
    OutdatedProfile(String),
    #[error("{0} n'a pas pu être fermé (autorisation administrateur refusée ?). Rien n'a été modifié.")]
    LauncherStillRunning(String),
    #[error("dossier de données introuvable sur ce système")]
    NoDataDir,
    #[error("nom de profil invalide : {0}")]
    InvalidName(String),
    #[error("aucun compte connecté dans {0} : connecte-toi en cochant « se souvenir de moi », puis réessaie")]
    NotLoggedIn(String),
    #[error("{0} a oublié ce compte : connecte-toi une fois dessus dans le launcher en cochant « se souvenir de moi », puis sauvegarde-le à nouveau")]
    AccountForgotten(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
