//! Contrôles communs aux profils, aux fichiers des launchers et aux journaux.
use std::{
    fs,
    io::{self, Write},
    path::{Component, Path},
};

fn unsafe_path() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "chemin non autorisé (nom ambigu, lien ou jonction)",
    )
}

pub(crate) fn component(name: &str) -> io::Result<()> {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix)
            .is_some_and(|suffix| suffix.chars().count() == 1 && "123456789¹²³".contains(suffix))
    });
    if device
        || name.is_empty()
        || name.trim() != name
        || name.ends_with('.')
        || name
            .chars()
            .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c))
    {
        return Err(unsafe_path());
    }
    Ok(())
}

pub(crate) fn entry(path: &Path) -> io::Result<bool> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE: u32 = 0x400;
        if meta.file_attributes() & REPARSE != 0 {
            return Err(unsafe_path());
        }
    }
    if meta.is_symlink() || !(meta.is_dir() || meta.is_file()) {
        return Err(unsafe_path());
    }
    Ok(true)
}

pub(crate) fn check(path: &Path) -> io::Result<()> {
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(unsafe_path());
    }
    for p in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if !p.as_os_str().is_empty() && !entry(p)? {
            break;
        }
    }
    Ok(())
}

pub(crate) fn tree(path: &Path) -> io::Result<()> {
    check(path)?;
    visit(path, 0)
}

fn visit(path: &Path, depth: u32) -> io::Result<()> {
    if depth > 64 {
        return Err(unsafe_path());
    }
    if entry(path)? && fs::metadata(path)?.is_dir() {
        for child in fs::read_dir(path)? {
            let child = child?;
            component(child.file_name().to_str().ok_or_else(unsafe_path)?)?;
            visit(&child.path(), depth + 1)?;
        }
    }
    Ok(())
}

pub(crate) fn mkdir(path: &Path) -> io::Result<()> {
    check(path)?;
    fs::create_dir_all(path)
}

pub(crate) fn write(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    check(path)?;
    let parent = path.parent().ok_or_else(unsafe_path)?;
    mkdir(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes.as_ref())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub(crate) fn create(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    let mut file = fs::File::create_new(path)?;
    file.write_all(bytes.as_ref())?;
    file.sync_all()
}
