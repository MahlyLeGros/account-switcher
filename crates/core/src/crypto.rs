//! Chiffrement des sauvegardes avec la protection de données de Windows
//! (DPAPI, portée utilisateur). Les processus du même utilisateur ont aussi
//! accès à cette protection.

use std::io;

const ENTROPY: &[u8] = b"AccountSwitcher profile v2";

#[cfg(windows)]
mod imp {
    use super::ENTROPY;
    use std::io;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        }
    }

    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        use zeroize::Zeroize;
        if out.pbData.is_null() {
            return Vec::new();
        }
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let v = bytes.to_vec();
        bytes.zeroize();
        LocalFree(out.pbData as _);
        v
    }

    pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { take(out) })
    }

    pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { take(out) })
    }
}

/// Hors Windows (tests uniquement) : transformation réversible, pas un vrai
/// chiffrement, juste pour vérifier que le code passe bien par ici.
#[cfg(all(not(windows), test))]
mod imp {
    use std::io;
    pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
        let mut v = b"TEST".to_vec();
        v.extend(data.iter().map(|b| b ^ 0x5a));
        Ok(v)
    }
    pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
        let rest = data
            .strip_prefix(b"TEST")
            .ok_or_else(|| io::Error::other("pas chiffré"))?;
        Ok(rest.iter().map(|b| b ^ 0x5a).collect())
    }
}

#[cfg(all(not(windows), not(test)))]
mod imp {
    use std::io;
    pub fn protect(_: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn unprotect(_: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
    u32::try_from(data.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    let _ = ENTROPY;
    imp::protect(data)
}

pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
    u32::try_from(data.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    imp::unprotect(data)
}
