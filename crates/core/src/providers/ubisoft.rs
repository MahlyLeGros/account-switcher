use std::path::PathBuf;

use super::{local_app_data, Provider, SessionItem};
use crate::log;

/// Ubisoft Connect : la session « se souvenir de moi » est dans
/// `%LOCALAPPDATA%\Ubisoft Game Launcher\ConnectSecureStorage.dat`
/// (avec `user.dat`). On copie ces deux fichiers.
pub struct Ubisoft;

impl Provider for Ubisoft {
    fn id(&self) -> &'static str {
        "ubisoft"
    }

    fn display_name(&self) -> &'static str {
        "Ubisoft Connect"
    }

    fn session_items(&self) -> crate::Result<Vec<SessionItem>> {
        let d = data_dir()?;
        Ok(vec![
            SessionItem { key: "ConnectSecureStorage.dat", path: d.join("ConnectSecureStorage.dat"), required: true },
            SessionItem { key: "user.dat", path: d.join("user.dat"), required: false },
        ])
    }

    fn diagnostic_dirs(&self) -> Vec<PathBuf> {
        vec![]
    }

    fn diagnose_extra(&self) {
        log::line(format!("ubisoft : exe = {:?}", exe()));
        // Premier niveau seulement : le dossier contient un gros cache.
        let Ok(d) = data_dir() else { return };
        log::line(format!("ubisoft : {}", log::describe(&d)));
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                log::line(format!("    {}", log::describe(&e.path())));
            }
        }
    }

    fn processes(&self) -> &'static [&'static str] {
        &[
            "UbisoftConnect.exe",
            "upc.exe",
            "UplayWebCore.exe",
            "UbisoftGameLauncher.exe",
            "UbisoftGameLauncher64.exe",
        ]
    }

    fn launch_target(&self) -> (String, Vec<String>) {
        match exe() {
            Some(p) => (p.to_string_lossy().into_owned(), vec![]),
            None => ("uplay://".into(), vec![]),
        }
    }

    fn icon_source(&self) -> Option<PathBuf> {
        exe()
    }

    fn has_session(&self) -> bool {
        let found = data_dir()
            .ok()
            .and_then(|d| std::fs::metadata(d.join("ConnectSecureStorage.dat")).ok())
            .map(|m| m.len() > 0)
            .unwrap_or(false);
        log::line(format!("  ubisoft : session présente = {found}"));
        found
    }

    fn clear_session(&self) -> crate::Result<()> {
        for it in self.session_items()? {
            if it.path.exists() {
                std::fs::remove_file(&it.path)?;
                log::line(format!("  ubisoft : {} supprimé", it.key));
            }
        }
        Ok(())
    }
}

fn data_dir() -> crate::Result<PathBuf> {
    Ok(local_app_data()?.join("Ubisoft Game Launcher"))
}

fn exe() -> Option<PathBuf> {
    super::find_program(&[
        "Ubisoft\\Ubisoft Game Launcher\\UbisoftConnect.exe",
        "Ubisoft\\Ubisoft Game Launcher\\upc.exe",
    ])
}
