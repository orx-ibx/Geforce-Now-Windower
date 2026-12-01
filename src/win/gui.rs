//! Direct Win32 control of our own (eframe/winit) window.
//!
//! Show/hide goes through Win32 rather than egui viewport commands so that the
//! tray, the hotkey and a second launch can bring the window back even while
//! eframe is not running egui passes for a hidden window.

use super::hwnd;
use crate::shared;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hwnd_of(w: &impl HasWindowHandle) -> Option<isize> {
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

pub fn show(h: isize) {
    unsafe {
        let w = hwnd(h);
        let cmd = if IsIconic(w).as_bool() {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        let _ = ShowWindow(w, cmd);
        let _ = BringWindowToTop(w);
        let _ = SetForegroundWindow(w);
    }
    if let Some(s) = shared::global() {
        s.wake(); // make eframe run a pass for the freshly shown window
    }
}

pub fn hide(h: isize) {
    unsafe {
        let _ = ShowWindow(hwnd(h), SW_HIDE);
    }
}

/// Tray left-click semantics that do not depend on focus state:
/// hidden -> show; minimized -> restore + focus; visible -> hide.
pub fn toggle(h: isize) {
    let (visible, iconic) = unsafe {
        (
            IsWindowVisible(hwnd(h)).as_bool(),
            IsIconic(hwnd(h)).as_bool(),
        )
    };
    if !visible || iconic {
        show(h);
    } else {
        hide(h);
    }
}

const SUBCLASS_ID: usize = 0x6746;

/// True when the mouse cursor is inside this window's rectangle. A title-bar
/// click has the cursor over our window; a taskbar click has it over the taskbar.
unsafe fn cursor_over_window(h: HWND) -> bool {
    let mut pt = POINT::default();
    let mut r = RECT::default();
    GetCursorPos(&mut pt).is_ok()
        && GetWindowRect(h, &mut r).is_ok()
        && pt.x >= r.left
        && pt.x < r.right
        && pt.y >= r.top
        && pt.y < r.bottom
}

unsafe extern "system" fn subclass_proc(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // Minimize button -> hide to tray (no taskbar button left behind).
    if msg == WM_SYSCOMMAND && (wp.0 & 0xFFF0) == SC_MINIMIZE as usize {
        if let Some(s) = shared::global() {
            if s.minimize_to_tray
                .load(std::sync::atomic::Ordering::Relaxed)
                && s.tray_ok.load(std::sync::atomic::Ordering::Relaxed)
                && cursor_over_window(h)
            {
                let _ = ShowWindow(h, SW_HIDE);
                return LRESULT(0);
            }
        }
    }
    DefSubclassProc(h, msg, wp, lp)
}

/// Installs the minimize-to-tray interceptor on our window (must run on the window's thread).
pub fn install_minimize_hook(h: isize) {
    unsafe {
        let _ = SetWindowSubclass(hwnd(h), Some(subclass_proc), SUBCLASS_ID, 0);
    }
}

/// Dark title bar to match the UI (Windows 10 1903+; ignored elsewhere).
pub fn dark_title_bar(h: isize) {
    let on: i32 = 1;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd(h),
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &on as *const _ as *const c_void,
            4,
        );
    }
}

/// Bring a window to the front after another instance called `AllowSetForegroundWindow`.
pub fn is_hidden(h: isize) -> bool {
    unsafe { !IsWindowVisible(hwnd(h)).as_bool() }
}
