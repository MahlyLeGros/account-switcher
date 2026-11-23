use std::path::PathBuf;

use super::{mask, Provider, SessionItem};
use crate::log;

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

    fn diagnostic_dirs(&self) -> Vec<PathBuf> {
        vec![]
    }

    fn processes(&self) -> &'static [&'static str] {
        &["Battle.net.exe", "Battle.net Launcher.exe"]
    }

    fn launch_target(&self) -> (String, Vec<String>) {
        let exe = exe().unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)\Battle.net\Battle.net Launcher.exe"));
        (exe.to_string_lossy().into_owned(), vec![])
    }

    fn icon_source(&self) -> Option<PathBuf> {
        super::find_program(&["Battle.net\\Battle.net.exe"]).or_else(exe)
    }

    fn has_session(&self) -> bool {
        self.remembered_account().is_some()
    }

    fn clear_session(&self) -> crate::Result<()> {
        // Liste vide : Battle.net s'ouvre sur l'écran de connexion. Les autres
        // comptes sont remis dans la liste quand on rebascule dessus.
        let (path, text) = read_config().ok_or_else(|| crate::Error::NotLoggedIn("Battle.net".into()))?;
        if let Some(updated) = set_saved_names(&text, &[]) {
            std::fs::write(&path, updated)?;
            log::line("  battle.net : liste des comptes mémorisés vidée");
        }
        Ok(())
    }

    fn account_based(&self) -> bool {
        true
    }

    fn remembered_account(&self) -> Option<String> {
        let (_, text) = read_config()?;
        saved_names(&text)?.into_iter().next()
    }

    fn select_account(&self, account: &str) -> crate::Result<()> {
        let (path, text) = read_config().ok_or_else(|| crate::Error::AccountForgotten("Battle.net".into()))?;
        let mut names: Vec<String> = saved_names(&text)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| !n.eq_ignore_ascii_case(account))
            .collect();
        names.insert(0, account.to_string());
        let updated = set_saved_names(&text, &names).ok_or_else(|| {
            log::line("  battle.net : clé SavedAccountNames introuvable dans Battle.net.config");
            crate::Error::AccountForgotten("Battle.net".into())
        })?;
        std::fs::write(&path, updated)?;
        log::line(format!("  battle.net : {} mis en premier ({} compte(s) mémorisé(s))", mask(account), names.len()));
        Ok(())
    }

    fn diagnose_extra(&self) {
        log::line(format!("battle.net : exe = {:?}", exe()));
        match read_config() {
            Some((p, text)) => {
                let names = saved_names(&text);
                log::line(format!(
                    "battle.net : {} -> SavedAccountNames {}",
                    p.display(),
                    match names {
                        Some(n) => format!("{:?}", n.iter().map(|a| mask(a)).collect::<Vec<_>>()),
                        None => "ABSENT".into(),
                    }
                ));
            }
            None => log::line("battle.net : Battle.net.config introuvable"),
        }
    }
}

fn exe() -> Option<PathBuf> {
    super::find_program(&["Battle.net\\Battle.net Launcher.exe", "Battle.net\\Battle.net.exe"])
}

fn read_config() -> Option<(PathBuf, String)> {
    let p = dirs::config_dir()?.join("Battle.net").join("Battle.net.config");
    let text = std::fs::read_to_string(&p).ok()?;
    Some((p, text))
}

const KEY: &str = "\"SavedAccountNames\"";

/// Position (début, fin) de la valeur texte de SavedAccountNames, guillemets exclus.
fn value_span(text: &str) -> Option<(usize, usize)> {
    let k = text.find(KEY)? + KEY.len();
    let rest = &text[k..];
    let colon = rest.find(':')?;
    let after = &rest[colon + 1..];
    let open = after.find('"')?;
    if !after[..open].trim().is_empty() {
        return None;
    }
    let start = k + colon + 1 + open + 1;
    let len = text[start..].find('"')?;
    Some((start, start + len))
}

fn saved_names(text: &str) -> Option<Vec<String>> {
    let (a, b) = value_span(text)?;
    Some(text[a..b].split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect())
}

fn set_saved_names(text: &str, names: &[String]) -> Option<String> {
    let (a, b) = value_span(text)?;
    Some(format!("{}{}{}", &text[..a], names.join(","), &text[b..]))
}

#[cfg(test)]
mod tests {
    const CFG: &str = "{\n    \"Client\": {\n        \"AutoLogin\": \"true\",\n        \"SavedAccountNames\": \"un@mail.com,deux@mail.com\",\n        \"Sound\": {}\n    }\n}\n";

    #[test]
    fn reorder() {
        assert_eq!(super::saved_names(CFG).unwrap(), vec!["un@mail.com", "deux@mail.com"]);
        let out = super::set_saved_names(CFG, &["deux@mail.com".into(), "un@mail.com".into()]).unwrap();
        assert!(out.contains("\"SavedAccountNames\": \"deux@mail.com,un@mail.com\","));
        assert!(out.contains("\"AutoLogin\": \"true\""));
        let empty = super::set_saved_names(CFG, &[]).unwrap();
        assert!(super::saved_names(&empty).unwrap().is_empty());
        assert!(super::saved_names("{}").is_none());
    }
}
