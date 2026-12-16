//! Diagnostic manuel. Conserver au maximum deux rapports agrégés par utilisateur.
use crate::{all_providers, files, process, Result, Store};
use std::{fs, path::PathBuf};

pub(crate) fn report(store: &Store) -> Result<PathBuf> {
    let dir = dirs::data_local_dir()
        .ok_or(crate::Error::NoDataDir)?
        .join("AccountSwitcher")
        .join("diagnostics");
    files::mkdir(&dir)?;
    let path = dir.join("diagnostic.txt");
    files::check(&path)?;
    let running = process::running_processes()?;
    let mut text = format!("Account Switcher {}\n", env!("CARGO_PKG_VERSION"));
    for p in all_providers() {
        let active = p
            .processes()
            .iter()
            .any(|name| process::contains(&running, name));
        let count = store.list(p.id())?.len();
        text.push_str(&format!(
            "{} | profils={} | processus={active}\n",
            p.id(),
            count
        ));
    }
    if path.try_exists()? && fs::metadata(&path)?.len() <= 8192 {
        files::write(&dir.join("precedent.txt"), fs::read(&path)?)?;
    }
    files::write(&path, text)?;
    Ok(path)
}
