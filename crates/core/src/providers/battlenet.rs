use std::path::PathBuf;

use super::{Provider, SessionItem};
use crate::files;
/// Battle.net garde la liste des comptes mémorisés dans
/// `%APPDATA%\Battle.net\Battle.net.config` (clé `SavedAccountNames`, e-mails
/// séparés par des virgules) et ouvre le premier. Pour basculer, on met le
/// compte voulu en tête de liste, comme quand on le choisit dans Battle.net.
pub struct BattleNet;

impl Provider for BattleNet {
    fn id(&self) -> &'static str {
        "battlenet"
    }

    fn display_name(&self) -> &'static str {
        "Battle.net"
    }

    fn session_items(&self) -> crate::Result<Vec<SessionItem>> {
        Ok(vec![])
    }

    fn processes(&self) -> &'static [&'static str] {
        &["Battle.net.exe", "Battle.net Launcher.exe"]
    }

    fn launch_target(&self) -> (String, Vec<String>) {
        let exe = exe().unwrap_or_else(|| {
            PathBuf::from(r"C:\Program Files (x86)\Battle.net\Battle.net Launcher.exe")
        });
        (exe.to_string_lossy().into_owned(), vec![])
    }

    fn icon_source(&self) -> Option<PathBuf> {
        super::find_program(&["Battle.net\\Battle.net.exe"]).or_else(exe)
    }

    fn has_session(&self) -> bool {
        self.remembered_account().is_some()
    }

    // Le choix « Ajouter un compte » se fait dans Battle.net.
    // Ne jamais vider la liste pour forcer une nouvelle connexion.
    fn account_based(&self) -> bool {
        true
    }

    fn remembered_account(&self) -> Option<String> {
        let (_, text) = read_config()?;
        saved_names(&text)?.into_iter().next()
    }

    fn select_account(&self, account: &str) -> crate::Result<()> {
        let (path, text) =
            read_config().ok_or_else(|| crate::Error::AccountForgotten("Battle.net".into()))?;
        let mut names: Vec<String> = saved_names(&text)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| !n.eq_ignore_ascii_case(account))
            .collect();
        names.insert(0, account.to_string());
        let updated = set_saved_names(&text, &names)
            .ok_or_else(|| crate::Error::AccountForgotten("Battle.net".into()))?;
        files::write(&path, updated)?;
        Ok(())
    }
}

fn exe() -> Option<PathBuf> {
    super::find_program(&[
        "Battle.net\\Battle.net Launcher.exe",
        "Battle.net\\Battle.net.exe",
    ])
}

fn read_config() -> Option<(PathBuf, String)> {
    let p = dirs::config_dir()?
        .join("Battle.net")
        .join("Battle.net.config");
    files::check(&p).ok()?;
    let text = std::fs::read_to_string(&p).ok()?;
    Some((p, text))
}

fn saved_names(text: &str) -> Option<Vec<String>> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    Some(
        v.get("Client")?
            .get("SavedAccountNames")?
            .as_str()?
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

fn set_saved_names(text: &str, names: &[String]) -> Option<String> {
    if names
        .iter()
        .any(|n| n.contains(',') || n.chars().any(char::is_control))
    {
        return None;
    }
    let mut v: serde_json::Value = serde_json::from_str(text).ok()?;
    let field = v.get_mut("Client")?.get_mut("SavedAccountNames")?;
    field.as_str()?;
    *field = names.join(",").into();
    serde_json::to_string_pretty(&v).ok()
}
#[cfg(test)]
mod tests {
    const CFG: &str = "{\n    \"Client\": {\n        \"AutoLogin\": \"true\",\n        \"SavedAccountNames\": \"un@mail.com,deux@mail.com\",\n        \"Sound\": {}\n    }\n}\n";

    #[test]
    fn reorder() {
        assert_eq!(
            super::saved_names(CFG).unwrap(),
            vec!["un@mail.com", "deux@mail.com"]
        );
        let out =
            super::set_saved_names(CFG, &["deux@mail.com".into(), "un@mail.com".into()]).unwrap();
        assert_eq!(
            super::saved_names(&out).unwrap(),
            vec!["deux@mail.com", "un@mail.com"]
        );
        assert!(out.contains("\"AutoLogin\": \"true\""));
        let empty = super::set_saved_names(CFG, &[]).unwrap();
        assert!(super::saved_names(&empty).unwrap().is_empty());
        assert!(super::saved_names("{}").is_none());
    }
}
