//! Fermeture et lancement des processus des launchers.
//!
//! Sous Windows, chaque commande est lancée avec CREATE_NO_WINDOW : sans ça,
//! l'appli graphique ouvre une fenêtre de console à chaque appel.

use std::process::Command;
use std::time::Duration;

use crate::log;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn hidden(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Noms (en minuscules) de tous les processus en cours, en un seul appel.
pub fn running_processes() -> Vec<String> {
    #[cfg(windows)]
    {
        hidden("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .filter_map(|l| l.split("\",\"").next())
                    .map(|n| n.trim_matches('"').to_lowercase())
                    .collect()
            })
            .unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Parmi `names`, ceux qui tournent actuellement.
pub fn which_running<'a>(names: &[&'a str]) -> Vec<&'a str> {
    let running = running_processes();
    names.iter().copied().filter(|n| running.contains(&n.to_lowercase())).collect()
}

/// Ferme de force les processus donnés qui tournent, puis attend qu'ils aient
/// disparu (sinon les fichiers peuvent encore être verrouillés ou réécrits).
/// Riot tourne en administrateur : si la fermeture normale échoue, on refait
/// un taskkill élevé, ce qui affiche la fenêtre UAC de Windows.
/// Retourne vrai si tout est fermé.
pub fn kill_all(names: &[&str]) -> bool {
    let targets = which_running(names);
    log::line(format!("  en cours : {targets:?}"));
    if targets.is_empty() {
        return true;
    }
    for name in &targets {
        match hidden("taskkill").args(["/F", "/T", "/IM", name]).output() {
            Ok(o) if o.status.success() => log::line(format!("  fermé : {name}")),
            Ok(o) => log::line(format!(
                "  taskkill {name} a échoué (code {:?}) : {}",
                o.status.code(),
                String::from_utf8_lossy(&o.stderr).trim()
            )),
            Err(e) => log::line(format!("  impossible de lancer taskkill pour {name} : {e}")),
        }
    }
    if wait_closed(names, 6) {
        return true;
    }
    let still = which_running(names);
    log::line(format!("  toujours en cours : {still:?}, fermeture en administrateur (UAC)…"));
    kill_elevated(&still);
    if wait_closed(names, 20) {
        return true;
    }
    log::line(format!("  ÉCHEC : toujours en cours : {:?}", which_running(names)));
    false
}

fn wait_closed(names: &[&str], half_seconds: u32) -> bool {
    for _ in 0..half_seconds {
        if which_running(names).is_empty() {
            log::line("  launcher fermé");
            return true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    false
}

/// taskkill lancé en administrateur via PowerShell `Start-Process -Verb RunAs`.
fn kill_elevated(names: &[&str]) {
    #[cfg(windows)]
    {
        let ims: String = names.iter().map(|n| format!(" /IM \"{n}\"")).collect();
        let script = format!(
            "Start-Process -FilePath taskkill -ArgumentList '/F /T{ims}' -Verb RunAs -WindowStyle Hidden -Wait"
        );
        let utf16: Vec<u8> = script.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        let encoded = base64(&utf16);
        let r = hidden("powershell")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-EncodedCommand", &encoded])
            .output();
        match r {
            Ok(o) => log::line(format!(
                "  taskkill admin : code {:?} {}",
                o.status.code(),
                String::from_utf8_lossy(&o.stderr).trim()
            )),
            Err(e) => log::line(format!("  taskkill admin impossible : {e}")),
        }
    }
    #[cfg(not(windows))]
    let _ = names;
}

/// Relance cet exe en administrateur avec `args` (une seule fenêtre UAC),
/// attend la fin de CE processus seulement et renvoie son code de sortie.
/// (Pas `Start-Process -Wait` : il attend aussi les processus enfants, donc
/// le launcher relancé, et ne rendait jamais la main.) Les arguments ne doivent pas
/// contenir d'apostrophe ni de guillemet (les noms de profils n'en ont pas).
pub fn run_self_elevated(args: &[&str]) -> std::io::Result<i32> {
    let exe = std::env::current_exe()?;
    let arglist: String = args.iter().map(|a| format!("\"{a}\" ")).collect();
    let script = format!(
        "try {{ $p = Start-Process -FilePath '{}' -ArgumentList '{}' -Verb RunAs -PassThru; $p.WaitForExit(); exit $p.ExitCode }} catch {{ exit 99 }}",
        exe.display(),
        arglist.trim_end()
    );
    log::line(format!("  relance en administrateur : {args:?}"));
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let out = hidden("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-EncodedCommand", &base64(&utf16)])
        .output()?;
    Ok(out.status.code().unwrap_or(-1))
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn b64() {
        assert_eq!(super::base64(b"Man"), "TWFu");
        assert_eq!(super::base64(b"Ma"), "TWE=");
        assert_eq!(super::base64(b"M"), "TQ==");
    }
}

/// Lance une commande sans attendre sa fin (URI ou chemin d'exécutable).
pub fn launch(target: &str, args: &[String]) -> std::io::Result<()> {
    log::line(format!("  lancement : {target} {args:?}"));
    #[cfg(windows)]
    {
        // Passe par `start` (ShellExecute) : contrairement à un lancement
        // direct, il accepte les exe qui demandent l'élévation (Riot) et
        // affiche la fenêtre UAC si besoin, au lieu de l'erreur 740.
        let target = if target.contains("://") { target.to_string() } else { target.replace('/', "\\") };
        hidden("cmd").args(["/C", "start", ""]).arg(&target).args(args).spawn()?;
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        Command::new("xdg-open").arg(target).spawn()?;
    }
    Ok(())
}

/// Ouvre une URI sans l'écrire dans le log (elle contient un ticket).
pub fn launch_quiet(uri: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        hidden("cmd").args(["/C", "start", ""]).arg(uri).spawn()?;
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open").arg(uri).spawn()?;
    }
    Ok(())
}

/// Lit une valeur texte ou nombre du registre (via `reg query`), None si absente.
pub fn reg_query(key: &str, value: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let o = hidden("reg").args(["query", key, "/v", value]).output().ok()?;
        if !o.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        parse_reg_query(&text, value)
    }
    #[cfg(not(windows))]
    {
        let _ = (key, value);
        None
    }
}

/// Écrit une valeur du registre de l'utilisateur. `kind` : "REG_SZ" ou "REG_DWORD".
pub fn reg_set(key: &str, value: &str, kind: &str, data: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let o = hidden("reg").args(["add", key, "/v", value, "/t", kind, "/d", data, "/f"]).output()?;
        if !o.status.success() {
            return Err(std::io::Error::other(format!(
                "reg add {value} a échoué : {}",
                String::from_utf8_lossy(&o.stderr).trim()
            )));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (key, value, kind, data);
        Ok(())
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn parse_reg_query(text: &str, value: &str) -> Option<String> {
    for line in text.lines() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix(value) else { continue };
        let mut parts = rest.trim_start().splitn(2, char::is_whitespace);
        let kind = parts.next()?;
        if !kind.starts_with("REG_") {
            continue;
        }
        let data = parts.next().unwrap_or("").trim().to_string();
        return Some(data);
    }
    None
}

#[cfg(test)]
mod reg_tests {
    #[test]
    fn parse() {
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\r\n    AutoLoginUser    REG_SZ    mon_compte\r\n\r\n";
        assert_eq!(super::parse_reg_query(out, "AutoLoginUser").as_deref(), Some("mon_compte"));
        let empty = "    AutoLoginUser    REG_SZ    \r\n";
        assert_eq!(super::parse_reg_query(empty, "AutoLoginUser").as_deref(), Some(""));
    }
}
