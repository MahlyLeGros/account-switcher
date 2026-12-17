//! Opérations locales sans shell ni élévation de l'application.
use std::io;
#[cfg(windows)]
mod epic_exit;
#[cfg(windows)]
pub mod riot_restart;
#[cfg(windows)]
pub use epic_exit::enable_epic_auto_close;
#[cfg(windows)]
use std::{path::PathBuf, process::Command};

#[cfg(windows)]
fn system_tool(name: &str) -> io::Result<Command> {
    use std::{
        ffi::OsString,
        os::windows::{ffi::OsStringExt, process::CommandExt},
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buffer = [0u16; 32768];
    // SAFETY: tampon accessible en écriture, taille exprimée en unités UTF-16.
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as _) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err(io::Error::last_os_error());
    }
    let dir = PathBuf::from(OsString::from_wide(&buffer[..len]));
    let mut cmd = Command::new(dir.join(name));
    cmd.creation_flags(0x0800_0000);
    Ok(cmd)
}

#[cfg(windows)]
pub fn running_processes() -> io::Result<Vec<String>> {
    Ok(process_entries()?
        .into_iter()
        .map(|(_, name)| name)
        .collect())
}
#[cfg(windows)]
fn process_entries() -> io::Result<Vec<(u32, String)>> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE},
        System::Diagnostics::ToolHelp::*,
    };
    // SAFETY: le handle reste valide pendant l'énumération et est fermé dans tous les cas.
    unsafe {
        let handle = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of_val(&entry) as u32;
        let mut list = Vec::new();
        let mut ok = Process32FirstW(handle, &mut entry);
        while ok != 0 {
            let end = entry
                .szExeFile
                .iter()
                .position(|&x| x == 0)
                .unwrap_or(entry.szExeFile.len());
            list.push((
                entry.th32ProcessID,
                String::from_utf16_lossy(&entry.szExeFile[..end]),
            ));
            ok = Process32NextW(handle, &mut entry);
        }
        let err = io::Error::last_os_error();
        CloseHandle(handle);
        if list.is_empty() || err.raw_os_error() != Some(ERROR_NO_MORE_FILES as i32) {
            return Err(err);
        }
        Ok(list)
    }
}

#[cfg(not(windows))]
pub fn running_processes() -> io::Result<Vec<String>> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn contains(list: &[String], name: &str) -> bool {
    list.iter().any(|entry| name.eq_ignore_ascii_case(entry))
}

pub(crate) fn ensure_closed(names: &[&str]) -> io::Result<()> {
    if !names.is_empty() {
        let running = running_processes()?;
        if names.iter().any(|n| contains(&running, n)) {
            return Err(io::Error::other(
                "ferme le launcher et le jeu avant de continuer",
            ));
        }
    }
    Ok(())
}

pub(crate) fn close(provider: &dyn crate::Provider) -> crate::Result<()> {
    close_inner(provider, false)
}

fn close_inner(provider: &dyn crate::Provider, _helper: bool) -> crate::Result<()> {
    let names = provider.processes();
    if names.is_empty() {
        return Ok(());
    }
    let running = running_processes()?;
    if provider.games().iter().any(|name| contains(&running, name)) {
        return Err(io::Error::other("un jeu est en cours, quitte-le avant de basculer").into());
    }
    if !names.iter().any(|name| contains(&running, name)) {
        return Ok(());
    }
    #[cfg(windows)]
    {
        let session = current_session()?;
        let filter = format!("SESSION eq {session}");
        for name in names.iter().filter(|n| contains(&running, n)) {
            let _ = system_tool("taskkill.exe")?
                .args(["/FI", &filter, "/IM", name])
                .output()?;
        }
        if wait_for_exit(names, 12)? {
            return Ok(());
        }
        if provider.id() == "epic" && crate::providers::epic_is_new_launcher() {
            epic_exit::close_remaining(session)?;
            if wait_for_exit(names, 4)? {
                return Ok(());
            }
        }
        if _helper {
            let list = running_processes()?;
            if provider.games().iter().any(|n| contains(&list, n)) {
                return Err(io::Error::other("Jeu en cours").into());
            }
            for name in names.iter().filter(|n| contains(&list, n)) {
                let _ = system_tool("taskkill.exe")?
                    .args(["/F", "/FI", &filter, "/IM", name])
                    .output()?;
            }
            if wait_for_exit(names, 20)? {
                return Ok(());
            }
        } else if matches!(provider.id(), "riot" | "epic") {
            // Ne pas demander une élévation distincte pour fermer Riot.
            let _waiting = Waiting::begin(provider.id() == "epic");
            if wait_for_launcher(provider, 180, running_processes, || {
                std::thread::sleep(std::time::Duration::from_millis(250))
            })? {
                return Ok(());
            }
        }
    }
    Err(crate::Error::LauncherStillRunning(
        provider.display_name().into(),
    ))
}

