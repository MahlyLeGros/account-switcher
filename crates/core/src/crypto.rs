//! Chiffrement des sauvegardes avec la protection de données de Windows
//! (DPAPI, portée « utilisateur actuel »). Seule ta session Windows peut
//! déchiffrer : un fichier copié sur un autre PC ou un autre compte Windows
//! est illisible. Tout est local, aucune clé n'est stockée par l'appli.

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
        CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }
    }

    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        v
    }

    pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        let ok = unsafe {
            CryptProtectData(&input, std::ptr::null(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { take(out) })
    }

    pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
        unprotect_with(data, ENTROPY)
    }

    /// Déchiffre une donnée DPAPI d'une autre appli (sans entropie).
    pub fn unprotect_foreign(data: &[u8]) -> io::Result<Vec<u8>> {
        unprotect_with(data, &[])
    }

    fn unprotect_with(data: &[u8], ent: &[u8]) -> io::Result<Vec<u8>> {
        let input = blob(data);
        let entropy = blob(ent);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        let ok = unsafe {
            CryptUnprotectData(&input, std::ptr::null_mut(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { take(out) })
    }
}

/// Hors Windows (tests uniquement) : transformation réversible, pas un vrai
/// chiffrement, juste pour vérifier que le code passe bien par ici.
#[cfg(not(windows))]
mod imp {
    use std::io;
    pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
        let mut v = b"TEST".to_vec();
        v.extend(data.iter().map(|b| b ^ 0x5a));
        Ok(v)
    }
    pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
        let rest = data.strip_prefix(b"TEST").ok_or_else(|| io::Error::other("pas chiffré"))?;
        Ok(rest.iter().map(|b| b ^ 0x5a).collect())
    }
    pub fn unprotect_foreign(data: &[u8]) -> io::Result<Vec<u8>> {
        Ok(data.to_vec())
    }
}

// ---------------------------------------------------------------------------
// Mot de passe (optionnel, v1.4.0) : deuxième couche de chiffrement.
//
// Clé de 256 bits dérivée du mot de passe avec Argon2id (sel aléatoire), puis
// AES-256-GCM sur chaque fichier sauvegardé, le tout encore protégé par DPAPI.
// La clé ne reste qu'en mémoire, jamais sur le disque.
// ---------------------------------------------------------------------------

use std::sync::Mutex;

static KEY: Mutex<Option<[u8; 32]>> = Mutex::new(None);
const MAGIC: &[u8] = b"ASPW1";

fn key() -> Option<[u8; 32]> {
    *KEY.lock().unwrap_or_else(|e| e.into_inner())
}

/// Active (ou retire) la clé du mot de passe pour les prochains (dé)chiffrements.
pub fn set_key(k: Option<[u8; 32]>) {
    *KEY.lock().unwrap_or_else(|e| e.into_inner()) = k;
}

pub fn has_key() -> bool {
    key().is_some()
}

pub fn current_key() -> Option<[u8; 32]> {
    key()
}

/// DPAPI seul (sans la couche mot de passe), pour la session « rester
/// déverrouillé ».
pub fn protect_local(data: &[u8]) -> io::Result<Vec<u8>> {
    imp::protect(data)
}

pub fn unprotect_local(data: &[u8]) -> io::Result<Vec<u8>> {
    imp::unprotect(data)
}

/// Heure de démarrage du PC (secondes depuis 1970), pour savoir s'il a
/// redémarré.
pub fn boot_time() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    now.saturating_sub(uptime_secs())
}

#[cfg(windows)]
fn uptime_secs() -> u64 {
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() / 1000 }
}

#[cfg(not(windows))]
fn uptime_secs() -> u64 {
    std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next().and_then(|x| x.parse::<f64>().ok()))
        .map(|f| f as u64)
        .unwrap_or(0)
}

