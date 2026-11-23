//! Journal texte `log.txt`, écrit à côté de l'exécutable.
//! On n'y écrit jamais le contenu des fichiers de session (jetons), seulement
//! les chemins, tailles, dates et erreurs.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub fn log_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("log.txt")))
        .unwrap_or_else(|| PathBuf::from("log.txt"))
}

pub fn line(msg: impl AsRef<str>) {
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = writeln!(f, "[{secs}] {}", msg.as_ref());
    }
}

/// Décrit un chemin : existe ? fichier/dossier, taille, date de modif.
pub fn describe(path: &Path) -> String {
    match std::fs::metadata(path) {
        Err(e) => format!("{} -> ABSENT ({e})", path.display()),
        Ok(m) => {
            let age = m
                .modified()
                .ok()
                .and_then(|t| SystemTime::now().duration_since(t).ok())
                .map(|d| format!("modifié il y a {}s", d.as_secs()))
                .unwrap_or_default();
            if m.is_dir() {
                let n = std::fs::read_dir(path).map(|r| r.count()).unwrap_or(0);
                format!("{} -> dossier, {n} éléments, {age}", path.display())
            } else {
                format!("{} -> fichier, {} octets, {age}", path.display(), m.len())
            }
        }
    }
}

/// Liste récursivement un dossier (noms + tailles), pour le diagnostic.
pub fn tree(path: &Path, depth: usize) {
    if depth > 3 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(path) else { return };
    for e in rd.flatten() {
        let p = e.path();
        line(format!("{}  {}", "  ".repeat(depth + 1), describe(&p)));
        if p.is_dir() {
            tree(&p, depth + 1);
        }
    }
}
