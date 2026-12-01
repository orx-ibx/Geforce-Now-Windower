// No console window in release builds; use --console or `debug.console = true` for one.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod config;
mod core;
mod hotkey;
mod icon_gen;
mod log;
mod shared;
mod single_instance;
mod tray;
mod ui;
mod win;

use shared::{Cmd, Shared};
use std::sync::atomic::{AtomicBool, AtomicIsize};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, OnceLock};

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // First priority: never leave the user's GFN window in a modified state.
        core::emergency_restore("panic");
        glog!("PANIC: {info}");
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::write(exe.with_file_name("crash.log"), format!("{info}\n"));
        }
        previous(info);
    }));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a.eq_ignore_ascii_case(f));

    win::init_dpi_awareness();
    install_panic_hook();

    // Single instance: a second launch just asks the first one to show itself.
    let guard = match single_instance::acquire(flag("--restarted")) {
        single_instance::Acquire::First(g) => g,
        single_instance::Acquire::AlreadyRunning => {
            single_instance::signal_running_instance();
            return;
        }
    };

    let (path, location_note) = config::resolve_path();
    let store = config::ConfigStore::load(path, location_note);
    let cfg = store.get();

    if flag("--console") || cfg.debug.console {
        log::set_console(true);
        if flag("--console") && !cfg.debug.console {
            // Keep the checkbox in sync with reality for this session only.
            let mut c = cfg.clone();
            c.debug.console = true;
            store.set(c);
        }
    }
    if cfg.debug.file_log {
        log::set_file(Some(store.path.with_file_name("gfn-windower.log")));
    }
    glog!("GFN Windower {} starting; settings: {}", env!("CARGO_PKG_VERSION"), store.path.display());
    if let Some(e) = store.error() {
        glog!("{e}");
    }

    let (tx, rx) = channel::<Cmd>();
    let shared = Arc::new(Shared {
        store,
        status: Mutex::new(shared::Status::default()),
        tx,
        ctx: OnceLock::new(),
        gui_hwnd: AtomicIsize::new(0),
        minimize_to_tray: AtomicBool::new(cfg.app.minimize_to_tray),
        tray_ok: AtomicBool::new(false),
        quitting: AtomicBool::new(false),
        elevated: win::is_elevated(),
    });
    shared::set_global(shared.clone());
    autostart::sync(cfg.app.start_with_windows);

    if let Err(e) = core::spawn(shared.clone(), rx) {
        glog!("cannot start engine thread: {e}");
    }

    // A second launch wakes this listener, which shows our window.
    guard.spawn_listener(|| {
        if let Some(s) = shared::global() {
            let h = s.gui_hwnd.load(std::sync::atomic::Ordering::Relaxed);
            if h != 0 {
                // Win32 show/hide is thread-safe enough for this; egui is woken inside `show`.
                win::gui::show(h);
            }
        }
    });

    let start_hidden = (cfg.app.start_minimized || flag("--minimized")) && !flag("--show");
    if let Err(e) = app::run(shared.clone(), start_hidden) {
        glog!("GUI error: {e}");
    }
    // The window was closed for real: restore GFN and leave.
    app::quit(&shared);
}