/// Identifiant de l'ouverture de session Windows en cours (LUID du jeton).
/// Avec le « Démarrage rapide » de Windows, « Arrêter » met le noyau en
/// veille prolongée : l'heure de démarrage ne change pas, mais l'utilisateur
/// est bien déconnecté, donc la prochaine ouverture de session a un autre
/// identifiant. C'est ce qui permet de redemander le mot de passe.
#[cfg(windows)]
pub fn logon_id() -> u64 {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{GetTokenInformation, TokenStatistics, TOKEN_QUERY, TOKEN_STATISTICS};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return 0;
        }
        let mut stats: TOKEN_STATISTICS = std::mem::zeroed();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenStatistics,
            &mut stats as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_STATISTICS>() as u32,
            &mut len,
        );
        CloseHandle(token);
        if ok == 0 {
            return 0;
        }
        ((stats.AuthenticationId.HighPart as u32 as u64) << 32) | stats.AuthenticationId.LowPart as u64
    }
}

#[cfg(not(windows))]
pub fn logon_id() -> u64 {
    std::fs::read_to_string("/proc/self/sessionid").ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

pub fn random_bytes(n: usize) -> io::Result<Vec<u8>> {
    let mut v = vec![0u8; n];
    getrandom::getrandom(&mut v).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(v)
}

/// Argon2id (64 Mo, 3 passes) : lent exprès pour freiner les essais au hasard.
pub fn derive_key(password: &str, salt: &[u8]) -> io::Result<[u8; 32]> {
    use argon2::{Algorithm, Argon2, Params, Version};
    let params = Params::new(64 * 1024, 3, 1, Some(32)).map_err(|e| io::Error::other(e.to_string()))?;
    let mut out = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut out)
        .map_err(|e| io::Error::other(e.to_string()))?;
    Ok(out)
}

/// AES-256-GCM : MAGIC || nonce (12) || chiffré+tag.
pub fn seal(key: &[u8; 32], data: &[u8]) -> io::Result<Vec<u8>> {
    use aes_gcm::aead::{Aead, KeyInit};
    use aes_gcm::{Aes256Gcm, Nonce};
    let nonce = random_bytes(12)?;
    let ct = Aes256Gcm::new(key.into())
        .encrypt(Nonce::from_slice(&nonce), data)
        .map_err(|_| io::Error::other("chiffrement impossible"))?;
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

pub fn open(key: &[u8; 32], data: &[u8]) -> io::Result<Vec<u8>> {
    use aes_gcm::aead::{Aead, KeyInit};
    use aes_gcm::{Aes256Gcm, Nonce};
    let rest = data.strip_prefix(MAGIC).filter(|r| r.len() > 12).ok_or_else(|| io::Error::other("format inconnu"))?;
    let (nonce, ct) = rest.split_at(12);
    Aes256Gcm::new(key.into()).decrypt(Nonce::from_slice(nonce), ct).map_err(|_| {
        io::Error::new(io::ErrorKind::PermissionDenied, crate::lang::t("wrong password", "mauvais mot de passe"))
    })
}

pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
    let _ = ENTROPY;
    match key() {
        Some(k) => imp::protect(&seal(&k, data)?),
        None => imp::protect(data),
    }
}

pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
    let inner = imp::unprotect(data)?;
    if !inner.starts_with(MAGIC) {
        return Ok(inner);
    }
    let k = key().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            crate::lang::t("saves are locked, enter your password first", "sauvegardes verrouillées, entre d'abord ton mot de passe"),
        )
    })?;
    open(&k, &inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_layer() {
        let k = derive_key("hunter2", b"0123456789abcdef").unwrap();
        let sealed = seal(&k, b"secret").unwrap();
        assert_eq!(open(&k, &sealed).unwrap(), b"secret");
        let other = derive_key("hunter3", b"0123456789abcdef").unwrap();
        assert!(open(&other, &sealed).is_err());
    }
}

/// Déchiffre une donnée protégée par une autre appli avec DPAPI (utilisateur
/// actuel, sans entropie), comme les cookies de l'appli Roblox.
pub fn unprotect_foreign(data: &[u8]) -> io::Result<Vec<u8>> {
    imp::unprotect_foreign(data)
}