#[cfg(windows)]
fn current_session() -> io::Result<u32> {
    let mut id = 0;
    // SAFETY: le pointeur de sortie reste valide pendant l'appel.
    if unsafe {
        windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(std::process::id(), &mut id)
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(id)
}

#[cfg(windows)]
fn wait_for_exit(names: &[&str], attempts: usize) -> io::Result<bool> {
    for _ in 0..attempts {
        let list = running_processes()?;
        if !names.iter().any(|n| contains(&list, n)) {
            return Ok(true);
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Ok(false)
}

use std::sync::atomic::{AtomicBool, Ordering};
static WAITING_FOR_EPIC: AtomicBool = AtomicBool::new(false);
pub fn waiting_for_epic() -> bool {
    WAITING_FOR_EPIC.load(Ordering::Relaxed)
}
static WAITING_FOR_RIOT: AtomicBool = AtomicBool::new(false);
pub fn waiting_for_riot() -> bool {
    WAITING_FOR_RIOT.load(Ordering::Relaxed)
}
struct Waiting(&'static AtomicBool);
impl Waiting {
    fn begin(epic: bool) -> Self {
        let flag = if epic {
            &WAITING_FOR_EPIC
        } else {
            &WAITING_FOR_RIOT
        };
        flag.store(true, Ordering::Relaxed);
        Self(flag)
    }
}
impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

fn wait_for_launcher(
    provider: &dyn crate::Provider,
    attempts: usize,
    mut snapshot: impl FnMut() -> io::Result<Vec<String>>,
    mut pause: impl FnMut(),
) -> io::Result<bool> {
    for _ in 0..attempts {
        let running = snapshot()?;
        if provider.games().iter().any(|n| contains(&running, n)) {
            return Err(io::Error::other(crate::lang::t(
                "Exit the game first.",
                "Quitte le jeu avant de basculer.",
            )));
        }
        if !provider.processes().iter().any(|n| contains(&running, n)) {
            return Ok(true);
        }
        pause();
    }
    Ok(false)
}

#[cfg(windows)]
fn request_admin(file: &std::ffi::OsStr) -> io::Result<()> {
    elevate(file, "").map(drop)
}

#[cfg(windows)]
fn elevate(file: &std::ffi::OsStr, params: &str) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, OwnedHandle},
    };
    let args: Vec<_> = params.encode_utf16().chain([0]).collect();
    use windows_sys::Win32::UI::{
        Shell::{
            ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
            SHELLEXECUTEINFOW,
        },
        WindowsAndMessaging::SW_SHOWNORMAL,
    };
    let path: Vec<_> = file.encode_wide().chain([0]).collect();
    // SAFETY: buffers UTF-16 terminés par NUL et conservés jusqu'au retour.
    // Ne jamais attendre la sortie du launcher relancé.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of_val(&info) as u32;
        info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = windows_sys::w!("runas");
        info.lpFile = path.as_ptr();
        if !params.is_empty() {
            info.lpParameters = args.as_ptr();
        }
        info.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut info) == 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(1223) {
                return Err(io::Error::other(crate::lang::t(
                    "Windows approval cancelled.",
                    "Autorisation Windows annulée.",
                )));
            }
            return Err(err);
        }
        if info.hProcess.is_null() {
            return Err(io::Error::other("Processus absent"));
        }
        Ok(OwnedHandle::from_raw_handle(info.hProcess))
    }
}

