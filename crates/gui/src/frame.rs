//! Fenêtre sans bordure système sous Windows : coins arrondis natifs
//! (Windows 11) et redimensionnement en largeur par les bords gauche/droit géré par Windows
//! (`WM_NCHITTEST`), comme une fenêtre classique. Rien d'autre n'est touché.

#[cfg(windows)]
pub fn setup(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = cc.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    let hwnd = h.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    unsafe { win::setup(hwnd) };
}

#[cfg(not(windows))]
pub fn setup(_cc: &eframe::CreationContext<'_>) {}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, IsZoomed, HTLEFT, HTRIGHT, WM_NCHITTEST,
    };

    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWCP_ROUND: u32 = 2;

    pub unsafe fn setup(hwnd: HWND) {
        unsafe {
            // Coins arrondis + fin liseré gris (ignoré sans erreur avant Windows 11).
            let round = DWMWCP_ROUND;
            DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const u32 as _, 4);
            let border: u32 = 0x0042_4140; // COLORREF 0x00BBGGRR = gris (64, 65, 66)
            DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const u32 as _, 4);
            SetWindowSubclass(hwnd, Some(subclass), 0xA5_5E7C, 0);
        }
    }

    unsafe extern "system" fn subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
        unsafe {
            if msg == WM_NCHITTEST && IsZoomed(hwnd) == 0 {
                let x = (lparam & 0xFFFF) as u16 as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as i32;
                let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                if GetWindowRect(hwnd, &mut r) != 0 {
                    // Bande de 6 px, adaptée à l'échelle d'affichage.
                    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
                    let m = 6 * dpi / 96;
                    // La hauteur suit le contenu : seuls les bords gauche et droit se tirent.
                    let hit = if x < r.left + m {
                        HTLEFT
                    } else if x >= r.right - m {
                        HTRIGHT
                    } else {
                        0
                    };
                    if hit != 0 {
                        return hit as LRESULT;
                    }
                }
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
    }
}
