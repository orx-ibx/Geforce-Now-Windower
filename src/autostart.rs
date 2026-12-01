//! "Start with Windows" via HKCU\Software\Microsoft\Windows\CurrentVersion\Run.

use windows::core::{w, HSTRING};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};

const VALUE: windows::core::PCWSTR = w!("GFNWindower");
const RUN_KEY: windows::core::PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

fn command_line() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(format!("\"{}\"", exe.display()))
}

/// Value currently stored in the Run key, if any.
fn current() -> Option<String> {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_QUERY_VALUE, &mut key) != ERROR_SUCCESS {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut bytes = (buf.len() * 2) as u32;
        let r = RegQueryValueExW(key, VALUE, None, None, Some(buf.as_mut_ptr() as *mut u8), Some(&mut bytes));
        let _ = RegCloseKey(key);
        if r != ERROR_SUCCESS {
            return None;
        }
        let n = (bytes as usize / 2).min(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').to_string())
    }
}

pub fn set(enabled: bool) -> Result<(), String> {
    unsafe {
        let mut key = HKEY::default();
        let r = RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut key);
        if r != ERROR_SUCCESS {
            return Err(format!("cannot open Run key (error {})", r.0));
        }
        let result = if enabled {
            let cmd = HSTRING::from(command_line()?);
            let bytes = std::slice::from_raw_parts(cmd.as_ptr() as *const u8, (cmd.len() + 1) * 2);
            let r = RegSetValueExW(key, VALUE, None, REG_SZ, Some(bytes));
            if r == ERROR_SUCCESS { Ok(()) } else { Err(format!("cannot write Run value (error {})", r.0)) }
        } else {
            let r = RegDeleteValueW(key, VALUE);
            // Deleting a value that does not exist is fine.
            if r == ERROR_SUCCESS || r.0 == 2 { Ok(()) } else { Err(format!("cannot delete Run value (error {})", r.0)) }
        };
        let _ = RegCloseKey(key);
        result
    }
}

/// Make the registry match the setting, and refresh the path if the EXE moved.
pub fn sync(want: bool) {
    let r = match (want, current()) {
        (true, Some(cur)) if command_line().map(|c| c == cur).unwrap_or(true) => Ok(()),
        (true, _) => set(true),
        (false, Some(_)) => set(false),
        (false, None) => Ok(()),
    };
    if let Err(e) = r {
        crate::glog!("autostart: {e}");
    }
}
