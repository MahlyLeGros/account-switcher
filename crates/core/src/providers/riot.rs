use std::path::PathBuf;

use super::{local_app_data, Provider, SessionItem};

/// Riot Client (League of Legends, Valorant, TFT…) : la session est stockée
/// dans le dossier `Riot Client\Data` (RiotGamesPrivateSettings.yaml et
/// fichiers associés). On sauvegarde tout le dossier Data.
pub struct Riot;

impl Provider for Riot {
    fn id(&self) -> &'static str {
        "riot"
    }

    fn display_name(&self) -> &'static str {
        "Riot Games"
    }

    fn session_items(&self) -> crate::Result<Vec<SessionItem>> {
        let rc = local_app_data()?.join("Riot Games").join("Riot Client");
        Ok(vec![SessionItem {
            key: "Data",
            path: rc.join("Data"),
            required: true,
        }])
    }

    fn required_files(&self) -> &'static [&'static str] {
        &["Data/RiotGamesPrivateSettings.yaml"]
    }

    fn processes(&self) -> &'static [&'static str] {
        &[
            "Riot Client.exe",
            "RiotClientServices.exe",
            "RiotClientUx.exe",
            "RiotClientUxRender.exe",
            "RiotClientCrashHandler.exe",
            "LeagueClient.exe",
            "LeagueClientUx.exe",
            "LeagueClientUxRender.exe",
        ]
    }

    fn games(&self) -> &'static [&'static str] {
        &[
            "League of Legends.exe",
            "VALORANT.exe",
            "VALORANT-Win64-Shipping.exe",
        ]
    }

    fn launch_target(&self) -> (String, Vec<String>) {
        (riot_client_path(), vec![])
    }

    fn icon_source(&self) -> Option<PathBuf> {
        Some(PathBuf::from(riot_client_path().replace('/', "\\"))).filter(|p| p.exists())
    }

    fn has_session(&self) -> bool {
        private_settings()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .is_some_and(|s| has_riot_session(&s))
    }
    fn prepare_login(&self, staged: &std::path::Path) -> crate::Result<()> {
        let settings = staged.join("RiotGamesPrivateSettings.yaml");
        if settings.try_exists()? {
            std::fs::remove_file(settings)?;
        }
        Ok(())
    }
}
/// Session présente si le fichier contient un cookie `ssid` (ancien format)
/// ou un `refresh_token` non vide (format actuel, sous psl.authorization).
fn has_riot_session(yaml: &str) -> bool {
    yaml.lines().any(|line| {
        matches!(
            line.trim().trim_start_matches("- "),
            "name: ssid" | "name: \"ssid\""
        )
    }) || yaml.lines().any(|l| {
        l.trim()
            .strip_prefix("refresh_token:")
            .map(|v| v.trim().trim_matches('"').len() > 20)
            .unwrap_or(false)
    })
}

fn private_settings() -> Option<PathBuf> {
    local_app_data().ok().map(|d| {
        d.join("Riot Games")
            .join("Riot Client")
            .join("Data")
            .join("RiotGamesPrivateSettings.yaml")
    })
}

/// Lit le chemin de RiotClientServices.exe dans
/// `C:\ProgramData\Riot Games\RiotClientInstalls.json` (clé `rc_default`).
fn riot_client_path() -> String {
    let fallback = r"C:\Riot Games\Riot Client\RiotClientServices.exe".to_string();
    let program_data = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    let json = PathBuf::from(program_data)
        .join("Riot Games")
        .join("RiotClientInstalls.json");
    let found = std::fs::read_to_string(&json)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| {
            v.get("rc_default")
                .and_then(|p| p.as_str())
                .map(str::to_string)
        });
    found.unwrap_or(fallback).replace('/', "\\")
}
#[cfg(test)]
mod tests {
    #[test]
    fn session_detection() {
        assert!(super::has_riot_session("psl:\n  authorization:\n    riot-client:\n      refresh_token: eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9\n"));
        assert!(!super::has_riot_session(
            "psl:\n  authorization:\n    riot-client:\n      refresh_token: \"\"\n"
        ));
        assert!(super::has_riot_session("cookies:\n  - name: ssid\n"));
    }
}
