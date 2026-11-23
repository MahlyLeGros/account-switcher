//! Un `Provider` décrit un launcher : où sont ses fichiers de session,
//! quels processus fermer, et comment le relancer.

mod epic;
mod riot;

use std::path::PathBuf;

pub use epic::{session_fingerprint, Epic};
pub use riot::{riot_structure_log, Riot};

/// Un fichier ou dossier de session. `key` est le nom de la copie dans le profil.
pub struct SessionItem {
    pub key: &'static str,
    pub path: PathBuf,
    /// Si vrai, la sauvegarde échoue quand il est absent.
    pub required: bool,
}

pub trait Provider {
    /// Identifiant court utilisé en CLI et dans le dossier des profils (ex. "epic").
    fn id(&self) -> &'static str;
    /// Nom affiché.
    fn display_name(&self) -> &'static str;
    /// Fichiers ou dossiers qui contiennent la session connectée.
    fn session_items(&self) -> crate::Result<Vec<SessionItem>>;
    /// Dossiers à lister dans le journal pour le diagnostic.
    fn diagnostic_dirs(&self) -> Vec<PathBuf>;
    /// Processus à fermer avant de toucher aux fichiers.
    fn processes(&self) -> &'static [&'static str];
    /// Exe du launcher installé, dont on affiche l'icône dans l'interface.
    fn icon_source(&self) -> Option<PathBuf> {
        None
    }
    /// Vrai si le launcher tourne en administrateur : la bascule entière est
    /// alors faite par une copie de l'appli lancée en admin (une seule
    /// fenêtre UAC pour fermer, remplacer et relancer).
    fn needs_admin(&self) -> bool {
        false
    }
    /// Vrai si les fichiers actuels contiennent une session connectée
    /// (on ne met jamais à jour un profil avec un état déconnecté).
    fn has_session(&self) -> bool {
        true
    }
    /// Efface la session locale, SANS se déconnecter côté serveur : le
    /// launcher s'ouvre sur l'écran de connexion et les jetons des autres
    /// comptes restent valides.
    fn clear_session(&self) -> crate::Result<()>;
    /// Cible à lancer après la bascule (URI ou exécutable) et ses arguments.
    fn launch_target(&self) -> (String, Vec<String>);
}

pub fn all_providers() -> Vec<Box<dyn Provider>> {
    vec![Box::new(Epic), Box::new(Riot)]
}

pub fn find(id: &str) -> crate::Result<Box<dyn Provider>> {
    all_providers()
        .into_iter()
        .find(|p| p.id() == id)
        .ok_or_else(|| crate::Error::UnknownProvider(id.to_string()))
}

pub(crate) fn local_app_data() -> crate::Result<PathBuf> {
    dirs::data_local_dir().ok_or(crate::Error::NoDataDir)
}
