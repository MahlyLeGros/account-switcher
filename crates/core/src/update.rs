//! Mises à jour de l'appli : on demande à GitHub (et seulement à GitHub, jamais
//! aux serveurs des jeux) la dernière release du dépôt public, on télécharge
//! `AccountSwitcher.exe`, puis on remplace l'exe en cours et on relance.
//!
//! Windows permet de renommer un exe en cours d'exécution, pas de l'écraser :
//! l'ancien devient `AccountSwitcher.old.exe`, supprimé au démarrage suivant.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::{log, tf};

const REPO: &str = "MahlyLeGros/account-switcher";
const ASSET: &str = "AccountSwitcher.exe";
const OLD: &str = "AccountSwitcher.old.exe";
const PART: &str = "AccountSwitcher.update.exe";

/// Version de cette appli (celle de l'espace de travail Cargo).
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct Release {
    /// « 1.6.0 », sans le « v ».
    pub version: String,
    /// Notes de version (texte de la release GitHub).
    pub notes: String,
    pub url: String,
    pub size: u64,
    digest: String,
}

fn api_url() -> String {
    // En debug seulement : serveur local pour tester le parcours complet.
    #[cfg(debug_assertions)]
    if let Ok(u) = std::env::var("AS_UPDATE_API") {
        return u;
    }
    format!("https://api.github.com/repos/{REPO}/releases/latest")
}

fn allowed_download(url: &str) -> bool {
    #[cfg(debug_assertions)]
    if std::env::var("AS_UPDATE_API").is_ok() {
        return true;
    }
    url.starts_with(&format!("https://github.com/{REPO}/releases/download/"))
}

fn agent(timeout: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(timeout))
        .user_agent(&format!("AccountSwitcher/{CURRENT}"))
        .build()
}

/// « v1.6.0 » → (1, 6, 0).
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let mut it = s.split(['.', '-', '+']).map(|p| p.parse::<u32>());
    Some((it.next()?.ok()?, it.next()?.ok()?, it.next().and_then(Result::ok).unwrap_or(0)))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b || (a == b && current.contains("-local.") && !candidate.contains('-')),
        _ => false,
    }
}

/// Demande la dernière release. `Ok(None)` = déjà à jour.
pub fn check() -> Result<Option<Release>, String> {
    let resp = agent(15)
        .get(&api_url())
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| {
            log::line(format!("mise à jour : vérification impossible ({e})"));
            match e {
                ureq::Error::Status(404, _) => tf!("No release published yet.", "Aucune version publiée pour l'instant."),
                _ => tf!("Could not reach GitHub. Check your internet connection.", "Impossible de joindre GitHub. Vérifie ta connexion internet."),
            }
        })?;
    let body = resp.into_string().map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().unwrap_or_default();
    if v["draft"].as_bool() == Some(true) || v["prerelease"].as_bool() == Some(true) || !is_newer(tag, CURRENT) {
        return Ok(None);
    }
    let asset = v["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(ASSET)))
        .ok_or_else(|| tf!("The new version {tag} has no {ASSET} file.", "La nouvelle version {tag} n'a pas de fichier {ASSET}."))?;
    let url = asset["browser_download_url"].as_str().unwrap_or_default().to_string();
    if !allowed_download(&url) {
        return Err(tf!("Unexpected download address, update ignored.", "Adresse de téléchargement inattendue, mise à jour ignorée."));
    }
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    log::line(format!("mise à jour : {version} disponible ({url})"));
    let digest=asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:"))
        .filter(|s|s.len()==64 && s.bytes().all(|b|b.is_ascii_hexdigit()))
        .ok_or_else(||tf!("Missing SHA-256 digest.","Empreinte SHA-256 absente."))?.to_ascii_lowercase();
    Ok(Some(Release {
        digest,
        version,
        notes: v["body"].as_str().unwrap_or_default().replace("\r\n", "\n"),
        url,
        size: asset["size"].as_u64().unwrap_or(0),
    }))
}

fn exe_dir() -> Result<(PathBuf, PathBuf), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("no folder")?.to_path_buf();
    Ok((exe, dir))
}

/// Télécharge la nouvelle version à côté de l'exe. `progress(reçu, total)`
/// est appelé régulièrement ; renvoyer `false` annule.
pub fn download(rel: &Release, mut progress: impl FnMut(u64, u64) -> bool) -> Result<PathBuf, String> {
    let (_, dir) = exe_dir()?;
    if !allowed_download(&rel.url) || !(2..=128*1024*1024).contains(&rel.size){return Err("Invalid release".into());}
    let dest=dir.join(PART);
    let resp = agent(30).get(&rel.url).call().map_err(|e| {
        log::line(format!("mise à jour : téléchargement impossible ({e})"));
        tf!("Download failed. Check your internet connection.", "Le téléchargement a échoué. Vérifie ta connexion internet.")
    })?;
    let total = resp.header("Content-Length").and_then(|s| s.parse().ok()).unwrap_or(rel.size);
    let mut file = std::fs::File::create_new(&dest).map_err(|e| {
        log::line(format!("mise à jour : écriture impossible dans {} ({e})", dir.display()));
        tf!(
            "Can't write in the app's folder. Move AccountSwitcher.exe to a folder of yours (Documents, Desktop…).",
            "Impossible d'écrire dans le dossier de l'appli. Déplace AccountSwitcher.exe dans un de tes dossiers (Documents, Bureau…)."
        )
    })?;
    let mut reader = resp.into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut got = 0u64;
    let fail = |dest: &Path, msg: String| {
        let _ = std::fs::remove_file(dest);
        Err(msg)
    };
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                drop(file);
                log::line(format!("mise à jour : coupure ({e})"));
                return fail(&dest, tf!("The download was interrupted.", "Le téléchargement a été interrompu."));
            }
        };
        if got+n as u64>rel.size {
            drop(file);
            return fail(&dest,tf!("Invalid length.","Taille non valide."));
        }
        if let Err(e) = file.write_all(&buf[..n]) {
            drop(file);
            return fail(&dest, e.to_string());
        }
        got += n as u64;
        if !progress(got, total.max(got)) {
            drop(file);
            return fail(&dest, tr_cancel());
        }
    }
    file.sync_all().map_err(|e|e.to_string())?;
    drop(file);
    // Vérification : taille annoncée par GitHub et en-tête d'exécutable Windows.
    let mut head = [0u8; 2];
    let read = std::fs::File::open(&dest).and_then(|mut f| f.read_exact(&mut head)).is_ok();
    // Sous Windows, un vrai exe commence par « MZ » (les builds Linux servent aux tests).
    let mz = read && (cfg!(not(windows)) || &head == b"MZ");
    if (rel.size > 0 && got != rel.size) || !mz {
        log::line(format!("mise à jour : fichier invalide ({got} / {} octets, MZ={mz})", rel.size));
        return fail(&dest, tf!("The downloaded file is damaged. Try again.", "Le fichier téléchargé est abîmé. Réessaie."));
    }
    if let Err(e)=verify(&dest,rel){return fail(&dest,e);}
    Ok(dest)
}

