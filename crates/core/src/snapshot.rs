//! Un profil est entièrement lu et vérifié avant de modifier la session active.
use crate::{crypto, files, Error, Result, SessionItem};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

const LIMIT: u64 = 256 * 1024 * 1024;
const SEAL: &str = "manifest.dpapi";

#[derive(Default, PartialEq)]
pub(crate) struct Snapshot {
    entries: BTreeMap<PathBuf, Option<Zeroizing<Vec<u8>>>>,
    size: u64,
}

fn encrypted(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".dpapi");
    PathBuf::from(name)
}

fn read(path: &Path, max: u64) -> Result<Zeroizing<Vec<u8>>> {
    files::check(path)?;
    let mut bytes = Zeroizing::new(Vec::new());
    fs::File::open(path)?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(io::Error::other("profil trop volumineux").into());
    }
    Ok(bytes)
}

impl Snapshot {
    fn insert(&mut self, rel: PathBuf, value: Option<Zeroizing<Vec<u8>>>) -> Result<()> {
        self.size += value.as_ref().map_or(0, |v| v.len() as u64);
        if self.size > LIMIT
            || self.entries.len() >= 10000
            || self.entries.insert(rel, value).is_some()
        {
            return Err(Error::InvalidSnapshot);
        }
        Ok(())
    }

    fn collect(&mut self, path: &Path, rel: PathBuf, mode: Mode) -> Result<()> {
        if rel.components().count() > 64 || !files::entry(path)? {
            return Err(Error::InvalidSnapshot);
        }
        if fs::metadata(path)?.is_dir() {
            self.insert(rel.clone(), None)?;
            for e in fs::read_dir(path)? {
                let child = e?.path();
                let file = child
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or(Error::InvalidSnapshot)?;
                let leaf = files::entry(&child)? && child.is_file();
                let name = if leaf && mode != Mode::Live {
                    match file.strip_suffix(".dpapi") {
                        Some(name) => name,
                        None if mode == Mode::Legacy => file,
                        None => return Err(Error::InvalidSnapshot),
                    }
                } else {
                    file
                };
                files::component(name)?;
                self.collect(&child, rel.join(name), mode)?;
            }
        } else {
            let overhead = if mode == Mode::Live { 0 } else { 65536 };
            let bytes = read(path, LIMIT - self.size + overhead)?;
            let plain = if mode != Mode::Live && path.extension().is_some_and(|ext| ext == "dpapi")
            {
                Zeroizing::new(crypto::unprotect(&bytes)?)
            } else if mode == Mode::Encrypted {
                return Err(Error::InvalidSnapshot);
            } else {
                bytes
            };
            self.insert(rel, Some(plain))?;
        }
        Ok(())
    }

    pub fn capture(items: &[SessionItem]) -> Result<Self> {
        let data = Self::live(items)?;
        data.validate(items)?;
        Ok(data)
    }

    pub fn live(items: &[SessionItem]) -> Result<Self> {
        let mut data = Self::default();
        for it in items {
            files::component(it.key)?;
            files::check(&it.path)?;
            if it.path.try_exists()? {
                data.collect(&it.path, it.key.into(), Mode::Live)?;
            }
        }
        Ok(data)
    }

    pub fn load(dir: &Path, items: &[SessionItem]) -> Result<Self> {
        files::check(dir)?;
        let version = read(&dir.join("format.txt"), 16)?;
        if version.as_slice() != b"2" && version.as_slice() != b"3" {
            return Err(Error::InvalidSnapshot);
        }
        let mut data = Self::default();
        for it in items {
            files::component(it.key)?;
            let p = dir.join(it.key);
            let enc = encrypted(&p);
            if files::entry(&p)? {
                if !p.is_dir() || files::entry(&enc)? {
                    return Err(Error::InvalidSnapshot);
                }
                data.collect(&p, it.key.into(), Mode::Encrypted)?;
            } else if files::entry(&enc)? {
                if !enc.is_file() {
                    return Err(Error::InvalidSnapshot);
                }
                data.collect(&enc, it.key.into(), Mode::Encrypted)?;
            }
        }
        data.validate(items)?;
        if version.as_slice() == b"3" || files::entry(&dir.join(SEAL))? {
            let seal = crypto::unprotect(&read(&dir.join(SEAL), 65536)?)?;
            if seal != data.digest() {
                return Err(Error::InvalidSnapshot);
            }
        }
        Ok(data)
    }

