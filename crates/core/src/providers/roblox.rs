use std::path::PathBuf;

use super::{local_app_data, Provider, SessionItem};
use crate::log;

/// Roblox (appli Roblox / Roblox Player sous Windows) : la connexion de
/// l'appli est gardée dans `%LOCALAPPDATA%\Roblox\LocalStorage\RobloxCookies.dat`,
/// avec `appStorage.json` (compte affiché). On copie ces fichiers, rien d'autre.
/// Les jeux lancés depuis le site web utilisent le compte du navigateur,
/// pas celui-ci.
pub struct Roblox;

impl Provider for Roblox {
    fn id(&self) -> &'static str {
        "roblox"
    }

    fn display_name(&self) -> &'static str {
        "Roblox"
    }

    fn session_items(&self) -> crate::Result<Vec<SessionItem>> {
        let d = storage_dir()?;
        Ok(vec![
            SessionItem { key: "RobloxCookies.dat", path: d.join("RobloxCookies.dat"), required: true },
            SessionItem { key: "appStorage.json", path: d.join("appStorage.json"), required: false },
        ])
    }

    fn diagnostic_dirs(&self) -> Vec<PathBuf> {
        vec![]
    }

    fn diagnose_extra(&self) {
        log::line(format!("roblox : exe = {:?}", exe()));
        // Noms et tailles seulement, jamais le contenu.
        let Ok(d) = storage_dir() else { return };
        log::line(format!("roblox : {}", log::describe(&d)));
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                log::line(format!("    {}", log::describe(&e.path())));
            }
        }
    }

    fn processes(&self) -> &'static [&'static str] {
        &["RobloxPlayerBeta.exe", "RobloxPlayerLauncher.exe", "RobloxCrashHandler.exe"]
    }

    fn launch_target(&self) -> (String, Vec<String>) {
        // Sans argument, le Roblox Player ouvre l'appli Roblox (accueil).
        match exe() {
            Some(p) => (p.to_string_lossy().into_owned(), vec![]),
            None => ("roblox://".into(), vec![]),
        }
    }

    fn icon_source(&self) -> Option<PathBuf> {
        exe()
    }

    fn has_session(&self) -> bool {
        let found = storage_dir()
            .ok()
            .and_then(|d| std::fs::metadata(d.join("RobloxCookies.dat")).ok())
            .map(|m| m.len() > 0)
            .unwrap_or(false);
        log::line(format!("  roblox : session présente = {found}"));
        found
    }

    fn clear_session(&self) -> crate::Result<()> {
        // Efface seulement la copie locale : aucune déconnexion côté Roblox.
        for it in self.session_items()? {
            if it.path.exists() {
                std::fs::remove_file(&it.path)?;
                log::line(format!("  roblox : {} supprimé", it.key));
            }
        }
        Ok(())
    }
}

fn storage_dir() -> crate::Result<PathBuf> {
    Ok(local_app_data()?.join("Roblox").join("LocalStorage"))
}

/// `RobloxPlayerBeta.exe` de la version installée la plus récente.
fn exe() -> Option<PathBuf> {
    let mut roots = vec![];
    if let Ok(l) = local_app_data() {
        roots.push(l.join("Roblox").join("Versions"));
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(v) = std::env::var(var) {
            roots.push(PathBuf::from(v).join("Roblox").join("Versions"));
        }
    }
    roots
        .iter()
        .filter_map(|r| std::fs::read_dir(r).ok())
        .flat_map(|rd| rd.flatten())
        .map(|e| e.path().join("RobloxPlayerBeta.exe"))
        .filter(|p| p.exists())
        .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
}

// ---------------------------------------------------------------------------
// Deuxième fenêtre Roblox avec un autre compte (choix de Mali, 2026-12-03).
//
// Fonctionne comme Roblox Account Manager : l'appli garde le verrou
// « une seule instance » de Roblox pour autoriser plusieurs fenêtres, puis
// demande à Roblox un ticket de connexion pour le compte choisi (le même
// appel que le bouton « Jouer » du site) et ouvre Roblox avec ce ticket.
// C'est la SEULE fonction de l'appli qui contacte un serveur, et uniquement
// auth.roblox.com quand on clique sur le bouton. Rien n'est injecté dans le
// jeu, la session Roblox déjà ouverte n'est pas touchée.
// ---------------------------------------------------------------------------

#[cfg_attr(not(windows), allow(dead_code))]
const SINGLETON_NAMES: [&str; 2] = ["ROBLOX_singletonEvent", "ROBLOX_singletonMutex"];

