//! Tiny logger: in-memory ring buffer (shown in the GUI), optional console
//! window (via `CONOUT$`, so it works even though we are a GUI-subsystem EXE)
//! and optional log file. Everything is off the hot path and never panics.

use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const RING: usize = 300;

struct State {
    ring: VecDeque<String>,
    console: Option<File>,
    file: Option<File>,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State { ring: VecDeque::new(), console: None, file: None }))
}

pub fn write(msg: &str) {
    let t = START.get_or_init(Instant::now).elapsed().as_secs_f32();
    let line = format!("[{t:8.2}s] {msg}");
    // `try_lock`: a panic hook may log while this lock is held; never deadlock.
    if let Ok(mut s) = state().try_lock() {
        if s.ring.len() >= RING {
            s.ring.pop_front();
        }
        s.ring.push_back(line.clone());
        if let Some(c) = s.console.as_mut() {
            let _ = writeln!(c, "{line}");
        }
        if let Some(f) = s.file.as_mut() {
            let _ = writeln!(f, "{line}");
        }
    } else {
        return;
    }
    // Let the GUI (if visible on the Log page) show the new line.
    if let Some(sh) = crate::shared::global() {
        sh.wake();
    }
}

#[macro_export]
macro_rules! glog {
    ($($arg:tt)*) => { $crate::log::write(&format!($($arg)*)) };
}

pub fn snapshot() -> Vec<String> {
    state().lock().map(|s| s.ring.iter().cloned().collect()).unwrap_or_default()
}

pub fn clear() {
    if let Ok(mut s) = state().lock() {
        s.ring.clear();
    }
}

/// Show or hide the debug console window.
pub fn set_console(on: bool) {
    let Ok(mut s) = state().lock() else { return };
    if on && s.console.is_none() {
        if crate::win::console::alloc() {
            s.console = std::fs::OpenOptions::new().write(true).open("CONOUT$").ok();
            let backlog: Vec<String> = s.ring.iter().cloned().collect();
            if let Some(c) = s.console.as_mut() {
                for l in &backlog {
                    let _ = writeln!(c, "{l}");
                }
            }
        }
    } else if !on && s.console.is_some() {
        s.console = None;
        crate::win::console::free();
    }
}

pub fn set_file(path: Option<PathBuf>) {
    let Ok(mut s) = state().lock() else { return };
    s.file = path.and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok());
}
