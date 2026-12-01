//! Window inspection and manipulation helpers.

use super::{hwnd, monitor};
use windows::core::Error;
use windows::core::BOOL;
use windows::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED, E_ACCESSDENIED, HWND, LPARAM, RECT, SetLastError, WIN32_ERROR};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WS_CAPTION_BITS: u32 = 0x00C0_0000; // WS_BORDER | WS_DLGFRAME

/// Failure of a window operation. `AccessDenied` usually means the target is
/// elevated while we are not (UIPI).
#[derive(Debug, Clone)]
pub enum WinErr {
    AccessDenied,
    Other(String),
}

impl WinErr {
    fn from(e: Error) -> Self {
        if e.code() == E_ACCESSDENIED {
            WinErr::AccessDenied
        } else {
            WinErr::Other(e.to_string())
        }
    }
}

impl std::fmt::Display for WinErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WinErr::AccessDenied => write!(f, "access denied"),
            WinErr::Other(s) => write!(f, "{s}"),
        }
    }
}

pub fn is_window(h: isize) -> bool {
    unsafe { IsWindow(Some(hwnd(h))).as_bool() }
}

pub fn is_visible(h: isize) -> bool {
    unsafe { IsWindowVisible(hwnd(h)).as_bool() }
}

pub fn rect(h: isize) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd(h), &mut r).ok()? };
    Some(r)
}

/// Client-area size in pixels.
pub fn client_size(h: isize) -> Option<(i32, i32)> {
    let mut r = RECT::default();
    unsafe { GetClientRect(hwnd(h), &mut r).ok()? };
    Some((r.right - r.left, r.bottom - r.top))
}

pub fn style(h: isize) -> u32 {
    unsafe { GetWindowLongPtrW(hwnd(h), GWL_STYLE) as u32 }
}

pub fn ex_style(h: isize) -> u32 {
    unsafe { GetWindowLongPtrW(hwnd(h), GWL_EXSTYLE) as u32 }
}

pub fn is_topmost(h: isize) -> bool {
    ex_style(h) & WS_EX_TOPMOST.0 != 0
}

pub fn pid(h: isize) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd(h), Some(&mut pid)) };
    pid
}

pub fn title(h: isize) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd(h));
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd(h), &mut buf);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}

pub fn class_name(h: isize) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd(h), &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn dpi(h: isize) -> u32 {
    let d = unsafe { GetDpiForWindow(hwnd(h)) };
    if d == 0 { 96 } else { d }
}

/// "Fullscreen" = covers its whole monitor and has no caption.
pub fn is_fullscreen(h: isize) -> bool {
    let (Some(r), Some(m)) = (rect(h), monitor::from_window(h)) else { return false };
    let covers = r.left <= m.rect.left && r.top <= m.rect.top && r.right >= m.rect.right && r.bottom >= m.rect.bottom;
    covers && (style(h) & WS_CAPTION_BITS) != WS_CAPTION_BITS
}

