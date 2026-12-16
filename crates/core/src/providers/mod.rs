//! Un `Provider` décrit un launcher : où sont ses fichiers de session,
//! quels processus fermer, et comment le relancer.

mod battlenet;
mod epic;
mod riot;
mod steam;
mod ubisoft;

use std::path::PathBuf;

pub use battlenet::BattleNet;
pub use epic::Epic;
pub use riot::Riot;
pub use steam::Steam;
pub use ubisoft::Ubisoft;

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
    /// Chemins internes indispensables, y compris dans les sauvegardes historiques.
    fn required_files(&self) -> &'static [&'static str] {
        &[]
    }
    /// Certaines préférences locales doivent survivre à l'absence d'une copie.
    fn preserve_settings(&self) -> bool {
        false
    }
    /// Processus à fermer avant de toucher aux fichiers.
    fn processes(&self) -> &'static [&'static str];
    /// Exe du launcher installé, dont on affiche l'icône dans l'interface.
    fn icon_source(&self) -> Option<PathBuf> {
        None
    }
    /// Jeux à ne jamais interrompre pendant une bascule.
    fn games(&self) -> &'static [&'static str] {
        &[]
    }
    /// Vrai si les fichiers actuels contiennent une session connectée
    /// (on ne met jamais à jour un profil avec un état déconnecté).
    fn has_session(&self) -> bool {
        true
    }
    /// Efface uniquement les données de connexion de la copie de travail.
    fn prepare_login(&self, _staged: &std::path::Path) -> crate::Result<()> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported).into())
    }
    /// Pour les launchers qui gèrent leur propre liste de comptes.
    fn clear_session(&self) -> crate::Result<()> {
        Ok(())
    }
    /// Cible à lancer après la bascule (URI ou exécutable) et ses arguments.
    fn launch_target(&self) -> (String, Vec<String>);

    /// Vrai pour les launchers qui gardent eux-mêmes plusieurs comptes en
    /// mémoire (Steam, Battle.net) : on ne copie aucun fichier de session,
    /// on retient seulement QUEL compte le launcher doit ouvrir.
    fn account_based(&self) -> bool {
        false
    }
    /// Compte actuellement choisi dans le launcher (launchers `account_based`).
    fn remembered_account(&self) -> Option<String> {
        None
    }
    /// Demande au launcher (fermé) d'ouvrir ce compte au prochain démarrage.
    fn select_account(&self, _account: &str) -> crate::Result<()> {
        Ok(())
    }
}

pub fn all_providers() -> Vec<Box<dyn Provider>> {
    vec![
        Box::new(Epic),
        Box::new(Riot),
        Box::new(Steam),
        Box::new(BattleNet),
        Box::new(Ubisoft),
    ]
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

/// Premier exe existant parmi des chemins relatifs à Program Files (x86) / Program Files.
pub(crate) fn find_program(rel: &[&str]) -> Option<PathBuf> {
    let mut roots = vec![];
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(v) = std::env::var(var) {
            roots.push(PathBuf::from(v));
        }
    }
    roots.push(PathBuf::from(r"C:\Program Files (x86)"));
    roots.push(PathBuf::from(r"C:\Program Files"));
    rel.iter()
        .flat_map(|r| roots.iter().map(move |root| root.join(r)))
        .find(|p| p.exists())
}