#[cfg(any(windows, test))]
fn start_exe(
    id: &str,
    start: impl FnOnce() -> io::Result<()>,
    prompt: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    match start() {
        Err(err) if id == "riot" && err.raw_os_error() == Some(740) => prompt(),
        result => result,
    }
}

pub(crate) fn launch_quiet(uri: &str) -> io::Result<()> {
    launch("protocol", uri, &[])
}
fn valid_uri(id: &str, target: &str) -> bool {
    if id == "protocol" {
        return target.starts_with("roblox-player:") && !target.chars().any(char::is_control);
    }

    matches!(
        (id, target),
        ("epic", "com.epicgames.launcher://")
            | ("roblox", "roblox://")
            | ("steam", "steam://open/main")
            | ("ubisoft", "uplay://")
    )
}

pub(crate) fn validate_target(id: &str, target: &str, args: &[String]) -> io::Result<()> {
    #[cfg(test)]
    if target == "simulation" && args.is_empty() {
        return Ok(());
    }
    let invalid = || io::Error::other("cible du launcher invalide ou installation introuvable");
    if !args.is_empty() {
        return Err(invalid());
    }
    if valid_uri(id, target) {
        return Ok(());
    }
    let p = std::path::Path::new(target);
    let valid_names: &[&str] = match id {
        "riot" => &["RiotClientServices.exe"],
        "steam" => &["steam.exe"],
        "epic" => &["EpicGamesLauncher.exe"],
        "roblox" => &["RobloxPlayerBeta.exe"],
        "battlenet" => &["Battle.net Launcher.exe", "Battle.net.exe"],
        "ubisoft" => &["UbisoftConnect.exe", "upc.exe"],
        _ => return Err(invalid()),
    };
    if !matches!(p.components().next(),Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_)))
        || !p.is_absolute()
        || !p
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| valid_names.iter().any(|s| n.eq_ignore_ascii_case(s)))
    {
        return Err(invalid());
    }
    crate::files::check(p)?;
    if !p.is_file() {
        return Err(invalid());
    }
    Ok(())
}

