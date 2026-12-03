use std::path::PathBuf;

use super::{local_app_data, Provider, SessionItem};
use crate::log;

/// Roblox (appli Roblox / Roblox Player sous Windows) : la connexion de
/// l'appli est gardée dans `%LOCALAPPDATA%\Roblox\LocalStorage\RobloxCookies.dat`,
/// avec `appStorage.json` (compte affiché). On copie ces fichiers, rien d'autre.
/// Les jeux lancés depuis le site web utilisent le compte du navigateur,
/// pas celui-ci.
pub struct Roblox;

impl Provider for Roblox {
    fn id(&self) -> &'static str {
        "roblox"
    }

    fn display_name(&self) -> &'static str {
        "Roblox"
    }

    fn session_items(&self) -> crate::Result<Vec<SessionItem>> {
        let d = storage_dir()?;
        Ok(vec![
            SessionItem { key: "RobloxCookies.dat", path: d.join("RobloxCookies.dat"), required: true },
            SessionItem { key: "appStorage.json", path: d.join("appStorage.json"), required: false },
        ])
    }

    fn diagnostic_dirs(&self) -> Vec<PathBuf> {
        vec![]
    }

    fn diagnose_extra(&self) {
        log::line(format!("roblox : exe = {:?}", exe()));
        // Noms et tailles seulement, jamais le contenu.
        let Ok(d) = storage_dir() else { return };
        log::line(format!("roblox : {}", log::describe(&d)));
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                log::line(format!("    {}", log::describe(&e.path())));
            }
        }
    }

    fn processes(&self) -> &'static [&'static str] {
        &["RobloxPlayerBeta.exe", "RobloxPlayerLauncher.exe", "RobloxCrashHandler.exe"]
    }

    fn launch_target(&self) -> (String, Vec<String>) {
        // Sans argument, le Roblox Player ouvre l'appli Roblox (accueil).
        match exe() {
            Some(p) => (p.to_string_lossy().into_owned(), vec![]),
            None => ("roblox://".into(), vec![]),
        }
    }

    fn icon_source(&self) -> Option<PathBuf> {
        exe()
    }

    fn has_session(&self) -> bool {
        let found = storage_dir()
            .ok()
            .and_then(|d| std::fs::metadata(d.join("RobloxCookies.dat")).ok())
            .map(|m| m.len() > 0)
            .unwrap_or(false);
        log::line(format!("  roblox : session présente = {found}"));
        found
    }

    fn clear_session(&self) -> crate::Result<()> {
        // Efface seulement la copie locale : aucune déconnexion côté Roblox.
        for it in self.session_items()? {
            if it.path.exists() {
                std::fs::remove_file(&it.path)?;
                log::line(format!("  roblox : {} supprimé", it.key));
            }
        }
        Ok(())
    }
}

fn storage_dir() -> crate::Result<PathBuf> {
    Ok(local_app_data()?.join("Roblox").join("LocalStorage"))
}

/// `RobloxPlayerBeta.exe` de la version installée la plus récente.
fn exe() -> Option<PathBuf> {
    let mut roots = vec![];
    if let Ok(l) = local_app_data() {
        roots.push(l.join("Roblox").join("Versions"));
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(v) = std::env::var(var) {
            roots.push(PathBuf::from(v).join("Roblox").join("Versions"));
        }
    }
    roots
        .iter()
        .filter_map(|r| std::fs::read_dir(r).ok())
        .flat_map(|rd| rd.flatten())
        .map(|e| e.path().join("RobloxPlayerBeta.exe"))
        .filter(|p| p.exists())
        .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
}
