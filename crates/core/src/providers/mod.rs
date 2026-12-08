//! Un `Provider` décrit un launcher : où sont ses fichiers de session,
//! quels processus fermer, et comment le relancer.

mod battlenet;
mod epic;
mod riot;
pub mod roblox;
mod steam;
mod ubisoft;

use std::path::PathBuf;

pub use epic::{is_new_launcher as epic_is_new_launcher, session_fingerprint, Epic};
pub use battlenet::BattleNet;
pub use riot::{riot_structure_log, Riot};
pub use roblox::Roblox;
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
    /// Appelé juste avant de copier les fichiers de session dans un profil
    /// (pour préparer une session qui n'est pas un simple fichier).
    fn before_save(&self) -> crate::Result<()> {
        Ok(())
    }
    /// Appelé après la copie (réussie ou non) : nettoie ce que `before_save` a préparé.
    fn after_save(&self) {}
    /// Appelé après la restauration des fichiers d'un profil, launcher fermé.
    fn after_restore(&self) -> crate::Result<()> {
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
    /// Lignes de diagnostic propres au launcher (jamais de jeton ni d'e-mail en clair).
    fn diagnose_extra(&self) {}
}

pub fn all_providers() -> Vec<Box<dyn Provider>> {
    vec![Box::new(Epic), Box::new(Riot), Box::new(Steam), Box::new(BattleNet), Box::new(Ubisoft), Box::new(Roblox)]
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
    rel.iter().flat_map(|r| roots.iter().map(move |root| root.join(r))).find(|p| p.exists())
}

/// Masque un identifiant pour le journal : « ma***@gmail.com », « ab*** ».
pub(crate) fn mask(id: &str) -> String {
    let (user, domain) = id.split_once('@').map(|(u, d)| (u, format!("@{d}"))).unwrap_or((id, String::new()));
    let keep: String = user.chars().take(2).collect();
    format!("{keep}***{domain}")
}
