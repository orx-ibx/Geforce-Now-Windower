//! State and messages shared between the GUI thread, the core thread, the
//! hook thread and the tray handlers.

use crate::config::ConfigStore;
use crate::win::window::WinInfo;
use std::sync::atomic::{AtomicBool, AtomicIsize};
use std::sync::mpsc::{Sender, SyncSender};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinEventKind {
    Created,
    Shown,
    Foreground,
    Moved,
    Destroyed,
}

#[derive(Clone, Copy, Debug)]
pub struct WinEvent {
    pub kind: WinEventKind,
    pub hwnd: isize,
}

/// Everything the core thread reacts to. The core blocks on this channel, so
/// when nothing happens it uses no CPU at all.
pub enum Cmd {
    Toggle,
    SetAuto(bool),
    /// Config changed in memory (GUI edit or file reload).
    ConfigChanged,
    /// The watcher saw activity in the settings folder.
    FileChanged,
    Window(WinEvent),
    HotkeyPressed,
    CaptureGeometry,
    ListWindows,
    DumpTarget,
    /// Temporarily unregister the hotkey while the GUI records a new one.
    HotkeySuspend(bool),
    Rescan,
    /// Restore everything, acknowledge, and stop.
    Shutdown(SyncSender<()>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetState {
    NotRunning,
    Fullscreen,
    Windowed,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub target: TargetState,
    /// True while we are holding the target window in our windowed state.
    pub managed: bool,
    pub hotkey_error: Option<String>,
    pub access_denied: bool,
    /// Feedback-loop back-off warning.
    pub warning: Option<String>,
    /// Short-lived message ("Captured 1920x1080 ...").
    pub notice: Option<(String, Instant)>,
    pub windows: Vec<WinInfo>,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            target: TargetState::NotRunning,
            managed: false,
            hotkey_error: None,
            access_denied: false,
            warning: None,
            notice: None,
            windows: Vec::new(),
        }
    }
}

pub struct Shared {
    pub store: ConfigStore,
    pub status: Mutex<Status>,
    pub tx: Sender<Cmd>,
    pub ctx: OnceLock<eframe::egui::Context>,
    pub gui_hwnd: AtomicIsize,
    /// Mirrors `app.minimize_to_tray` for the window subclass (no lock needed there).
    pub minimize_to_tray: AtomicBool,
    pub tray_ok: AtomicBool,
    pub quitting: AtomicBool,
    pub elevated: bool,
}

impl Shared {
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    /// Ask the GUI to run `logic`/`ui` once (works even while hidden).
    pub fn wake(&self) {
        if let Some(c) = self.ctx.get() {
            c.request_repaint();
        }
    }

    pub fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn update_status(&self, f: impl FnOnce(&mut Status)) {
        if let Ok(mut s) = self.status.lock() {
            f(&mut s);
        }
        self.wake();
    }

    pub fn notice(&self, msg: impl Into<String>) {
        let m = msg.into();
        crate::glog!("{m}");
        self.update_status(|s| s.notice = Some((m, Instant::now())));
    }
}

static GLOBAL: OnceLock<std::sync::Arc<Shared>> = OnceLock::new();

/// Tray/menu callbacks are plain `Fn` closures without captures; they reach the
/// shared state through this global.
pub fn set_global(s: std::sync::Arc<Shared>) {
    let _ = GLOBAL.set(s);
}

pub fn global() -> Option<&'static std::sync::Arc<Shared>> {
    GLOBAL.get()
}
