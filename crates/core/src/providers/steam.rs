use std::path::PathBuf;

use super::{mask, Provider, SessionItem};
use crate::{log, process};

const REG_KEY: &str = r"HKCU\Software\Valve\Steam";

/// Steam garde lui-même plusieurs comptes en mémoire (« se souvenir de
/// moi ») dans `config\loginusers.vdf`. Pour basculer, on fait comme Steam
/// quand on choisit un compte dans sa liste : la valeur de registre
/// `AutoLoginUser` et l'indicateur `MostRecent` désignent le compte à ouvrir.
/// Aucun fichier de session n'est copié.
pub struct Steam;

impl Provider for Steam {
    fn id(&self) -> &'static str {
        "steam"
    }

    fn display_name(&self) -> &'static str {
        "Steam"
    }

    fn session_items(&self) -> crate::Result<Vec<SessionItem>> {
        Ok(vec![])
    }

    fn diagnostic_dirs(&self) -> Vec<PathBuf> {
        vec![]
    }

    fn processes(&self) -> &'static [&'static str] {
        &["steam.exe", "steamwebhelper.exe"]
    }

    fn launch_target(&self) -> (String, Vec<String>) {
        match steam_exe() {
            Some(p) => (p.to_string_lossy().into_owned(), vec![]),
            None => ("steam://open/main".into(), vec![]),
        }
    }

    fn icon_source(&self) -> Option<PathBuf> {
        steam_exe()
    }

    fn has_session(&self) -> bool {
        self.remembered_account().is_some()
    }

    fn clear_session(&self) -> crate::Result<()> {
        // Steam s'ouvre alors sur sa liste de comptes, avec « Ajouter un compte ».
        process::reg_set(REG_KEY, "AutoLoginUser", "REG_SZ", "")?;
        log::line("  steam : AutoLoginUser vidé, Steam affichera le choix du compte");
        Ok(())
    }

    fn account_based(&self) -> bool {
        true
    }

    fn remembered_account(&self) -> Option<String> {
        process::reg_query(REG_KEY, "AutoLoginUser").filter(|s| !s.trim().is_empty())
    }

    fn select_account(&self, account: &str) -> crate::Result<()> {
        let path = login_users().ok_or_else(|| crate::Error::AccountForgotten("Steam".into()))?;
        let text = std::fs::read_to_string(&path)?;
        let Some(updated) = make_most_recent(&text, account) else {
            log::line(format!("  steam : {} absent de loginusers.vdf", mask(account)));
            return Err(crate::Error::AccountForgotten("Steam".into()));
        };
        std::fs::write(&path, updated)?;
        process::reg_set(REG_KEY, "AutoLoginUser", "REG_SZ", account)?;
        process::reg_set(REG_KEY, "RememberPassword", "REG_DWORD", "1")?;
        log::line(format!("  steam : compte {} choisi pour le prochain démarrage", mask(account)));
        Ok(())
    }

    fn diagnose_extra(&self) {
        log::line(format!("steam : exe = {:?}", steam_exe()));
        log::line(format!("steam : compte auto = {:?}", self.remembered_account().map(|a| mask(&a))));
        match login_users().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(text) => {
                for u in parse_users(&text) {
                    let get = |k: &str| u.1.iter().find(|(kk, _)| kk.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str()).unwrap_or("-");
                    log::line(format!(
                        "  compte mémorisé {} : RememberPassword={} MostRecent={} AllowAutoLogin={}",
                        mask(get("AccountName")),
                        get("RememberPassword"),
                        get("MostRecent"),
                        get("AllowAutoLogin")
                    ));
                }
            }
            None => log::line("steam : loginusers.vdf introuvable"),
        }
    }
}

fn steam_dir() -> Option<PathBuf> {
    process::reg_query(REG_KEY, "SteamPath")
        .map(|p| PathBuf::from(p.replace('/', "\\")))
        .filter(|p| p.exists())
        .or_else(|| super::find_program(&["Steam\\steam.exe"]).and_then(|p| p.parent().map(PathBuf::from)))
}

fn steam_exe() -> Option<PathBuf> {
    steam_dir().map(|d| d.join("steam.exe")).filter(|p| p.exists())
}

fn login_users() -> Option<PathBuf> {
    steam_dir().map(|d| d.join("config").join("loginusers.vdf")).filter(|p| p.exists())
}

type User = (String, Vec<(String, String)>);

