//! The engine: owns the managed window state and reacts to commands, window
//! events and timers. It runs on its own thread, independent from the GUI, and
//! blocks on a channel (with a timeout only while a timer is pending), so it
//! uses no CPU when idle.

pub mod geometry;

use crate::config::{Config, Mode, Preset, FILE_NAME};
use crate::shared::{Cmd, Shared, TargetState, WinEvent, WinEventKind};
use crate::win::hooks::{self, InputThread};
use crate::win::window::{self, SavedWindow, WinErr};
use crate::win::{self, monitor, process};
use crate::{autostart, glog, hotkey::HotkeyDef};
use notify::{RecursiveMode, Watcher};
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Our own SetWindowPos produces WM_WINDOWPOSCHANGED-driven location events a
/// moment later; events inside this window are treated as echoes of our own work.
const SETTLE: Duration = Duration::from_millis(350);
const REAPPLY_DEBOUNCE: Duration = Duration::from_millis(30);
const SAVE_DEBOUNCE: Duration = Duration::from_millis(400);
const RELOAD_DEBOUNCE: Duration = Duration::from_millis(250);

/// Windows we currently hold in a modified state. Mirrored here so the panic
/// hook / console handler can restore them without touching the engine.
static EMERGENCY: Mutex<Vec<SavedWindow>> = Mutex::new(Vec::new());

/// Best-effort restore from any thread (panic hook, Ctrl+C, ...). Never blocks.
pub fn emergency_restore(reason: &str) {
    if let Ok(list) = EMERGENCY.try_lock() {
        for s in list.iter() {
            let r = s.restore();
            glog!("emergency restore ({reason}): hwnd {:#x} -> {:?}", s.hwnd, r.is_ok());
        }
    }
}

struct Managed {
    saved: SavedWindow,
    /// Rectangle we asked for / the one Windows actually accepted.
    desired: windows::Win32::Foundation::RECT,
    accepted: windows::Win32::Foundation::RECT,
    /// Moveable mode: where the user last left the window (outer rect, client size).
    /// Used to put it back exactly there if GFN snaps back to fullscreen.
    user: Option<(windows::Win32::Foundation::RECT, (i32, i32))>,
}

struct Engine {
    shared: Arc<Shared>,
    input: Option<InputThread>,
    _watcher: Option<notify::RecommendedWatcher>,
    applied: Config,
    target: Option<isize>,
    managed: Option<Managed>,
    last_fs: bool,
    settle_until: Instant,
    fights: VecDeque<Instant>,
    backoff_until: Option<Instant>,
    hotkey_suspended: bool,
    auto_deadline: Option<Instant>,
    reapply_deadline: Option<Instant>,
    verify_deadline: Option<Instant>,
    save_deadline: Option<Instant>,
    reload_deadline: Option<Instant>,
}

pub fn spawn(shared: Arc<Shared>, rx: Receiver<Cmd>) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().name("gfnw-core".into()).spawn(move || {
        let mut e = Engine::new(shared);
        e.run(rx);
    })
}

impl Engine {
    fn new(shared: Arc<Shared>) -> Self {
        let cfg = shared.store.get();
        let input = match InputThread::start(shared.tx.clone(), &cfg.target.process) {
            Ok(i) => Some(i),
            Err(e) => {
                shared.update_status(|s| s.hotkey_error = Some(format!("event hooks unavailable: {e}")));
                glog!("input thread failed: {e}");
                None
            }
        };
        let watcher = Self::start_watcher(&shared);
        let mut e = Engine {
            shared,
            input,
            _watcher: watcher,
            applied: cfg,
            target: None,
            managed: None,
            last_fs: false,
            settle_until: Instant::now(),
            fights: VecDeque::new(),
            backoff_until: None,
            hotkey_suspended: false,
            auto_deadline: None,
            reapply_deadline: None,
            verify_deadline: None,
            save_deadline: None,
            reload_deadline: None,
        };
        e.update_location_interest();
        e.register_hotkey();
        e.refresh_target();
        e.last_fs = e.target.is_some_and(window::is_fullscreen);
        e.publish();
        glog!("engine started; target={:?}", e.target.map(|h| format!("{h:#x}")));
        e
    }

