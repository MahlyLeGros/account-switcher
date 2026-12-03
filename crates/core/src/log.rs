//! Journal de diagnostic `log.txt`.
//!
//! Désactivé par défaut : rien n'est écrit tant que « Journal de diagnostic »
//! n'est pas activé dans les Paramètres. Quand il l'est, le fichier va dans le
//! dossier de données (`%APPDATA%\AccountSwitcher\log.txt`), jamais à côté de
//! l'exe, et sa taille est plafonnée. On n'y écrit jamais le contenu des
//! fichiers de session (jetons), seulement des chemins, tailles, dates et erreurs.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

/// Au-delà, l'ancien journal devient `log.old.txt` et on repart de zéro.
const MAX_BYTES: u64 = 512 * 1024;

static ENABLED: AtomicBool = AtomicBool::new(false);
static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Prépare le journal : dossier de données, état activé/désactivé.
/// Supprime aussi l'ancien `log.txt` des versions ≤ 1.4.0, écrit à côté de l'exe.
pub fn init(dir: &Path, enabled: bool) {
    *DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir.to_path_buf());
    ENABLED.store(enabled, Ordering::Relaxed);
    if let Some(old) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("log.txt"))) {
        if old != log_path() {
            let _ = std::fs::remove_file(old);
        }
    }
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn log_path() -> PathBuf {
    match &*DIR.lock().unwrap_or_else(|e| e.into_inner()) {
        Some(d) => d.join("log.txt"),
        None => dirs::data_dir().unwrap_or_default().join("AccountSwitcher").join("log.txt"),
    }
}

pub fn line(msg: impl AsRef<str>) {
    if !enabled() {
        return;
    }
    let path = log_path();
    if std::fs::metadata(&path).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
        let _ = std::fs::rename(&path, path.with_file_name("log.old.txt"));
    }
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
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
    if depth > 3 || !enabled() {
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
