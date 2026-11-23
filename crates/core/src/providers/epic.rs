use std::path::PathBuf;

use super::{local_app_data, Provider, SessionItem};
use crate::log;

/// Epic Games Launcher : la session « se souvenir de moi » est stockée dans
/// la section [RememberMe] de GameUserSettings.ini (dossier Windows, ou
/// WindowsEditor selon les versions).
pub struct Epic;

impl Provider for Epic {
    fn id(&self) -> &'static str {
        "epic"
    }

    fn display_name(&self) -> &'static str {
        "Epic Games"
    }

    fn session_items(&self) -> crate::Result<Vec<SessionItem>> {
        let cfg = local_app_data()?.join("EpicGamesLauncher").join("Saved").join("Config");
        Ok(vec![
            SessionItem {
                key: "Windows_GameUserSettings.ini",
                path: cfg.join("Windows").join("GameUserSettings.ini"),
                required: false,
            },
            SessionItem {
                key: "WindowsEditor_GameUserSettings.ini",
                path: cfg.join("WindowsEditor").join("GameUserSettings.ini"),
                required: false,
            },
        ])
    }

    fn diagnostic_dirs(&self) -> Vec<PathBuf> {
        local_app_data()
            .map(|d| vec![d.join("EpicGamesLauncher").join("Saved").join("Config")])
            .unwrap_or_default()
    }

    fn processes(&self) -> &'static [&'static str] {
        &["EpicGamesLauncher.exe", "EpicWebHelper.exe"]
    }

    fn launch_target(&self) -> (String, Vec<String>) {
        ("com.epicgames.launcher://".to_string(), vec![])
    }

    fn icon_source(&self) -> Option<PathBuf> {
        let mut roots = vec![];
        for var in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Ok(v) = std::env::var(var) {
                roots.push(PathBuf::from(v));
            }
        }
        roots.push(PathBuf::from(r"C:\Program Files (x86)"));
        roots
            .into_iter()
            .flat_map(|r| {
                ["Win64", "Win32"].map(|arch| {
                    r.join("Epic Games").join("Launcher").join("Portal").join("Binaries").join(arch).join("EpicGamesLauncher.exe")
                })
            })
            .find(|p| p.exists())
    }

    fn has_session(&self) -> bool {
        let items = self.session_items().unwrap_or_default();
        let found = items.iter().any(|it| {
            std::fs::read_to_string(&it.path).map(|s| remember_me_len(&s) > 0).unwrap_or(false)
        });
        log::line(format!("  epic : session « se souvenir de moi » présente = {found}"));
        found
    }

    fn clear_session(&self) -> crate::Result<()> {
        for it in self.session_items()? {
            let Ok(text) = std::fs::read_to_string(&it.path) else { continue };
            let (cleaned, removed) = strip_remember_me(&text);
            log::line(format!("  epic : {} -> {removed} ligne(s) Data retirée(s) de [RememberMe]", it.key));
            if removed > 0 {
                std::fs::write(&it.path, cleaned)?;
            }
        }
        Ok(())
    }
}

/// Résumé non réversible de la session d'un fichier ini, pour le journal :
/// longueur de `Data=` et empreinte courte (pour comparer deux profils sans
/// jamais écrire le jeton).
pub fn session_fingerprint(path: &std::path::Path) -> String {
    use std::hash::{Hash, Hasher};
    let Ok(text) = std::fs::read_to_string(path) else { return "illisible".into() };
    let n = remember_me_len(&text);
    if n == 0 {
        return "PAS de session (déconnecté)".into();
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    remember_me_value(&text).hash(&mut h);
    format!("session de {n} caractères, empreinte {:04x}", h.finish() & 0xffff)
}

fn remember_me_value(ini: &str) -> &str {
    let mut in_section = false;
    for line in ini.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_section = t.eq_ignore_ascii_case("[RememberMe]");
        } else if in_section {
            if let Some(v) = t.strip_prefix("Data=") {
                return v.trim();
            }
        }
    }
    ""
}

/// Longueur de la valeur `Data=` dans la section [RememberMe] (0 si absente).
fn remember_me_len(ini: &str) -> usize {
    let mut in_section = false;
    for line in ini.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_section = t.eq_ignore_ascii_case("[RememberMe]");
        } else if in_section {
            if let Some(v) = t.strip_prefix("Data=") {
                return v.trim().len();
            }
        }
    }
    0
}

/// Retire les lignes `Data=` de la section [RememberMe].
fn strip_remember_me(ini: &str) -> (String, usize) {
    let mut in_section = false;
    let mut removed = 0;
    let mut out = String::with_capacity(ini.len());
    for line in ini.split_inclusive('\n') {
        let t = line.trim();
        if t.starts_with('[') {
            in_section = t.eq_ignore_ascii_case("[RememberMe]");
        } else if in_section && t.starts_with("Data=") {
            removed += 1;
            continue;
        }
        out.push_str(line);
    }
    (out, removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remember_me() {
        let ini = "[A]\r\nData=x\r\n[RememberMe]\r\nEnable=True\r\nData=abc\r\n[B]\r\nk=v\r\n";
        assert_eq!(remember_me_len(ini), 3);
        let (out, n) = strip_remember_me(ini);
        assert_eq!(n, 1);
        assert_eq!(out, "[A]\r\nData=x\r\n[RememberMe]\r\nEnable=True\r\n[B]\r\nk=v\r\n");
        assert_eq!(remember_me_len(&out), 0);
    }
}
