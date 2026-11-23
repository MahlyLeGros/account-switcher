use std::path::PathBuf;

use super::{local_app_data, Provider, SessionItem};
use crate::log;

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
        Ok(vec![SessionItem { key: "Data", path: rc.join("Data"), required: true }])
    }

    fn diagnostic_dirs(&self) -> Vec<PathBuf> {
        local_app_data()
            .map(|d| vec![d.join("Riot Games").join("Riot Client")])
            .unwrap_or_default()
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

    fn needs_admin(&self) -> bool {
        true
    }

    fn has_session(&self) -> bool {
        let found = private_settings()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| has_riot_session(&s))
            .unwrap_or(false);
        log::line(format!("  riot : session présente = {found}"));
        found
    }

    fn clear_session(&self) -> crate::Result<()> {
        if let Some(p) = private_settings() {
            if p.exists() {
                std::fs::remove_file(&p)?;
                log::line("  riot : RiotGamesPrivateSettings.yaml supprimé");
            }
        }
        Ok(())
    }
}

/// Écrit dans le journal la STRUCTURE de RiotGamesPrivateSettings.yaml :
/// les noms de clés et les noms de cookies, jamais les valeurs.
pub fn riot_structure_log() {
    let Some(p) = private_settings() else { return };
    let Ok(text) = std::fs::read_to_string(&p) else {
        log::line("riot yaml : illisible ou absent");
        return;
    };
    log::line(format!("riot yaml : {} lignes, structure :", text.lines().count()));
    for line in text.lines() {
        let indent = line.len() - line.trim_start().len();
        let t = line.trim().trim_start_matches("- ");
        let Some((key, value)) = t.split_once(':') else { continue };
        let shown = if key == "name" { format!("name: {}", value.trim()) } else { format!("{key}: <{} car.>", value.trim().len()) };
        log::line(format!("  {}{}", " ".repeat(indent), shown));
    }
}

/// Session présente si le fichier contient un cookie `ssid` (ancien format)
/// ou un `refresh_token` non vide (format actuel, sous psl.authorization).
fn has_riot_session(yaml: &str) -> bool {
    yaml.contains("ssid")
        || yaml.lines().any(|l| {
            l.trim()
                .strip_prefix("refresh_token:")
                .map(|v| v.trim().trim_matches('"').len() > 20)
                .unwrap_or(false)
        })
}

#[cfg(test)]
mod tests {
    #[test]
    fn session_detection() {
        assert!(super::has_riot_session("psl:\n  authorization:\n    riot-client:\n      refresh_token: eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9\n"));
        assert!(!super::has_riot_session("psl:\n  authorization:\n    riot-client:\n      refresh_token: \"\"\n"));
        assert!(super::has_riot_session("cookies:\n  - name: ssid\n"));
    }
}

fn private_settings() -> Option<PathBuf> {
    local_app_data()
        .ok()
        .map(|d| d.join("Riot Games").join("Riot Client").join("Data").join("RiotGamesPrivateSettings.yaml"))
}

/// Lit le chemin de RiotClientServices.exe dans
/// `C:\ProgramData\Riot Games\RiotClientInstalls.json` (clé `rc_default`).
fn riot_client_path() -> String {
    let fallback = r"C:\Riot Games\Riot Client\RiotClientServices.exe".to_string();
    let program_data = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    let json = PathBuf::from(program_data).join("Riot Games").join("RiotClientInstalls.json");
    let found = std::fs::read_to_string(&json)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("rc_default").and_then(|p| p.as_str()).map(str::to_string));
    match found {
        Some(p) => p,
        None => {
            log::line(format!("  {} illisible, chemin par défaut", json.display()));
            fallback
        }
    }
}