pub(crate) fn launch(id: &str, target: &str, args: &[String]) -> io::Result<()> {
    validate_target(id, target, args)?;
    #[cfg(test)]
    if target == "simulation" {
        return Ok(());
    }
    #[cfg(windows)]
    {
        if valid_uri(id, target) {
            use windows_sys::Win32::UI::{
                Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL,
            };
            let text: Vec<u16> = target.encode_utf16().chain([0]).collect();
            // SAFETY: URI autorisée, terminée par NUL et valide pendant tout l'appel.
            let r = unsafe {
                ShellExecuteW(
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    text.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    SW_SHOWNORMAL,
                )
            };
            if r as isize <= 32 {
                return Err(io::Error::other("ouverture du protocole impossible"));
            }
        } else {
            start_exe(
                id,
                || Command::new(target).spawn().map(|_| ()),
                || {
                    validate_target(id, target, args)?;
                    request_admin(std::ffi::OsStr::new(target))
                },
            )?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    Err(io::ErrorKind::Unsupported.into())
}

pub(crate) fn reg_query(key: &str, value: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let o = system_tool("reg.exe")
            .ok()?
            .args(["query", key, "/v", value])
            .output()
            .ok()?;
        if !o.status.success() {
            return None;
        }
        parse_reg_query(&String::from_utf8_lossy(&o.stdout), value)
    }
    #[cfg(not(windows))]
    {
        let _ = (key, value);
        None
    }
}

pub(crate) fn reg_set(key: &str, value: &str, kind: &str, data: &str) -> io::Result<()> {
    #[cfg(windows)]
    {
        let o = system_tool("reg.exe")?
            .args(["add", key, "/v", value, "/t", kind, "/d", data, "/f"])
            .output()?;
        if !o.status.success() {
            return Err(io::Error::other("écriture impossible dans le registre"));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (key, value, kind, data);
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn parse_reg_query(text: &str, value: &str) -> Option<String> {
    for line in text.lines() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix(value) else {
            continue;
        };
        let mut parts = rest.trim_start().splitn(2, char::is_whitespace);
        let kind = parts.next()?;
        if !kind.starts_with("REG_") {
            continue;
        }
        let data = parts.next().unwrap_or("").trim().to_string();
        return Some(data);
    }
    None
}

#[cfg(test)]
mod reg_tests {
    #[test]
    fn only_known_protocols_are_accepted() {
        assert!(super::validate_target("steam", "steam://open/main", &[]).is_ok());
        assert!(super::validate_target("epic", "steam://open/main", &[]).is_err());
        assert!(super::validate_target("riot", "RiotClientServices.exe", &[]).is_err());
        assert!(super::validate_target("steam", "steam://open/main", &["arg".into()]).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn system_snapshot_includes_test_process() {
        let name = std::env::current_exe().unwrap();
        assert!(super::contains(
            &super::running_processes().unwrap(),
            name.file_name().unwrap().to_str().unwrap()
        ));
    }
    #[test]
    fn parse() {
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\r\n    AutoLoginUser    REG_SZ    mon_compte\r\n\r\n";
        assert_eq!(
            super::parse_reg_query(out, "AutoLoginUser").as_deref(),
            Some("mon_compte")
        );
        let empty = "    AutoLoginUser    REG_SZ    \r\n";
        assert_eq!(
            super::parse_reg_query(empty, "AutoLoginUser").as_deref(),
            Some("")
        );
    }
}

#[cfg(test)]
mod riot_tests {
    use super::*;
    #[test]
    fn only_riot_error_740_requests_consent() {
        start_exe("riot", || Err(io::Error::from_raw_os_error(740)), || Ok(())).unwrap();
        start_exe("riot", || Ok(()), || panic!()).unwrap();
        for (id, code) in [("steam", 740), ("riot", 2)] {
            assert_eq!(
                start_exe(id, || Err(io::Error::from_raw_os_error(code)), || panic!())
                    .unwrap_err()
                    .raw_os_error(),
                Some(code)
            );
        }
        assert!(start_exe(
            "riot",
            || Err(io::Error::from_raw_os_error(740)),
            || Err(io::ErrorKind::PermissionDenied.into())
        )
        .is_err());
    }
    #[test]
    fn epic_waits_for_last_helper() {
        let epic = crate::providers::Epic;
        let mut states = [
            vec!["EpicGamesLauncher.exe".into()],
            vec!["EpicWebHelper.exe".into()],
            vec![],
        ]
        .into_iter();
        let mut pauses = 0;
        assert!(
            wait_for_launcher(&epic, 3, || Ok(states.next().unwrap()), || pauses += 1).unwrap()
        );
        assert_eq!(pauses, 2);
        assert!(
            !wait_for_launcher(&epic, 2, || Ok(vec!["EpicWebHelper.exe".into()]), || {}).unwrap()
        );
    }
    #[test]
    fn wait_resumes_on_exit_and_stops_for_games_or_timeout() {
        let running = || Ok(vec!["RiotClientServices.exe".into()]);
        let mut states = [running(), Ok(vec![])].into_iter();
        assert!(
            wait_for_launcher(&crate::providers::Riot, 3, || states.next().unwrap(), || {})
                .unwrap()
        );
        assert!(!wait_for_launcher(&crate::providers::Riot, 2, running, || {}).unwrap());
        assert!(wait_for_launcher(
            &crate::providers::Riot,
            2,
            || Ok(vec!["VALORANT.exe".into()]),
            || {}
        )
        .is_err());
        assert!(wait_for_launcher(
            &crate::providers::Riot,
            2,
            || Err(io::ErrorKind::PermissionDenied.into()),
            || {}
        )
        .is_err());
    }
}
