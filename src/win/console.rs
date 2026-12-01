//! Optional debug console (we are a GUI-subsystem EXE, so none exists by default).

use windows::core::BOOL;
use windows::Win32::System::Console::{
    AllocConsole, FreeConsole, SetConsoleCtrlHandler, SetConsoleOutputCP,
};

/// Ctrl+C / closing the console window must still restore the GFN window.
unsafe extern "system" fn ctrl_handler(_ctrl_type: u32) -> BOOL {
    crate::core::emergency_restore("console control event");
    BOOL(0) // continue with the default handler (terminate)
}

pub fn alloc() -> bool {
    unsafe {
        if AllocConsole().is_err() {
            return false;
        }
        let _ = SetConsoleOutputCP(65001); // UTF-8 so window titles print correctly
        let _ = SetConsoleCtrlHandler(Some(ctrl_handler), true);
        true
    }
}

pub fn free() {
    unsafe {
        let _ = SetConsoleCtrlHandler(Some(ctrl_handler), false);
        let _ = FreeConsole();
    }
}