/// Prend le verrou « une seule instance » de Roblox et le garde tant que
/// l'appli est ouverte. Renvoie true si l'appli le possède.
pub fn hold_singleton() -> bool {
    imp::hold_singleton()
}

#[cfg(windows)]
mod imp {
    use std::sync::Mutex;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
    use windows_sys::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};

    #[allow(dead_code)]
    struct Held(HANDLE);
    unsafe impl Send for Held {}
    static HELD: Mutex<Vec<(&'static str, Held)>> = Mutex::new(Vec::new());

    /// Prend un mutex nommé et le garde. Pour `ROBLOX_singletonEvent`, Roblox
    /// essaie de créer un « event » du même nom : s'il existe déjà un mutex
    /// à ce nom, Roblox ne peut pas le créer et n'applique plus sa règle
    /// « une seule fenêtre » (il ne ferme plus la fenêtre précédente).
    fn take(name: &'static str) -> Option<HANDLE> {
        let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let h = unsafe { CreateMutexW(std::ptr::null(), 1, w.as_ptr()) };
        if h.is_null() {
            // Ex. Roblox a déjà créé un event avec ce nom.
            crate::log::line(format!("roblox : {name} déjà pris par Roblox (erreur {})", unsafe { GetLastError() }));
            return None;
        }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // Existe déjà : on le prend s'il n'a plus de propriétaire.
            let r = unsafe { WaitForSingleObject(h, 0) };
            if r != WAIT_OBJECT_0 && r != WAIT_ABANDONED {
                unsafe { CloseHandle(h) };
                crate::log::line(format!("roblox : {name} déjà pris par Roblox ({r})"));
                return None;
            }
        }
        Some(h)
    }

    pub fn hold_singleton() -> bool {
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        let mut ok = true;
        for &name in super::SINGLETON_NAMES.iter() {
            if held.iter().any(|(n, _)| *n == name) {
                continue;
            }
            match take(name) {
                Some(h) => {
                    held.push((name, Held(h)));
                    crate::log::line(format!("roblox : {name} pris"));
                }
                None => ok = false,
            }
        }
        ok
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn hold_singleton() -> bool {
        true
    }
}

