//! Single instance via a named mutex; a second launch signals the first one
//! (named event) which then shows its window.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow};

const MUTEX_NAME: PCWSTR = w!("Local\\GFNWindower_SingleInstance");
const EVENT_NAME: PCWSTR = w!("Local\\GFNWindower_ShowWindow");

pub struct Guard {
    _mutex: HANDLE,
    event: HANDLE,
}

// Raw kernel handles are plain integers; safe to move to the listener thread.
struct SendHandle(HANDLE);
unsafe impl Send for SendHandle {}

pub enum Acquire {
    First(Guard),
    AlreadyRunning,
}

/// `wait_for_previous`: used after "Restart as administrator", where the old
/// process is still shutting down and releasing the mutex.
pub fn acquire(wait_for_previous: bool) -> Acquire {
    let tries = if wait_for_previous { 50 } else { 1 };
    for i in 0..tries {
        if let Some(g) = try_acquire() {
            return Acquire::First(g);
        }
        if i + 1 < tries {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    Acquire::AlreadyRunning
}

fn try_acquire() -> Option<Guard> {
    unsafe {
        let m = match CreateMutexW(None, false, MUTEX_NAME) {
            Ok(h) => h,
            // An elevated first instance owns the mutex: we get ACCESS_DENIED. Same meaning.
            Err(_) => return None,
        };
        if GetLastError() == ERROR_ALREADY_EXISTS || GetLastError() == ERROR_ACCESS_DENIED {
            let _ = CloseHandle(m);
            return None;
        }
        // Event others may signal. The explicit DACL (Everyone: SYNCHRONIZE | MODIFY_STATE)
        // lets a normal-integrity second launch signal an elevated first instance.
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let ok = ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:(A;;0x100002;;;WD)"), SDDL_REVISION_1, &mut sd, None).is_ok();
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: if ok { sd.0 } else { std::ptr::null_mut() },
            bInheritHandle: false.into(),
        };
        let ev = CreateEventW(Some(&sa), false, false, EVENT_NAME).ok()?; // auto-reset
        Some(Guard { _mutex: m, event: ev })
    }
}

impl Guard {
    /// Calls `on_signal` every time another launch asks us to show the window.
    /// The thread sleeps in `WaitForSingleObject(INFINITE)`: zero CPU.
    pub fn spawn_listener(&self, on_signal: impl Fn() + Send + 'static) {
        let ev = SendHandle(self.event);
        let _ = std::thread::Builder::new().name("gfnw-single".into()).spawn(move || {
            let ev = ev;
            loop {
                let r = unsafe { WaitForSingleObject(ev.0, INFINITE) };
                if r != WAIT_OBJECT_0 {
                    break;
                }
                on_signal();
            }
        });
    }
}

/// Called by the second instance: wake the first one, then the caller exits.
pub fn signal_running_instance() {
    unsafe {
        // Lets the first instance take the foreground even though we, not it, got the user's click.
        let _ = AllowSetForegroundWindow(u32::MAX /* ASFW_ANY */);
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, EVENT_NAME) {
            let _ = SetEvent(ev);
            let _ = CloseHandle(ev);
        }
    }
}
