use std::path::PathBuf;

use super::{local_app_data, Provider, SessionItem};
use crate::{crypto, log, wincred};

/// Epic Games Launcher.
///
/// - Ancien launcher (`Program Files (x86)\Epic Games\Launcher\Portal\…`) :
///   la session « se souvenir de moi » est dans la section [RememberMe] de
///   GameUserSettings.ini (dossier Windows, ou WindowsEditor selon les versions).
/// - Nouveau launcher (preview d'octobre 2026, installé par utilisateur dans
///   `%LOCALAPPDATA%\Epic Games\Launcher`) : la session est dans le
///   Gestionnaire d'identification Windows (entrée
///   `credentials.com.epicgames.eglv2.prod`) et dans le dossier
///   `%LOCALAPPDATA%\com.epicgames.eglv2\auth`. L'entrée du Gestionnaire est
///   recopiée dans un fichier temporaire chiffré le temps de la sauvegarde
///   ou de la restauration, pour passer par le même mécanisme de copie que
///   les autres fichiers de session.
pub struct Epic;

const NEW_CREDENTIAL_TARGET: &str = "credentials.com.epicgames.eglv2.prod";
const KEY_NEW_AUTH: &str = "eglv2_auth";
const KEY_NEW_CREDENTIAL: &str = "eglv2_credential";

fn legacy_exe() -> Option<PathBuf> {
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

fn new_exe() -> Option<PathBuf> {
    let p = local_app_data().ok()?.join("Epic Games").join("Launcher").join("EpicGamesLauncher.exe");
    p.exists().then_some(p)
}

fn new_data_dir() -> Option<PathBuf> {
    local_app_data().ok().map(|d| d.join("com.epicgames.eglv2"))
}

/// Vrai si c'est le nouveau launcher Epic qui est installé (installer le
/// nouveau désinstalle l'ancien).
pub fn is_new_launcher() -> bool {
    if new_exe().is_some() {
        return true;
    }
    legacy_exe().is_none() && new_data_dir().is_some_and(|d| d.exists())
}

/// Fichier temporaire (chiffré DPAPI) qui porte l'entrée du Gestionnaire
/// d'identification pendant une sauvegarde ou une restauration.
fn credential_stage() -> crate::Result<PathBuf> {
    Ok(local_app_data()?.join("AccountSwitcher").join("staging").join("epic-eglv2-credential.bin"))
}

impl Provider for Epic {
    fn id(&self) -> &'static str {
        "epic"
    }

    fn display_name(&self) -> &'static str {
        "Epic Games"
    }

    fn session_items(&self) -> crate::Result<Vec<SessionItem>> {
        if is_new_launcher() {
            let data = new_data_dir().ok_or(crate::Error::NoDataDir)?;
            return Ok(vec![
                SessionItem { key: KEY_NEW_CREDENTIAL, path: credential_stage()?, required: true },
                SessionItem { key: KEY_NEW_AUTH, path: data.join("auth"), required: true },
            ]);
        }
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
        let mut v = vec![];
        if let Ok(d) = local_app_data() {
            v.push(d.join("EpicGamesLauncher").join("Saved").join("Config"));
            v.push(d.join("com.epicgames.eglv2"));
        }
        v
    }

    fn processes(&self) -> &'static [&'static str] {
        &["EpicGamesLauncher.exe", "EpicWebHelper.exe"]
    }

    fn launch_target(&self) -> (String, Vec<String>) {
        if let Some(exe) = new_exe() {
            return (exe.to_string_lossy().into_owned(), vec![]);
        }
        ("com.epicgames.launcher://".to_string(), vec![])
    }

    fn icon_source(&self) -> Option<PathBuf> {
        new_exe().or_else(legacy_exe)
    }

    fn has_session(&self) -> bool {
        if is_new_launcher() {
            let found = matches!(wincred::read(NEW_CREDENTIAL_TARGET), Ok(Some(c)) if !c.blob.is_empty());
            log::line(format!("  epic (nouveau launcher) : session présente = {found}"));
            return found;
        }
        let items = self.session_items().unwrap_or_default();
        let found = items.iter().any(|it| {
            std::fs::read_to_string(&it.path).map(|s| remember_me_len(&s) > 0).unwrap_or(false)
        });
        log::line(format!("  epic : session « se souvenir de moi » présente = {found}"));
        found
    }

    fn preserve_settings(&self)->bool{!is_new_launcher()}
    fn prepare_login(&self,stage:&std::path::Path)->crate::Result<()>{
        let text=std::fs::read_to_string(stage)?;
        let (cleaned,removed)=strip_remember_me(&text);
        if removed>0 {crate::files::write(stage,cleaned)?;}
        Ok(())
    }
    fn before_save(&self) -> crate::Result<()> {
        if !is_new_launcher() {
            return Ok(());
        }
        let cred = match wincred::read(NEW_CREDENTIAL_TARGET)? {
            Some(c) if !c.blob.is_empty() => c,
            _ => return Err(crate::Error::NotLoggedIn(self.display_name().into())),
        };
        let stage = credential_stage()?;
        if let Some(parent) = stage.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&stage, crypto::protect_local(&cred.to_bytes())?)?;
        log::line(format!("  epic : identifiant du nouveau launcher lu ({} octets)", cred.blob.len()));
        Ok(())
    }

    fn after_save(&self) {
        if let Ok(stage) = credential_stage() {
            let _ = std::fs::remove_file(stage);
        }
    }

    fn after_restore(&self) -> crate::Result<()> {
        let stage = credential_stage()?;
        if !stage.exists() {
            return Ok(());
        }
        let r = (|| {
            let cred = wincred::Credential::from_bytes(&crypto::unprotect_local(&std::fs::read(&stage)?)?)
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "identifiant sauvegardé illisible"))?;
            wincred::write(NEW_CREDENTIAL_TARGET, &cred)?;
            log::line(format!("  epic : identifiant du nouveau launcher restauré ({} octets)", cred.blob.len()));
            Ok(())
        })();
        let _ = std::fs::remove_file(&stage);
        r
    }

    fn clear_session(&self) -> crate::Result<()> {
        if is_new_launcher() {
            wincred::delete(NEW_CREDENTIAL_TARGET)?;
            if let Some(auth) = new_data_dir().map(|d| d.join("auth")) {
                if auth.is_dir() {
                    std::fs::remove_dir_all(&auth)?;
                }
            }
            log::line("  epic (nouveau launcher) : identifiant et dossier auth effacés (localement)");
            return Ok(());
        }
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

    fn diagnose_extra(&self) {
        let new = is_new_launcher();
        log::line(format!(
            "epic : nouveau launcher = {new}, exe nouveau = {:?}, exe ancien = {:?}",
            new_exe(),
            legacy_exe()
        ));
        match wincred::read(NEW_CREDENTIAL_TARGET) {
            Ok(Some(c)) => log::line(format!("epic : identifiant {NEW_CREDENTIAL_TARGET} présent ({} octets)", c.blob.len())),
            Ok(None) => log::line(format!("epic : identifiant {NEW_CREDENTIAL_TARGET} absent")),
            Err(e) => log::line(format!("epic : lecture de {NEW_CREDENTIAL_TARGET} impossible : {e}")),
        }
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
