//! Thin, safe-ish wrappers over the Win32 calls this app needs.
//!
//! Window handles are passed around as `isize` (the `windows` crate's `HWND`
//! wraps a raw pointer and is therefore not `Send`), and converted at the
//! boundary with [`hwnd`].

pub mod console;
pub mod gui;
pub mod hooks;
pub mod monitor;
pub mod process;
pub mod window;

use std::ffi::c_void;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

#[inline]
pub fn hwnd(h: isize) -> HWND {
    HWND(h as *mut c_void)
}

/// Per-Monitor-V2 DPI awareness. The manifest already requests it; this call
/// is a harmless belt-and-braces (it fails with "access denied" when already set).
pub fn init_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Is *this* process running elevated?
pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elev as *mut _ as *mut c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elev.TokenIsElevated != 0
    }
}

/// Launches this EXE again with the "runas" verb (UAC prompt). Returns false if
/// the user declined or the launch failed.
pub fn relaunch_as_admin() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let file = HSTRING::from(exe.as_os_str());
    let r = unsafe {
        ShellExecuteW(None, w!("runas"), &file, w!("--restarted"), PCWSTR::null(), SW_SHOWNORMAL)
    };
    // ShellExecute returns a pseudo-HINSTANCE; values > 32 mean success.
    (r.0 as isize) > 32
}

/// Opens a file with its default handler, falling back to Notepad.
pub fn open_file(path: &std::path::Path) {
    let file = HSTRING::from(path.as_os_str());
    let r = unsafe { ShellExecuteW(None, w!("open"), &file, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    if (r.0 as isize) <= 32 {
        let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
    }
}