    pub fn validate(&self, items: &[SessionItem]) -> Result<()> {
        for item in items {
            if let Some(value) = self.entries.get(Path::new(item.key)) {
                if (matches!(item.key, "Data" | "eglv2_auth")) != value.is_none() {
                    return Err(Error::InvalidSnapshot);
                }
            }
        }
        if !self
            .entries
            .values()
            .any(|v| v.as_ref().is_some_and(|data| !data.is_empty()))
        {
            return Err(Error::InvalidSnapshot);
        }
        for item in items.iter().filter(|item| item.required) {
            if !self.entries.iter().any(|(path, v)| {
                path.starts_with(item.key) && v.as_ref().is_some_and(|data| !data.is_empty())
            }) {
                return Err(Error::InvalidSnapshot);
            }
        }
        Ok(())
    }

    pub fn require_files(&self, files: &[&str]) -> Result<()> {
        for path in files {
            if !self
                .entries
                .get(Path::new(path))
                .and_then(|v| v.as_ref())
                .is_some_and(|v| !v.is_empty())
            {
                return Err(Error::InvalidSnapshot);
            }
        }
        Ok(())
    }

    fn digest(&self) -> Vec<u8> {
        let mut hash = Sha256::new();
        for (rel, value) in &self.entries {
            let name = rel.as_os_str().as_encoded_bytes();
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name);
            if let Some(bytes) = value {
                hash.update([1]);
                hash.update((bytes.len() as u64).to_le_bytes());
                hash.update(&**bytes);
            } else {
                hash.update([0]);
            }
        }
        hash.finalize().to_vec()
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        fs::create_dir(dir)?;
        for (rel, entry) in &self.entries {
            let path = dir.join(rel);
            if let Some(bytes) = entry {
                let enc = encrypted(&path);
                files::create(&enc, crypto::protect(bytes)?)?;
                let verify = Zeroizing::new(crypto::unprotect(&read(&enc, LIMIT + 65536)?)?);
                if verify != *bytes {
                    return Err(Error::InvalidSnapshot);
                }
            } else {
                fs::create_dir_all(path)?;
            }
        }
        let seal = dir.join(SEAL);
        files::create(&seal, crypto::protect(&self.digest())?)?;
        if crypto::unprotect(&read(&seal, 65536)?)? != self.digest() {
            return Err(Error::InvalidSnapshot);
        }
        files::create(&dir.join("format.txt"), b"3")?;
        Ok(())
    }

    pub fn stage(&self, key: &str, dest: &Path) -> Result<()> {
        for (rel, value) in &self.entries {
            let Ok(tail) = rel.strip_prefix(key) else {
                continue;
            };
            let path = if tail.as_os_str().is_empty() {
                dest.to_path_buf()
            } else {
                dest.join(tail)
            };
            if let Some(bytes) = value {
                files::create(&path, bytes.as_slice())?;
            } else {
                fs::create_dir_all(path)?;
            }
        }
        Ok(())
    }

    pub fn legacy(dir: &Path, riot: bool) -> Result<Self> {
        let mut data = Self::default();
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(Error::InvalidSnapshot)?;
            if name == "format.txt" {
                continue;
            }
            files::entry(&path)?;
            let name = if path.is_file() {
                name.strip_suffix(".dpapi").unwrap_or(name)
            } else {
                name
            };
            files::component(name)?;
            if name == "manifest" {
                return Err(Error::InvalidSnapshot);
            }
            let rel = if riot && name == "RiotGamesPrivateSettings.yaml" {
                data.insert("Data".into(), None)?;
                Path::new("Data").join(name)
            } else {
                name.into()
            };
            data.collect(&path, rel, Mode::Legacy)?;
        }
        Ok(data)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Live,
    Encrypted,
    Legacy,
}
