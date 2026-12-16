//! One-shot Riot restart. The elevated process never receives session data or a command.
use super::*;
use crate::{providers::Riot, Provider};
use std::os::windows::{
    fs::OpenOptionsExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use windows_sys::Win32::{Foundation::*, System::Threading::*};

const CLIENT: &str = r"C:\Riot Games\Riot Client\RiotClientServices.exe";
const FLAG: &str = "--riot-restart-once";
fn error() -> io::Error {
    io::Error::other(crate::lang::t(
        "Riot restart failed. Check the client and try again.",
        "Redémarrage de Riot impossible. Vérifie le client et réessaie.",
    ))
}

struct Signals {
    ready: OwnedHandle,
    go: OwnedHandle,
    cancel: OwnedHandle,
}
impl Signals {
    fn new(key: &str, create: bool) -> io::Result<Self> {
        if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(error());
        }
        let event = |suffix: &str| -> io::Result<OwnedHandle> {
            let name: Vec<_> = format!(r"Local\AccountSwitcher-{key}-{suffix}")
                .encode_utf16()
                .chain([0])
                .collect();
            // SAFETY: name is NUL terminated, every successful call returns a new handle.
            unsafe {
                let h = if create {
                    CreateEventW(std::ptr::null(), 1, 0, name.as_ptr())
                } else {
                    OpenEventW(
                        EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                        0,
                        name.as_ptr(),
                    )
                };
                if h.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let exists = create && GetLastError() == ERROR_ALREADY_EXISTS;
                let handle = OwnedHandle::from_raw_handle(h);
                if exists {
                    return Err(error());
                }
                Ok(handle)
            }
        };
        Ok(Self {
            ready: event("ready")?,
            go: event("go")?,
            cancel: event("cancel")?,
        })
    }
}
fn signal(h: &OwnedHandle) -> io::Result<()> {
    // SAFETY: the owner keeps the event open for this call.
    if unsafe { SetEvent(h.as_raw_handle()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn wait(first: &OwnedHandle, second: &OwnedHandle, ms: u32) -> io::Result<()> {
    let pair = [first.as_raw_handle(), second.as_raw_handle()];
    // SAFETY: both handles remain open until the wait ends.
    if unsafe { WaitForMultipleObjects(2, pair.as_ptr(), 0, ms) } != WAIT_OBJECT_0 {
        return Err(error());
    }
    Ok(())
}
pub(crate) struct Restart {
    events: Signals,
    child: OwnedHandle,
}
impl Drop for Restart {
    fn drop(&mut self) {
        let _ = signal(&self.events.cancel);
    }
}
impl Restart {
    pub(crate) fn launch(self) -> io::Result<()> {
        signal(&self.events.go)?;
        let mut code = 0;
        // SAFETY: owned process handle and writable exit code. Wait for the helper only.
        unsafe {
            if WaitForSingleObject(self.child.as_raw_handle(), INFINITE) != WAIT_OBJECT_0
                || GetExitCodeProcess(self.child.as_raw_handle(), &mut code) == 0
                || code != 42
            {
                return Err(error());
            }
        }
        Ok(())
    }
}
fn forced() -> bool {
    [r"HKCU", r"HKLM"].iter().any(|root| {
        reg_query(
            &format!(r"{root}\Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers"),
            CLIENT,
        )
        .is_some_and(|s| {
            s.split_whitespace()
                .any(|v| v.eq_ignore_ascii_case("RUNASADMIN"))
        })
    })
}
pub(crate) fn begin(p: &dyn Provider, target: &str) -> crate::Result<Option<Restart>> {
    if p.id() != "riot" || !target.eq_ignore_ascii_case(CLIENT) {
        return Ok(None);
    }
    let list = running_processes()?;
    if Riot.games().iter().any(|n| contains(&list, n)) {
        return Err(io::Error::other("Quitte la partie avant de changer de compte.").into());
    }
    if !Riot.processes().iter().any(|n| contains(&list, n)) || !forced() {
        return Ok(None);
    }
    let mut bytes = [0; 16];
    getrandom::getrandom(&mut bytes).map_err(|_| error())?;
    let key = format!("{:032x}", u128::from_le_bytes(bytes));
    let events = Signals::new(&key, true)?;
    let child = elevate(
        std::env::current_exe()?.as_os_str(),
        &format!("{FLAG} {key}"),
    )?;
    let restart = Restart { events, child };
    wait(&restart.events.ready, &restart.child, 60000)?;
    ensure_closed(Riot.processes())?;
    Ok(Some(restart))
}
pub fn dispatch() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(FLAG)) {
        return;
    }
    let key = args.next().unwrap_or_default();
    let ok = args.next().is_none() && run(&key.to_string_lossy()).is_ok();
    std::process::exit(if ok { 42 } else { 1 });
}
fn run(key: &str) -> crate::Result<()> {
    let events = Signals::new(key, false)?;
    if !forced() {
        return Err(error().into());
    }
    let _locked = verified_client()?;
    close_inner(&Riot, true)?;
    signal(&events.ready)?;
    wait(&events.go, &events.cancel, 60000)?;
    ensure_closed(Riot.games())?;
    ensure_closed(Riot.processes())?;
    validate_target("riot", CLIENT, &[])?;
    Command::new(CLIENT)
        .current_dir(r"C:\Riot Games\Riot Client")
        .spawn()?;
    Ok(())
}

fn verified_client() -> io::Result<std::fs::File> {
    use windows_sys::Win32::Security::{
        Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE},
        WinTrust::*,
    };
    validate_target("riot", CLIENT, &[])?;
    let file = std::fs::File::options()
        .read(true)
        .share_mode(1)
        .open(CLIENT)?;
    let path: Vec<_> = CLIENT.encode_utf16().chain([0]).collect();
    // SAFETY: retain the file and path through VERIFY and CLOSE. Certificate pointers
    // belong to the trust state and are used only before CLOSE.
    unsafe {
        let mut info: WINTRUST_FILE_INFO = std::mem::zeroed();
        info.cbStruct = std::mem::size_of_val(&info) as _;
        info.pcwszFilePath = path.as_ptr();
        info.hFile = file.as_raw_handle();
        let mut data: WINTRUST_DATA = std::mem::zeroed();
        data.cbStruct = std::mem::size_of_val(&data) as _;
        data.dwUIChoice = WTD_UI_NONE;
        data.dwUnionChoice = WTD_CHOICE_FILE;
        data.Anonymous.pFile = &mut info;
        data.dwStateAction = WTD_STATEACTION_VERIFY;
        data.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL;
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let valid = WinVerifyTrust(INVALID_HANDLE_VALUE, &mut action, (&raw mut data).cast()) == 0;
        let publisher = || -> Option<String> {
            let state = WTHelperProvDataFromStateData(data.hWVTStateData);
            if state.is_null() {
                return None;
            }
            let signer = WTHelperGetProvSignerFromChain(state, 0, 0, 0).as_ref()?;
            if signer.csCertChain == 0 {
                return None;
            }
            let cert = signer.pasCertChain.as_ref()?.pCert;
            if cert.is_null() {
                return None;
            }
            let mut name = [0u16; 256];
            let len = CertGetNameStringW(
                cert,
                CERT_NAME_SIMPLE_DISPLAY_TYPE,
                0,
                std::ptr::null(),
                name.as_mut_ptr(),
                256,
            ) as usize;
            String::from_utf16(name.get(..len.checked_sub(1)?)?).ok()
        };
        let ok = valid && publisher().as_deref() == Some("Riot Games, Inc.");
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(INVALID_HANDLE_VALUE, &mut action, (&raw mut data).cast());
        if !ok {
            return Err(error());
        }
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handshake() {
        let key = format!("{:032x}", std::process::id());
        let parent = Signals::new(&key, true).unwrap();
        let child = Signals::new(&key, false).unwrap();
        assert!(Signals::new(&key, true).is_err());
        assert!(Signals::new("invalid", false).is_err());
        signal(&child.ready).unwrap();
        wait(&parent.ready, &parent.cancel, 0).unwrap();
        assert!(wait(&child.go, &child.cancel, 0).is_err());
        signal(&parent.go).unwrap();
        wait(&child.go, &child.cancel, 0).unwrap();
    }
    #[test]
    fn cancelled() {
        let key = format!("{:032x}", u128::from(std::process::id()) + 1);
        let parent = Signals::new(&key, true).unwrap();
        let child = Signals::new(&key, false).unwrap();
        signal(&parent.cancel).unwrap();
        assert!(wait(&child.go, &child.cancel, 100).is_err());
    }
    #[test]
    #[ignore]
    fn local_install() {
        assert!(forced());
        verified_client().unwrap();
    }
}
