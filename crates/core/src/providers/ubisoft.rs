use std::path::PathBuf;

use super::{local_app_data, Provider, SessionItem};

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
            SessionItem {
                key: "ConnectSecureStorage.dat",
                path: d.join("ConnectSecureStorage.dat"),
                required: true,
            },
            SessionItem {
                key: "user.dat",
                path: d.join("user.dat"),
                required: false,
            },
        ])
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
        data_dir()
            .ok()
            .and_then(|d| std::fs::metadata(d.join("ConnectSecureStorage.dat")).ok())
            .map(|m| m.len() > 0)
            .unwrap_or(false)
    }

    fn prepare_login(&self, staged: &std::path::Path) -> crate::Result<()> {
        std::fs::remove_file(staged)?;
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
