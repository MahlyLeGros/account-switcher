use super::{io, process_entries, AtomicBool, Ordering};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::*,
    System::{RemoteDesktop::ProcessIdToSessionId, Threading::*},
};

static AUTO_CLOSE: AtomicBool = AtomicBool::new(false);
pub fn enable_epic_auto_close() {
    AUTO_CLOSE.store(true, Ordering::Relaxed);
}

// Keep the verified handle so PID reuse cannot redirect the action.
fn verified(pid: u32, session: u32, expected: &str) -> Option<OwnedHandle> {
    let mut buffer = vec![0u16; 32768];
    let mut size = buffer.len() as u32;
    let mut actual = 0;
    // SAFETY: the handle is owned, and the buffer is sized in UTF-16 code units.
    unsafe {
        let raw = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
            0,
            pid,
        );
        if raw.is_null() {
            return None;
        }
        let handle = OwnedHandle::from_raw_handle(raw);
        if ProcessIdToSessionId(pid, &mut actual) == 0
            || actual != session
            || QueryFullProcessImageNameW(raw, 0, buffer.as_mut_ptr(), &mut size) == 0
            || WaitForSingleObject(raw, 0) != WAIT_TIMEOUT
        {
            return None;
        }
        String::from_utf16(&buffer[..size as usize])
            .ok()?
            .eq_ignore_ascii_case(expected)
            .then_some(handle)
    }
}

fn finish(handles: Vec<OwnedHandle>) -> io::Result<()> {
    for handle in handles {
        let h = handle.as_raw_handle();
        // SAFETY: only the verified instance is targeted, never its children.
        unsafe {
            if WaitForSingleObject(h, 0) == WAIT_OBJECT_0 {
                continue;
            }
            if TerminateProcess(h, 1) == 0 {
                let err = io::Error::last_os_error();
                if WaitForSingleObject(h, 0) != WAIT_OBJECT_0 {
                    return Err(err);
                }
            }
            if WaitForSingleObject(h, 5000) != WAIT_OBJECT_0 {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
    }
    Ok(())
}

pub(super) fn close_remaining(session: u32) -> crate::Result<()> {
    if !AUTO_CLOSE.load(Ordering::Relaxed) {
        return Ok(());
    }
    let path =
        crate::providers::local_app_data()?.join(r"Epic Games\Launcher\EpicGamesLauncher.exe");
    let Some(expected) = path.to_str() else {
        return Ok(());
    };
    let handles = process_entries()?
        .into_iter()
        .filter(|(_, name)| name.eq_ignore_ascii_case("EpicGamesLauncher.exe"))
        .filter_map(|(pid, _)| verified(pid, session, expected))
        .collect();
    finish(handles)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_matching_child_exits_without_prompt() {
        use std::process::{Command, Stdio};
        let mut child = Command::new("cmd.exe")
            .args(["/D", "/Q"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let session = super::super::current_session().unwrap();
        let path = format!(r"{}\System32\cmd.exe", std::env::var("SystemRoot").unwrap());
        assert!(verified(pid, session, "EpicGamesLauncher.exe").is_none());
        assert!(verified(pid, session + 1, &path).is_none());
        let target = || vec![verified(pid, session, &path).unwrap()];
        assert!(child.try_wait().unwrap().is_none());
        finish(target()).unwrap();
        assert!(child.try_wait().unwrap().is_some());
        finish(vec![]).unwrap();
    }
}