/// Lit les blocs de `loginusers.vdf` : "users" { "<steamid>" { "clé" "valeur" … } … }.
fn parse_users(text: &str) -> Vec<User> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' => tokens.push(c.to_string()),
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => {
                            if let Some(n) = chars.next() {
                                s.push('\\');
                                s.push(n);
                            }
                        }
                        '"' => break,
                        _ => s.push(c),
                    }
                }
                tokens.push(format!("\"{s}"));
            }
            _ => {}
        }
    }
    // tokens : "users { "id { "k "v ... } ... }
    let mut users = Vec::new();
    let mut i = 0;
    while i < tokens.len() && tokens[i] != "{" {
        i += 1;
    }
    i += 1;
    while i + 1 < tokens.len() {
        if tokens[i] == "}" {
            break;
        }
        let id = tokens[i].trim_start_matches('"').to_string();
        if tokens[i + 1] != "{" {
            break;
        }
        i += 2;
        let mut kv = Vec::new();
        while i + 1 < tokens.len() && tokens[i] != "}" {
            kv.push((tokens[i][1..].to_string(), tokens[i + 1][1..].to_string()));
            i += 2;
        }
        i += 1;
        users.push((id, kv));
    }
    users
}

fn write_users(users: &[User]) -> String {
    let mut out = String::from("\"users\"\n{\n");
    for (id, kv) in users {
        out.push_str(&format!("\t\"{id}\"\n\t{{\n"));
        for (k, v) in kv {
            out.push_str(&format!("\t\t\"{k}\"\t\t\"{v}\"\n"));
        }
        out.push_str("\t}\n");
    }
    out.push_str("}\n");
    out
}

fn set(kv: &mut Vec<(String, String)>, key: &str, value: &str) {
    match kv.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
        Some(e) => e.1 = value.to_string(),
        None => kv.push((key.to_string(), value.to_string())),
    }
}

/// Marque `account` comme compte le plus récent (et autorisé à se connecter
/// tout seul), les autres non. None si Steam ne connaît pas ce compte.
fn make_most_recent(text: &str, account: &str) -> Option<String> {
    let mut users = parse_users(text);
    let is_target = |kv: &Vec<(String, String)>| {
        kv.iter().any(|(k, v)| k.eq_ignore_ascii_case("AccountName") && v.eq_ignore_ascii_case(account))
    };
    if !users.iter().any(|u| is_target(&u.1)) {
        return None;
    }
    for (_, kv) in &mut users {
        if is_target(kv) {
            set(kv, "MostRecent", "1");
            set(kv, "AllowAutoLogin", "1");
            set(kv, "RememberPassword", "1");
        } else {
            set(kv, "MostRecent", "0");
        }
    }
    Some(write_users(&users))
}

#[cfg(test)]
mod tests {
    const VDF: &str = "\"users\"\n{\n\t\"7656119800000001\"\n\t{\n\t\t\"AccountName\"\t\t\"alpha\"\n\t\t\"PersonaName\"\t\t\"Alpha \\\"A\\\"\"\n\t\t\"RememberPassword\"\t\t\"1\"\n\t\t\"MostRecent\"\t\t\"1\"\n\t\t\"Timestamp\"\t\t\"1700000000\"\n\t}\n\t\"7656119800000002\"\n\t{\n\t\t\"AccountName\"\t\t\"beta\"\n\t\t\"PersonaName\"\t\t\"Beta\"\n\t\t\"RememberPassword\"\t\t\"1\"\n\t\t\"MostRecent\"\t\t\"0\"\n\t\t\"AllowAutoLogin\"\t\t\"0\"\n\t}\n}\n";

    #[test]
    fn switch_most_recent() {
        let out = super::make_most_recent(VDF, "beta").unwrap();
        let users = super::parse_users(&out);
        assert_eq!(users.len(), 2);
        let get = |i: usize, k: &str| users[i].1.iter().find(|(kk, _)| kk == k).unwrap().1.clone();
        assert_eq!(get(0, "MostRecent"), "0");
        assert_eq!(get(1, "MostRecent"), "1");
        assert_eq!(get(1, "AllowAutoLogin"), "1");
        assert_eq!(get(0, "PersonaName"), "Alpha \\\"A\\\"");
        assert_eq!(get(0, "Timestamp"), "1700000000");
        assert!(super::make_most_recent(VDF, "inconnu").is_none());
        // relire le résultat donne la même chose
        assert_eq!(super::make_most_recent(&out, "beta").unwrap(), out);
    }
}
