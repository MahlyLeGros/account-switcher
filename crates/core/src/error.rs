use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("le profil « {0} » existe déjà. Confirme son remplacement ou choisis un autre nom.")]
    AlreadyExists(String),
    #[error("le stockage est déjà utilisé, réessaie dans un instant")]
    Busy,
    #[error("sauvegarde incomplète, illisible ou incohérente. Aucune bascule effectuée.")]
    InvalidSnapshot,
    #[error("launcher inconnu : {0}")]
    UnknownProvider(String),
    #[error("profil introuvable : {provider}/{name}")]
    ProfileNotFound { provider: String, name: String },
    #[error("fichier de session introuvable : {0} (le launcher est-il installé et connecté ?)")]
    SessionFileMissing(PathBuf),
    #[error("le profil « {0} » vient d'une ancienne version : connecte-toi sur ce compte et sauvegarde-le à nouveau")]
    OutdatedProfile(String),
    #[error("ferme {0} manuellement, puis réessaie. Aucune bascule effectuée.")]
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