pub fn set_style(h: isize, new_style: u32) -> Result<(), WinErr> {
    unsafe {
        // SetWindowLongPtr returns 0 both on failure and when the old value was 0,
        // so clear the last-error first and check it afterwards.
        SetLastError(WIN32_ERROR(0));
        let prev = SetWindowLongPtrW(hwnd(h), GWL_STYLE, new_style as isize);
        if prev == 0 {
            let code = GetLastError();
            if code == ERROR_ACCESS_DENIED {
                return Err(WinErr::AccessDenied);
            } else if code.0 != 0 {
                return Err(WinErr::Other(format!("SetWindowLongPtr failed (error {})", code.0)));
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ZOrder {
    Topmost,
    NotTopmost,
    Keep,
}

pub fn set_pos(h: isize, r: &RECT, z: ZOrder, frame_changed: bool) -> Result<(), WinErr> {
    let after: Option<HWND> = match z {
        ZOrder::Topmost => Some(HWND_TOPMOST),
        ZOrder::NotTopmost => Some(HWND_NOTOPMOST),
        ZOrder::Keep => None,
    };
    let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    if z == ZOrder::Keep {
        flags |= SWP_NOZORDER;
    }
    if frame_changed {
        flags |= SWP_FRAMECHANGED;
    }
    unsafe {
        SetWindowPos(hwnd(h), after, r.left, r.top, r.right - r.left, r.bottom - r.top, flags).map_err(WinErr::from)
    }
}

/// Outer window size needed for a given client size under `style`.
pub fn outer_size_for_client(cw: i32, ch: i32, style: u32, ex: u32, dpi: u32) -> (i32, i32) {
    let mut r = RECT { left: 0, top: 0, right: cw, bottom: ch };
    unsafe {
        if AdjustWindowRectExForDpi(&mut r, WINDOW_STYLE(style), false, WINDOW_EX_STYLE(ex), dpi).is_err() {
            return (cw, ch);
        }
    }
    (r.right - r.left, r.bottom - r.top)
}

/// Everything needed to put a window back exactly as we found it.
#[derive(Clone, Copy, Debug)]
pub struct SavedWindow {
    pub hwnd: isize,
    pub rect: RECT,
    pub style: u32,
    pub topmost: bool,
    pub maximized: bool,
}

impl SavedWindow {
    pub fn capture(h: isize) -> Option<Self> {
        Some(Self {
            hwnd: h,
            rect: rect(h)?,
            style: style(h),
            topmost: is_topmost(h),
            maximized: unsafe { IsZoomed(hwnd(h)).as_bool() },
        })
    }

    /// Restore style, z-order and bounds. Best effort: every step is attempted.
    pub fn restore(&self) -> Result<(), WinErr> {
        if !is_window(self.hwnd) {
            return Ok(());
        }
        let mut result = Ok(());
        if style(self.hwnd) != self.style {
            if let Err(e) = set_style(self.hwnd, self.style) {
                result = Err(e);
            }
        }
        let z = if self.topmost { ZOrder::Topmost } else { ZOrder::NotTopmost };
        if let Err(e) = set_pos(self.hwnd, &self.rect, z, true) {
            result = Err(e);
        }
        if self.maximized {
            unsafe {
                let _ = ShowWindow(hwnd(self.hwnd), SW_MAXIMIZE);
            }
        }
        result
    }
}

/// Description used by the "Pick window" list and the debug log.
#[derive(Clone, Debug)]
pub struct WinInfo {
    pub pid: u32,
    pub exe: String,
    pub title: String,
    pub class: String,
    pub rect: RECT,
}

unsafe extern "system" fn enum_proc(h: HWND, lparam: LPARAM) -> BOOL {
    let v = &mut *(lparam.0 as *mut Vec<isize>);
    v.push(h.0 as isize);
    BOOL(1)
}

/// All top-level windows (EnumWindows already skips child windows).
pub fn top_level() -> Vec<isize> {
    let mut v: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

pub fn info(h: isize) -> WinInfo {
    let p = pid(h);
    WinInfo {
        pid: p,
        exe: super::process::exe_name(p).unwrap_or_default(),
        title: title(h),
        class: class_name(h),
        rect: rect(h).unwrap_or_default(),
    }
}

/// Human-readable style flags for the debug log.
pub fn describe_style(s: u32) -> String {
    let flags = [
        (0x8000_0000u32, "POPUP"), (0x4000_0000, "CHILD"), (0x1000_0000, "VISIBLE"),
        (0x0100_0000, "MAXIMIZE"), (0x0200_0000, "CLIPCHILDREN"), (WS_CAPTION_BITS, "CAPTION"),
        (0x0004_0000, "THICKFRAME"), (0x0008_0000, "SYSMENU"), (0x0002_0000, "MINIMIZEBOX"),
        (0x0001_0000, "MAXIMIZEBOX"),
    ];
    let names: Vec<&str> = flags.iter().filter(|(b, _)| s & b == *b).map(|(_, n)| *n).collect();
    format!("{s:#010x} [{}]", names.join("|"))
}