/// Ouvre une nouvelle fenêtre Roblox connectée au profil `name`, sans fermer
/// celle déjà ouverte.
pub fn open_extra_window(store: &crate::store::Store, name: &str) -> Result<bool, String> {
    log::line(format!("=== ROBLOX : nouvelle fenêtre « {name} » ==="));
    let mut restarted = false;
    if !hold_singleton() {
        // Un Roblox (souvent un processus resté en arrière-plan après avoir
        // fermé la fenêtre) garde le verrou. On ferme Roblox une seule fois,
        // puis l'appli garde le verrou tant qu'elle est ouverte.
        log::line(format!("  processus Roblox : {:?}", crate::process::which_running(Roblox.processes())));
        log::line("  fermeture de Roblox pour reprendre le verrou…");
        crate::process::kill_all(Roblox.processes());
        let mut ok = false;
        for _ in 0..20 {
            if hold_singleton() {
                ok = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        if !ok {
            return Err(crate::tf!(
                "Roblox is still holding its \"single window\" lock. Restart your PC, open AccountSwitcher, then retry.",
                "Roblox garde encore son verrou « une seule fenêtre ». Redémarre ton PC, ouvre AccountSwitcher, puis réessaie."
            ));
        }
        restarted = true;
    }
    let file = store.saved_file("roblox", name, "RobloxCookies.dat").map_err(|e| e.to_string())?;
    let cookie = security_cookie(&file).ok_or_else(|| {
        crate::tf!(
            "This save has no Roblox sign-in. Sign in to this account in Roblox and save it again.",
            "Cette sauvegarde ne contient pas de connexion Roblox. Connecte ce compte dans Roblox et sauvegarde-le à nouveau."
        )
    })?;
    log::line(format!("  cookie trouvé ({} caractères)", cookie.len()));
    let ticket = auth_ticket(&cookie)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let tracker = now % 1_000_000_000_000;
    let uri = format!(
        "roblox-player:1+launchmode:app+gameinfo:{ticket}+launchtime:{now}+browsertrackerid:{tracker}+robloxLocale:en_us+gameLocale:en_us+LaunchExp:InApp"
    );
    // Ne pas écrire le ticket dans le log.
    log::line("  lancement de roblox-player (ticket masqué)");
    // Lance directement RobloxPlayerBeta.exe avec l'URI (comme Bloxstrap),
    // sans passer par l'installeur de Roblox : celui-ci plante quand le
    // verrou « une seule fenêtre » est tenu par AccountSwitcher.
    match exe() {
        Some(p) => {
            let mut c = std::process::Command::new(&p);
            c.arg(&uri);
            if let Some(dir) = p.parent() {
                c.current_dir(dir);
            }
            c.spawn().map_err(|e| e.to_string())?;
        }
        None => crate::process::launch_quiet(&uri).map_err(|e| e.to_string())?,
    }
    Ok(restarted)
}

/// Extrait la valeur `.ROBLOSECURITY` d'un RobloxCookies.dat sauvegardé.
fn security_cookie(file: &[u8]) -> Option<String> {
    let mut texts: Vec<Vec<u8>> = vec![file.to_vec()];
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(file) {
        if let Some(b64) = v.get("CookiesData").and_then(|d| d.as_str()) {
            if let Some(raw) = base64_decode(b64) {
                match crate::crypto::unprotect_foreign(&raw) {
                    Ok(plain) => texts.insert(0, plain),
                    Err(e) => {
                        log::line(format!("  cookies Roblox : déchiffrement impossible ({e})"));
                        texts.insert(0, raw);
                    }
                }
            }
        }
    }
    const START: &str = "_|WARNING:";
    for t in texts {
        let s = String::from_utf8_lossy(&t);
        if let Some(i) = s.find(START) {
            let v: String = s[i..].chars().take_while(|c| !c.is_whitespace() && *c != ';' && *c != '"').collect();
            if v.len() > 100 {
                return Some(v);
            }
        }
    }
    None
}

/// Demande un ticket de connexion à auth.roblox.com (comme le site web).
fn auth_ticket(cookie: &str) -> Result<String, String> {
    const URL: &str = "https://auth.roblox.com/v1/authentication-ticket";
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(15)).build();
    let send = |csrf: Option<&str>| {
        let mut r = agent
            .post(URL)
            .set("Cookie", &format!(".ROBLOSECURITY={cookie}"))
            .set("Referer", "https://www.roblox.com/")
            .set("Origin", "https://www.roblox.com")
            .set("Content-Type", "application/json");
        if let Some(t) = csrf {
            r = r.set("X-CSRF-TOKEN", t);
        }
        r.send_string("{}")
    };
    let resp = match send(None) {
        Ok(r) => r,
        Err(ureq::Error::Status(403, r)) => {
            let csrf = r.header("x-csrf-token").map(str::to_string).ok_or_else(|| {
                log::line("  roblox : 403 sans jeton CSRF");
                bad_session()
            })?;
            match send(Some(&csrf)) {
                Ok(r) => r,
                Err(ureq::Error::Status(code, _)) => {
                    log::line(format!("  roblox : ticket refusé ({code})"));
                    return Err(bad_session());
                }
                Err(e) => return Err(network(e)),
            }
        }
        Err(ureq::Error::Status(code, _)) => {
            log::line(format!("  roblox : ticket refusé ({code})"));
            return Err(bad_session());
        }
        Err(e) => return Err(network(e)),
    };
    resp.header("rbx-authentication-ticket").map(str::to_string).ok_or_else(|| {
        log::line("  roblox : réponse sans ticket");
        bad_session()
    })
}

fn bad_session() -> String {
    crate::tf!(
        "Roblox refused this save (signed out or expired). Sign in to this account in Roblox and save it again.",
        "Roblox a refusé cette sauvegarde (déconnectée ou expirée). Connecte ce compte dans Roblox et sauvegarde-le à nouveau."
    )
}

fn network(e: ureq::Error) -> String {
    log::line(format!("  roblox : erreur réseau {e}"));
    crate::tf!("Could not reach Roblox. Check your internet connection.", "Impossible de joindre Roblox. Vérifie ta connexion internet.")
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\r' | b'\n' | b' ' => continue,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b64() {
        assert_eq!(base64_decode("aGVsbG8gd29ybGQ=").unwrap(), b"hello world");
    }

    #[test]
    fn cookie_from_plain_text() {
        let v = format!("_|WARNING:-DO-NOT-SHARE-THIS.--Sharing|_{}", "A".repeat(200));
        let f = format!(".roblox.com\tTRUE\t/\tTRUE\t0\t.ROBLOSECURITY\t{v}\n.roblox.com\tRBXID\tx");
        assert_eq!(security_cookie(f.as_bytes()).unwrap(), v);
    }
}