    fn start_watcher(shared: &Arc<Shared>) -> Option<notify::RecommendedWatcher> {
        let tx = shared.tx.clone();
        let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                if ev.paths.iter().any(|p| p.file_name().is_some_and(|n| n == FILE_NAME)) {
                    let _ = tx.send(Cmd::FileChanged);
                }
            }
        })
        .map_err(|e| glog!("file watcher unavailable: {e}"))
        .ok()?;
        // Watch the folder, not the file: atomic saves replace the file (rename),
        // which would drop a watch placed on the old file.
        let dir = shared.store.path.parent()?.to_path_buf();
        w.watch(&dir, RecursiveMode::NonRecursive).map_err(|e| glog!("cannot watch {}: {e}", dir.display())).ok()?;
        Some(w)
    }

    fn run(&mut self, rx: Receiver<Cmd>) {
        loop {
            let cmd = match self.next_deadline() {
                Some(t) => match rx.recv_timeout(t.saturating_duration_since(Instant::now())) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                },
                // Nothing scheduled: sleep until something happens.
                None => match rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => break,
                },
            };
            // A panic must not kill the engine; the panic hook has already restored windows.
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                if let Some(c) = cmd {
                    if self.handle(c) {
                        return true;
                    }
                }
                self.run_timers();
                false
            }));
            match outcome {
                Ok(true) => break,
                Ok(false) => {}
                Err(_) => self.recover(),
            }
        }
        self.restore("engine stopping");
    }

    fn recover(&mut self) {
        glog!("recovering from an internal error");
        self.managed = None;
        self.sync_emergency();
        self.auto_deadline = None;
        self.reapply_deadline = None;
        self.verify_deadline = None;
        self.update_location_interest();
        self.publish();
    }

    fn next_deadline(&self) -> Option<Instant> {
        [self.auto_deadline, self.reapply_deadline, self.verify_deadline, self.save_deadline, self.reload_deadline, self.backoff_until]
            .into_iter()
            .flatten()
            .min()
    }

    /// Returns true when the engine should stop.
    fn handle(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Toggle | Cmd::HotkeyPressed => {
                if self.managed.is_some() { self.restore("toggle") } else { self.make_windowed("toggle") }
            }
            Cmd::SetAuto(on) => {
                let mut c = self.shared.store.get();
                c.auto.enabled = on;
                self.shared.store.set(c);
                self.on_config_changed(true);
            }
            Cmd::ConfigChanged => self.on_config_changed(true),
            Cmd::FileChanged => {
                self.reload_deadline.get_or_insert(Instant::now() + RELOAD_DEBOUNCE);
            }
            Cmd::Window(ev) => self.on_window_event(ev),
            Cmd::CaptureGeometry => self.capture_geometry(),
            Cmd::ListWindows => self.list_windows(),
            Cmd::DumpTarget => self.dump_target(),
            Cmd::HotkeySuspend(s) => {
                self.hotkey_suspended = s;
                self.register_hotkey();
            }
            Cmd::Rescan => {
                self.refresh_target();
                self.publish();
            }
            Cmd::Shutdown(ack) => {
                self.restore("shutdown");
                let _ = ack.send(());
                return true;
            }
        }
        false
    }

    fn run_timers(&mut self) {
        let now = Instant::now();
        let due = |d: &mut Option<Instant>| match *d {
            Some(t) if t <= now => {
                *d = None;
                true
            }
            _ => false,
        };
        if due(&mut self.reload_deadline) {
            self.reload_settings();
        }
        if due(&mut self.save_deadline) {
            if let Err(e) = self.shared.store.save() {
                glog!("could not save settings: {e}");
                self.shared.notice(format!("Could not save settings: {e}"));
            }
        }
        if due(&mut self.auto_deadline) {
            self.fire_auto();
        }
        if due(&mut self.reapply_deadline) {
            self.reapply_after_change();
        }
        if due(&mut self.verify_deadline) {
            self.verify();
        }
        if self.backoff_until.is_some_and(|t| t <= now) {
            self.backoff_until = None;
            self.fights.clear();
            self.shared.update_status(|s| s.warning = None);
            self.verify();
        }
    }

    // ------------------------------------------------------------ targeting

    fn matches_filters(&self, h: isize, cfg: &Config, exe_ok: bool) -> bool {
        if !exe_ok || !window::is_visible(h) || window::ex_style(h) & 0x80 != 0 {
            return false; // hidden, or WS_EX_TOOLWINDOW
        }
        let t = &cfg.target;
        if !t.title_contains.is_empty() && !window::title(h).to_lowercase().contains(&t.title_contains.to_lowercase()) {
            return false;
        }
        if !t.class_name.is_empty() && !window::class_name(h).eq_ignore_ascii_case(&t.class_name) {
            return false;
        }
        window::rect(h).is_some_and(|r| r.right > r.left && r.bottom > r.top)
    }

    /// Scan top-level windows and pick the best match (largest). Returns true if the target changed.
    fn refresh_target(&mut self) -> bool {
        let cfg = self.shared.store.get();
        let mut best: Option<(i64, isize)> = None;
        let mut pid_cache = std::collections::HashMap::new();
        for h in window::top_level() {
            let pid = window::pid(h);
            let exe_ok = *pid_cache
                .entry(pid)
                .or_insert_with(|| process::exe_name(pid).is_some_and(|e| process::name_matches(&e, &cfg.target.process)));
            if !self.matches_filters(h, &cfg, exe_ok) {
                continue;
            }
            let area = window::rect(h).map(|r| (r.right - r.left) as i64 * (r.bottom - r.top) as i64).unwrap_or(0);
            if best.is_none_or(|(a, _)| area > a) {
                best = Some((area, h));
            }
        }
        let new = best.map(|(_, h)| h);
        // Keep what we manage: never silently switch away from a window we modified.
        let new = match (&self.managed, new) {
            (Some(m), _) if window::is_window(m.saved.hwnd) => Some(m.saved.hwnd),
            (_, n) => n,
        };
        if new != self.target {
            glog!("target window: {:?} -> {:?}", self.target.map(|h| format!("{h:#x}")), new.map(|h| format!("{h:#x}")));
            self.target = new;
            hooks::set_target(new.unwrap_or(0));
            return true;
        }
        false
    }

    fn ensure_target(&mut self) -> Option<isize> {
        if let Some(h) = self.target {
            if window::is_window(h) {
                return Some(h);
            }
            self.target_lost();
        }
        self.refresh_target();
        self.target
    }

    fn target_lost(&mut self) {
        glog!("target window gone");
        self.managed = None;
        self.sync_emergency();
        self.target = None;
        hooks::set_target(0);
        self.last_fs = false;
        self.auto_deadline = None;
        self.reapply_deadline = None;
        self.verify_deadline = None;
        self.update_location_interest();
        self.publish();
    }

    // ------------------------------------------------------------ events

    fn on_window_event(&mut self, ev: WinEvent) {
        match ev.kind {
            WinEventKind::Destroyed => {
                if self.target == Some(ev.hwnd) {
                    self.target_lost();
                    // GFN may have another matching window (or restart soon).
                    self.refresh_target();
                    self.publish();
                }
            }
            WinEventKind::Created | WinEventKind::Shown | WinEventKind::Foreground => {
                let changed = self.refresh_target();
                if changed {
                    // A newly appeared window counts as "not fullscreen before",
                    // so a window that appears already fullscreen is a transition.
                    self.last_fs = false;
                    self.update_location_interest();
                }
                self.observe();
            }
            WinEventKind::Moved => {
                if self.target == Some(ev.hwnd) && Instant::now() >= self.settle_until {
                    self.on_target_moved();
                }
            }
        }
    }

    /// Re-evaluate fullscreen state; schedule auto-windowing on the transition into fullscreen.
    fn observe(&mut self) {
        let Some(h) = self.target else { return self.publish() };
        let fs = window::is_fullscreen(h);
        if self.managed.is_none() {
            let auto = self.shared.store.get().auto;
            if fs && !self.last_fs && auto.enabled && Instant::now() >= self.settle_until {
                self.auto_deadline = Some(Instant::now() + Duration::from_millis(auto.delay_ms as u64));
                glog!("fullscreen detected; auto-windowing in {} ms", auto.delay_ms);
            } else if !fs {
                self.auto_deadline = None;
            }
        }
        self.last_fs = fs;
        self.publish();
    }

    fn on_target_moved(&mut self) {
        let Some(h) = self.target else { return };
        if self.managed.is_none() {
            return self.observe();
        }
        if self.backoff_until.is_some() {
            return;
        }
        if self.undone(h) {
            // Fixed: GFN moved/resized it. Moveable: GFN restored its fullscreen
            // style/bounds (it does this when a title-bar drag ends).
            self.reapply_deadline.get_or_insert(Instant::now() + REAPPLY_DEBOUNCE);
        } else if self.shared.store.get().window.mode == Mode::Moveable {
            // The user is dragging/resizing: remember where the window is now.
            if let (Some(r), Some(c)) = (window::rect(h), window::client_size(h)) {
                // Never record a monitor-sized rectangle: that is GFN mid-way through
                // snapping back, not a position the user chose.
                let covers = monitor::from_window(h)
                    .is_some_and(|m| r.left <= m.rect.left && r.top <= m.rect.top && r.right >= m.rect.right && r.bottom >= m.rect.bottom);
                if !covers {
                    if let Some(m) = self.managed.as_mut() {
                        m.user = Some((r, c));
                    }
                }
            }
        }
    }

    /// Has GFN undone our windowed state?
    fn undone(&self, h: isize) -> bool {
        match self.shared.store.get().window.mode {
            Mode::Fixed => !self.rect_ok(h),
            Mode::Moveable => {
                window::is_fullscreen(h) || window::style(h) & window::WS_CAPTION_BITS != window::WS_CAPTION_BITS
            }
        }
    }

    fn rect_ok(&self, h: isize) -> bool {
        match (&self.managed, window::rect(h)) {
            (Some(m), Some(cur)) => cur == m.desired || cur == m.accepted,
            _ => true,
        }
    }

    fn reapply_after_change(&mut self) {
        let Some(h) = self.target else { return };
        if self.managed.is_none() || !self.undone(h) {
            return;
        }
        if self.register_fight() {
            return;
        }
        glog!("window changed behind our back; re-applying");
        self.apply_managed();
    }

    /// Called at the end of the settle window: catches changes that raced our own SetWindowPos.
    fn verify(&mut self) {
        let Some(h) = self.target else { return };
        if self.managed.is_some() && self.backoff_until.is_none() && self.undone(h) {
            if self.register_fight() {
                return;
            }
            glog!("verify: window differs from plan; re-applying");
            self.apply_managed();
        }
    }

    /// Records one "GFN undid us" event. Returns true when we entered back-off.
    fn register_fight(&mut self) -> bool {
        let a = self.shared.store.get().auto;
        let now = Instant::now();
        self.fights.push_back(now);
        while self.fights.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(a.fight_window_secs as u64)) {
            self.fights.pop_front();
        }
        if self.fights.len() as u32 >= a.fight_max {
            self.fights.clear();
            self.backoff_until = Some(now + Duration::from_secs(a.fight_backoff_secs as u64));
            self.reapply_deadline = None;
            let msg = format!(
                "GFN keeps changing the window ({} times in {} s). Pausing enforcement for {} s. Try Moveable mode or a different size.",
                a.fight_max, a.fight_window_secs, a.fight_backoff_secs
            );
            glog!("{msg}");
            self.shared.update_status(|s| s.warning = Some(msg));
            return true;
        }
        false
    }

    fn fire_auto(&mut self) {
        let cfg = self.shared.store.get();
        if !cfg.auto.enabled || self.managed.is_some() {
            return;
        }
        let Some(h) = self.target else { return };
        if window::is_window(h) && window::is_fullscreen(h) {
            self.make_windowed("auto");
        }
    }

    // ------------------------------------------------------------ windowing

    fn make_windowed(&mut self, source: &str) {
        let Some(h) = self.ensure_target() else {
            self.shared.notice("GeForce NOW window not found");
            self.publish();
            return;
        };
        if self.managed.as_ref().is_some_and(|m| m.saved.hwnd == h) {
            return self.apply_managed();
        }
        let Some(saved) = SavedWindow::capture(h) else {
            self.shared.notice("Could not read the target window");
            return;
        };
        glog!("make windowed ({source}); original rect {:?}, style {}", saved.rect_tuple(), window::describe_style(saved.style));
        if saved.maximized {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(win::hwnd(h), windows::Win32::UI::WindowsAndMessaging::SW_RESTORE);
            }
        }
        self.fights.clear();
        self.backoff_until = None;
        self.shared.update_status(|s| s.warning = None);
        self.managed = Some(Managed { saved, desired: saved.rect, accepted: saved.rect, user: None });
        self.sync_emergency();
        self.update_location_interest();
        self.apply_managed();
        self.auto_deadline = None;
    }

    /// (Re)apply style + geometry from the saved original and the current config. Idempotent.
    fn apply_managed(&mut self) {
        let Some(m) = self.managed.as_ref() else { return };
        let (h, saved) = (m.saved.hwnd, m.saved);
        if !window::is_window(h) {
            return self.target_lost();
        }
        let cfg = self.shared.store.get();
        let mut warnings = Vec::new();
        let mut plan = geometry::plan(&cfg, &saved, h, &mut warnings);
        if cfg.window.mode == Mode::Moveable {
            if let Some((r, _)) = self.managed.as_ref().and_then(|m| m.user) {
                plan.rect = r; // keep the position/size the user dragged to
            }
        }
        for w in warnings {
            self.shared.notice(w);
        }
        let result = (|| {
            if window::style(h) != plan.style {
                window::set_style(h, plan.style)?;
            }
            window::set_pos(h, &plan.rect, plan.z, true)
        })();
        match result {
            Ok(()) => {
                let accepted = window::rect(h).unwrap_or(plan.rect);
                if accepted != plan.rect {
                    glog!("window accepted {:?} instead of requested {:?}", rect_tuple(&accepted), rect_tuple(&plan.rect));
                }
                if let Some(m) = self.managed.as_mut() {
                    m.desired = plan.rect;
                    m.accepted = accepted;
                }
                self.settle_until = Instant::now() + SETTLE;
                self.verify_deadline = Some(self.settle_until + Duration::from_millis(50));
                self.shared.update_status(|s| s.access_denied = false);
            }
            Err(e) => self.handle_op_error(e, "apply"),
        }
        self.publish();
    }

    fn handle_op_error(&mut self, e: WinErr, what: &str) {
        glog!("{what} failed: {e}");
        match e {
            WinErr::AccessDenied => {
                self.managed = None;
                self.sync_emergency();
                self.update_location_interest();
                self.shared.update_status(|s| s.access_denied = true);
            }
            WinErr::Other(msg) => self.shared.notice(format!("Window operation failed: {msg}")),
        }
    }

    fn restore(&mut self, why: &str) {
        self.reapply_deadline = None;
        self.verify_deadline = None;
        self.auto_deadline = None;
        let Some(m) = self.managed.take() else { return self.publish() };
        let h = m.saved.hwnd;
        glog!("restoring original window ({why})");
        self.remember_geometry(h, m.user);
        if let Err(e) = m.saved.restore() {
            self.handle_op_error(e, "restore");
        }
        self.settle_until = Instant::now() + SETTLE;
        self.last_fs = window::is_window(h) && window::is_fullscreen(h);
        self.sync_emergency();
        self.update_location_interest();
        self.publish();
    }

    /// Moveable mode: persist where the user left the window.
    fn remember_geometry(&mut self, h: isize, user: Option<(windows::Win32::Foundation::RECT, (i32, i32))>) {
        let cfg = self.shared.store.get();
        if cfg.window.mode != Mode::Moveable || !cfg.window.remember_geometry || !window::is_window(h) {
            return;
        }
        // If GFN has just snapped back to fullscreen, use the last position we saw the user leave it at.
        let live = if window::is_fullscreen(h) { None } else { window::rect(h).zip(window::client_size(h)) };
        if let Some((r, (cw, ch))) = live.or(user) {
            let mut c = cfg;
            c.remembered = crate::config::RememberedCfg { valid: true, x: r.left, y: r.top, width: cw, height: ch };
            self.shared.store.set(c);
            self.applied = self.shared.store.get();
            self.save_deadline.get_or_insert(Instant::now() + SAVE_DEBOUNCE);
        }
    }

    fn sync_emergency(&self) {
        if let Ok(mut g) = EMERGENCY.lock() {
            g.clear();
            if let Some(m) = &self.managed {
                g.push(m.saved);
            }
        }
    }

    /// Location events are only needed in auto mode or while we hold a window.
    fn update_location_interest(&self) {
        hooks::set_want_location(self.managed.is_some() || self.shared.store.get().auto.enabled);
    }

    // ------------------------------------------------------------ config

    fn reload_settings(&mut self) {
        match self.shared.store.reload_from_disk() {
            Some(true) => {
                self.on_config_changed(false);
                self.shared.notice("settings.toml reloaded");
            }
            Some(false) | None => self.shared.wake(),
        }
    }

    fn on_config_changed(&mut self, save: bool) {
        let new = self.shared.store.get();
        let old = std::mem::replace(&mut self.applied, new.clone());
        if new == old {
            return;
        }
        if new.hotkey.combo != old.hotkey.combo {
            self.register_hotkey();
        }
        if new.target != old.target {
            hooks::set_process_name(&new.target.process);
            if self.managed.is_some() {
                self.restore("target settings changed");
            }
            self.refresh_target();
            self.last_fs = self.target.is_some_and(window::is_fullscreen);
        }
        if new.app.start_with_windows != old.app.start_with_windows {
            if let Err(e) = autostart::set(new.app.start_with_windows) {
                self.shared.notice(format!("Autostart: {e}"));
            }
        }
        if new.debug.console != old.debug.console {
            crate::log::set_console(new.debug.console);
        }
        if new.debug.file_log != old.debug.file_log {
            crate::log::set_file(new.debug.file_log.then(|| self.shared.store.path.with_file_name("gfn-windower.log")));
        }
        self.shared.minimize_to_tray.store(new.app.minimize_to_tray, std::sync::atomic::Ordering::Relaxed);
        if !new.auto.enabled {
            self.auto_deadline = None;
        }
        if self.managed.is_some() && (new.window != old.window || new.geometry != old.geometry) {
            self.fights.clear();
            self.backoff_until = None;
            self.shared.update_status(|s| s.warning = None);
            if let Some(m) = self.managed.as_mut() {
                m.user = None; // an explicit settings change wins over the dragged position
            }
            self.apply_managed();
        }
        self.update_location_interest();
        if save {
            self.save_deadline.get_or_insert(Instant::now() + SAVE_DEBOUNCE);
        }
        self.publish();
    }

    fn register_hotkey(&mut self) {
        let Some(input) = self.input.as_ref() else { return };
        let combo = self.shared.store.get().hotkey.combo;
        let result = if self.hotkey_suspended {
            input.set_hotkey(None)
        } else {
            match HotkeyDef::parse(&combo) {
                Ok(def) => input.set_hotkey(Some(def)),
                Err(e) => Err(format!("invalid hotkey \"{combo}\": {e}")),
            }
        };
        if !self.hotkey_suspended {
            match &result {
                Ok(()) => glog!("hotkey registered: {combo}"),
                Err(e) => glog!("hotkey: {e}"),
            }
            self.shared.update_status(|s| s.hotkey_error = result.err());
        }
    }

    // ------------------------------------------------------------ tools

    fn capture_geometry(&mut self) {
        let Some(h) = self.ensure_target() else {
            self.shared.notice("GeForce NOW window not found");
            return;
        };
        let (Some(r), Some((cw, ch))) = (window::rect(h), window::client_size(h)) else { return };
        let mut c = self.shared.store.get();
        c.geometry.x = r.left;
        c.geometry.y = r.top;
        c.geometry.width = cw;
        c.geometry.height = ch;
        c.geometry.center = false;
        c.geometry.preset = Preset::ALL.iter().copied().find(|p| p.size() == Some((cw, ch))).unwrap_or(Preset::Custom);
        c.remembered.valid = false; // the explicit capture wins over the remembered position
        self.shared.store.set(c);
        self.on_config_changed(true);
        self.shared.notice(format!("Captured {cw}x{ch} at ({}, {})", r.left, r.top));
    }

    fn list_windows(&mut self) {
        let own = std::process::id();
        let mut list: Vec<_> = window::top_level()
            .into_iter()
            .filter(|&h| window::is_visible(h) && window::pid(h) != own && !window::title(h).is_empty())
            .map(window::info)
            .filter(|i| !i.exe.is_empty())
            .collect();
        list.sort_by(|a, b| a.exe.to_lowercase().cmp(&b.exe.to_lowercase()).then(a.title.cmp(&b.title)));
        self.shared.update_status(|s| s.windows = list);
    }

    fn dump_target(&mut self) {
        let Some(h) = self.ensure_target() else {
            glog!("dump: no target window (process \"{}\" not running or filters do not match)", self.shared.store.get().target.process);
            self.shared.wake();
            return;
        };
        let i = window::info(h);
        glog!("--- target {:#x} ---", h);
        glog!("title : {:?}", i.title);
        glog!("class : {:?}", i.class);
        glog!("pid   : {} ({})", i.pid, i.exe);
        glog!("style : {}", window::describe_style(window::style(h)));
        glog!("exstyle: {:#010x} topmost={}", window::ex_style(h), window::is_topmost(h));
        glog!("rect  : {:?}  client: {:?}", rect_tuple(&i.rect), window::client_size(h));
        if let Some(m) = monitor::from_window(h) {
            glog!("monitor: {:?} work {:?}", rect_tuple(&m.rect), rect_tuple(&m.work));
        }
        glog!("dpi {} fullscreen={} managed={}", window::dpi(h), window::is_fullscreen(h), self.managed.is_some());
        self.shared.wake();
    }

    fn publish(&self) {
        let state = match self.target {
            None => TargetState::NotRunning,
            Some(_) if self.managed.is_some() => TargetState::Windowed,
            Some(h) if window::is_window(h) && window::is_fullscreen(h) => TargetState::Fullscreen,
            Some(_) => TargetState::Windowed,
        };
        let managed = self.managed.is_some();
        self.shared.update_status(|s| {
            s.target = state;
            s.managed = managed;
        });
    }
}

fn rect_tuple(r: &windows::Win32::Foundation::RECT) -> (i32, i32, i32, i32) {
    (r.left, r.top, r.right, r.bottom)
}

impl SavedWindow {
    pub fn rect_tuple(&self) -> (i32, i32, i32, i32) {
        rect_tuple(&self.rect)
    }
}
