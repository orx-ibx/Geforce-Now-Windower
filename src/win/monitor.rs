//! Monitor queries (physical pixels; the process is Per-Monitor-V2 aware).

use super::hwnd;
use windows::core::BOOL;
use windows::Win32::Foundation::{LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, MonitorFromWindow, HDC,
    HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};

#[derive(Clone, Copy, Debug)]
pub struct MonInfo {
    pub rect: RECT,
    pub work: RECT,
}

fn info(h: HMONITOR) -> Option<MonInfo> {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        if GetMonitorInfoW(h, &mut mi).as_bool() {
            Some(MonInfo { rect: mi.rcMonitor, work: mi.rcWork })
        } else {
            None
        }
    }
}

pub fn from_window(h: isize) -> Option<MonInfo> {
    info(unsafe { MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST) })
}

pub fn from_rect(r: &RECT) -> Option<MonInfo> {
    info(unsafe { MonitorFromRect(r, MONITOR_DEFAULTTONEAREST) })
}

pub fn primary() -> Option<MonInfo> {
    info(unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) })
}

unsafe extern "system" fn enum_proc(h: HMONITOR, _dc: HDC, _r: *mut RECT, lparam: LPARAM) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<MonInfo>);
    if let Some(i) = info(h) {
        list.push(i);
    }
    BOOL(1)
}

/// All monitors ordered left-to-right, then top-to-bottom (stable "index" meaning).
pub fn list() -> Vec<MonInfo> {
    let mut v: Vec<MonInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(enum_proc), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by_key(|m| (m.rect.left, m.rect.top));
    v
}