fn verify(path:&Path,rel:&Release)->Result<(),String>{
    use sha2::{Sha256,Digest};
    crate::files::check(path).map_err(|e|e.to_string())?;
    let mut f=std::fs::File::open(path).map_err(|e|e.to_string())?;
    let mut hash=Sha256::new();
    let n=std::io::copy(&mut std::io::Read::by_ref(&mut f).take(rel.size+1),&mut hash).map_err(|e|e.to_string())?;
    if n!=rel.size || format!("{:x}",hash.finalize())!=rel.digest {
        return Err(tf!("Update integrity check failed.","La vérification de la mise à jour a échoué."));
    }
    Ok(())
}

/// Message d'annulation (reconnu par l'interface).
pub fn tr_cancel() -> String {
    tf!("Update cancelled.", "Mise à jour annulée.")
}

/// Nouvelle version installée, à lancer quand la fenêtre sera fermée.
static PENDING: std::sync::Mutex<Option<(PathBuf, String)>> = std::sync::Mutex::new(None);

/// Met la nouvelle version à la place de l'exe en cours. L'appelant ferme
/// ensuite sa fenêtre, puis `relaunch_pending` lance la nouvelle version.
pub fn install(new: &Path, from: &str, rel:&Release) -> Result<(), String> {
    let (exe, dir) = exe_dir()?;
    if new!=dir.join(PART) || !is_newer(&rel.version,CURRENT){return Err("Invalid update".into());}
    verify(new,rel)?;
    let old = dir.join(OLD);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| {
        log::line(format!("mise à jour : renommage impossible ({e})"));
        e.to_string()
    })?;
    if let Err(e) = std::fs::rename(new, &exe) {
        // Remet l'ancienne version en place.
        let _ = std::fs::rename(&old, &exe);
        log::line(format!("mise à jour : remplacement impossible ({e})"));
        return Err(e.to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755));
    }
    log::line(format!("mise à jour : {from} → nouvelle version installée"));
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some((exe, from.to_string()));
    Ok(())
}

/// Après la fermeture de la fenêtre : lance la version installée par `install`.
/// Si elle ne démarre pas, l'ancienne est remise en place et relancée.
pub fn relaunch_pending() {
    let Some((exe, from)) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    if let Err(e) = std::process::Command::new(&exe).arg("--updated").arg(&from).spawn() {
        log::line(format!("mise à jour : lancement impossible ({e}), retour à l'ancienne version"));
        if let Some(dir) = exe.parent() {
            let _ = std::fs::rename(&exe, dir.join(PART));
            if std::fs::rename(dir.join(OLD), &exe).is_ok() {
                let _ = std::process::Command::new(&exe).spawn();
            }
        }
    }
}

/// Au démarrage : supprime l'ancienne version et un téléchargement abandonné.
/// L'ancien processus peut mettre un instant à se fermer, d'où les essais.
pub fn cleanup() {
    let Ok((_, dir)) = exe_dir() else { return };
    std::thread::spawn(move || {
        for name in [OLD, PART] {
            let p = dir.join(name);
            for _ in 0..20 {
                if !p.exists() || std::fs::remove_file(&p).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_modified_update(){
        use sha2::{Sha256,Digest};
        let tmp=tempfile::tempdir().unwrap();
        let p=tmp.path().join("test.bin");
        std::fs::write(&p,b"MZok").unwrap();
        let r=Release{version:"1.6.4".into(),notes:String::new(),url:String::new(),size:4,digest:format!("{:x}",Sha256::digest(b"MZok"))};
        verify(&p,&r).unwrap();
        std::fs::write(&p,b"MZxx").unwrap();
        assert!(verify(&p,&r).is_err());
    }
    #[test]
    fn versions() {
        assert!(is_newer("v1.6.3","1.6.2"));
        assert!(is_newer("v1.6.4","1.6.4-local.1"));
        assert!(!is_newer("v1.6.3","1.6.4-local.1"));
        assert!(is_newer("v1.6.0", "1.5.0"));
        assert!(is_newer("v1.10.0", "1.9.3"));
        assert!(is_newer("2.0", "1.9.9"));
        assert!(!is_newer("v1.5.0", "1.5.0"));
        assert!(!is_newer("v1.4.1", "1.5.0"));
        assert!(!is_newer("nope", "1.5.0"));
    }
}
