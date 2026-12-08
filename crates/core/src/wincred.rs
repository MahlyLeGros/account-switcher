//! Lecture / écriture d'une entrée « générique » du Gestionnaire
//! d'identification Windows (Credential Manager). Tout reste local : c'est
//! le coffre de ta session Windows, aucune donnée ne part sur le réseau.

use std::io;

/// Une entrée générique, avec ce qu'il faut pour la remettre à l'identique.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credential {
    pub user_name: String,
    pub target_alias: String,
    pub comment: String,
    pub persist: u32,
    pub blob: Vec<u8>,
}

#[cfg(windows)]
mod imp {
    use super::Credential;
    use std::io;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_TYPE_GENERIC,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn from_wide(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }

    pub fn read(target: &str) -> io::Result<Option<Credential>> {
        let t = wide(target);
        let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
        let ok = unsafe { CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) };
        if ok == 0 {
            if unsafe { GetLastError() } == ERROR_NOT_FOUND {
                return Ok(None);
            }
            return Err(io::Error::last_os_error());
        }
        let out = unsafe {
            let c = &*cred;
            let blob = if c.CredentialBlobSize > 0 && !c.CredentialBlob.is_null() {
                std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
            } else {
                vec![]
            };
            Credential {
                user_name: from_wide(c.UserName),
                target_alias: from_wide(c.TargetAlias),
                comment: from_wide(c.Comment),
                persist: c.Persist,
                blob,
            }
        };
        unsafe { CredFree(cred as _) };
        Ok(Some(out))
    }

    pub fn write(target: &str, c: &Credential) -> io::Result<()> {
        let mut t = wide(target);
        let mut user = wide(&c.user_name);
        let mut alias = wide(&c.target_alias);
        let mut comment = wide(&c.comment);
        let mut blob = c.blob.clone();
        let mut cred: CREDENTIALW = unsafe { std::mem::zeroed() };
        cred.Type = CRED_TYPE_GENERIC;
        cred.TargetName = t.as_mut_ptr();
        cred.UserName = if c.user_name.is_empty() { std::ptr::null_mut() } else { user.as_mut_ptr() };
        cred.TargetAlias = if c.target_alias.is_empty() { std::ptr::null_mut() } else { alias.as_mut_ptr() };
        cred.Comment = if c.comment.is_empty() { std::ptr::null_mut() } else { comment.as_mut_ptr() };
        cred.Persist = c.persist;
        cred.CredentialBlobSize = blob.len() as u32;
        cred.CredentialBlob = if blob.is_empty() { std::ptr::null_mut() } else { blob.as_mut_ptr() };
        if unsafe { CredWriteW(&cred, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn delete(target: &str) -> io::Result<()> {
        let t = wide(target);
        if unsafe { CredDeleteW(t.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            if unsafe { GetLastError() } == ERROR_NOT_FOUND {
                return Ok(());
            }
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Credential;
    use std::io;

    pub fn read(_target: &str) -> io::Result<Option<Credential>> {
        Ok(None)
    }
    pub fn write(_target: &str, _c: &Credential) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Windows uniquement"))
    }
    pub fn delete(_target: &str) -> io::Result<()> {
        Ok(())
    }
}

pub fn read(target: &str) -> io::Result<Option<Credential>> {
    imp::read(target)
}

pub fn write(target: &str, c: &Credential) -> io::Result<()> {
    imp::write(target, c)
}

/// Supprime l'entrée ; une entrée absente n'est pas une erreur.
pub fn delete(target: &str) -> io::Result<()> {
    imp::delete(target)
}

impl Credential {
    /// Format binaire simple : 3 chaînes et le blob, préfixés par leur longueur.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = b"ASCRED1".to_vec();
        out.extend_from_slice(&self.persist.to_le_bytes());
        for part in [self.user_name.as_bytes(), self.target_alias.as_bytes(), self.comment.as_bytes(), &self.blob[..]] {
            out.extend_from_slice(&(part.len() as u32).to_le_bytes());
            out.extend_from_slice(part);
        }
        out
    }

    pub fn from_bytes(b: &[u8]) -> Option<Credential> {
        let mut rest = b.strip_prefix(b"ASCRED1")?;
        let mut take = |n: usize| -> Option<&[u8]> {
            if rest.len() < n {
                return None;
            }
            let (a, r) = rest.split_at(n);
            rest = r;
            Some(a)
        };
        let persist = u32::from_le_bytes(take(4)?.try_into().ok()?);
        let mut parts = vec![];
        for _ in 0..4 {
            let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
            parts.push(take(n)?.to_vec());
        }
        let blob = parts.pop()?;
        let comment = String::from_utf8(parts.pop()?).ok()?;
        let target_alias = String::from_utf8(parts.pop()?).ok()?;
        let user_name = String::from_utf8(parts.pop()?).ok()?;
        Some(Credential { user_name, target_alias, comment, persist, blob })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let c = Credential { user_name: "u".into(), target_alias: "".into(), comment: "é".into(), persist: 2, blob: vec![0, 1, 2, 255] };
        assert_eq!(Credential::from_bytes(&c.to_bytes()), Some(c));
        assert_eq!(Credential::from_bytes(b"ASCRED1\0"), None);
    }
}
