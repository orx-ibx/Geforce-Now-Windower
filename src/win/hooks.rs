//! One dedicated thread with a Win32 message loop that owns
//!   * the `SetWinEventHook` hooks (they require a message loop on the
//!     installing thread when using WINEVENT_OUTOFCONTEXT), and
//!   * the global hotkey (`RegisterHotKey` with a NULL hwnd posts WM_HOTKEY to
//!     the registering thread's queue, so register/unregister must happen here).
//!
//! The thread blocks in `GetMessageW`, so it costs nothing while idle. The hook
//! callback does only cheap filtering and forwards interesting events to the
//! core over a channel; all real work happens on the core thread.

use super::process;
use crate::hotkey::HotkeyDef;
use crate::shared::{Cmd, WinEvent, WinEventKind};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT};
use windows::Win32::UI::WindowsAndMessaging::*;

const HOTKEY_ID: i32 = 0x6F57;
const WM_APP_HOTKEY: u32 = WM_APP + 1;
const WS_CHILD_BIT: u32 = 0x4000_0000;

// WinEvent constants (winuser.h).
const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_OBJECT_CREATE: u32 = 0x8000;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;

struct CbState {
    tx: Sender<Cmd>,
    /// Window we are tracking (0 = none). Location events for any other window are dropped.
    target: AtomicIsize,
    /// Location events are only needed in auto mode or while we manage a window.
    want_location: AtomicBool,
    /// Lower-cased, ".exe"-stripped process name we look for.
    proc_name: Mutex<String>,
    proc_gen: AtomicU32,
}

static CB: OnceLock<CbState> = OnceLock::new();

struct HotkeyReq {
    def: Option<HotkeyDef>,
    reply: Sender<Result<(), String>>,
}
static HOTKEY_REQ: Mutex<Option<HotkeyReq>> = Mutex::new(None);

/// (generation, pid -> (is target process, when cached)).
type PidCache = (u32, HashMap<u32, (bool, Instant)>);

thread_local! {
    /// Lives on the hook thread only.
    static PID_CACHE: RefCell<PidCache> = RefCell::new((0, HashMap::new()));
}

pub fn set_target(h: isize) {
    if let Some(cb) = CB.get() {
        cb.target.store(h, Relaxed);
    }
}

pub fn set_want_location(on: bool) {
    if let Some(cb) = CB.get() {
        cb.want_location.store(on, Relaxed);
    }
}

pub fn set_process_name(name: &str) {
    if let Some(cb) = CB.get() {
        if let Ok(mut g) = cb.proc_name.lock() {
            *g = process::normalize(name);
        }
        cb.proc_gen.fetch_add(1, Relaxed); // invalidates the pid cache
    }
}

fn pid_is_target(cb: &CbState, h: HWND) -> bool {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    if pid == 0 {
        return false;
    }
    PID_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let generation = cb.proc_gen.load(Relaxed);
        if c.0 != generation || c.1.len() > 512 {
            c.0 = generation;
            c.1.clear();
        }
        if let Some((m, at)) = c.1.get(&pid) {
            if at.elapsed() < Duration::from_secs(20) {
                return *m;
            }
        }
        let wanted = cb.proc_name.lock().map(|g| g.clone()).unwrap_or_default();
        let m = process::exe_name(pid).is_some_and(|e| process::name_matches(&e, &wanted));
        c.1.insert(pid, (m, Instant::now()));
        m
    })
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    // Early, cheap filtering: only real window objects (not carets, cursors, menus...).
    if id_object != 0 /* OBJID_WINDOW */ || id_child != 0 /* CHILDID_SELF */ || h.0.is_null() {
        return;
    }
    let Some(cb) = CB.get() else { return };
    let raw = h.0 as isize;
    let is_target = raw == cb.target.load(Relaxed);
    let kind = match event {
        EVENT_OBJECT_LOCATIONCHANGE => {
            if !is_target || !cb.want_location.load(Relaxed) {
                return;
            }
            WinEventKind::Moved
        }
        EVENT_OBJECT_DESTROY => {
            if !is_target {
                return;
            }
            WinEventKind::Destroyed
        }
        EVENT_OBJECT_CREATE | EVENT_OBJECT_SHOW | EVENT_SYSTEM_FOREGROUND => {
            if !is_target {
                // Skip child windows, then skip every process that is not the target.
                if (GetWindowLongPtrW(h, GWL_STYLE) as u32) & WS_CHILD_BIT != 0 || !pid_is_target(cb, h) {
                    return;
                }
            }
            match event {
                EVENT_OBJECT_CREATE => WinEventKind::Created,
                EVENT_OBJECT_SHOW => WinEventKind::Shown,
                _ => WinEventKind::Foreground,
            }
        }
        _ => return,
    };
    let _ = cb.tx.send(Cmd::Window(WinEvent { kind, hwnd: raw }));
}

pub struct InputThread {
    thread_id: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

impl InputThread {
    pub fn start(tx: Sender<Cmd>, proc_name: &str) -> Result<Self, String> {
        let _ = CB.set(CbState {
            tx: tx.clone(),
            target: AtomicIsize::new(0),
            want_location: AtomicBool::new(false),
            proc_name: Mutex::new(String::new()),
            proc_gen: AtomicU32::new(0),
        });
        set_process_name(proc_name);
        let (ready_tx, ready_rx) = channel::<Result<u32, String>>();
        let join = std::thread::Builder::new()
            .name("gfnw-input".into())
            .spawn(move || thread_main(tx, ready_tx))
            .map_err(|e| e.to_string())?;
        let thread_id = ready_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|e| e.to_string())??;
        Ok(Self { thread_id, join: Some(join) })
    }

    /// Register (Some) or unregister (None) the global hotkey. Blocks briefly
    /// for the result so a conflict can be reported to the GUI.
    pub fn set_hotkey(&self, def: Option<HotkeyDef>) -> Result<(), String> {
        let (reply, rx) = channel();
        if let Ok(mut g) = HOTKEY_REQ.lock() {
            *g = Some(HotkeyReq { def, reply });
        }
        unsafe {
            PostThreadMessageW(self.thread_id, WM_APP_HOTKEY, WPARAM(0), LPARAM(0)).map_err(|e| e.to_string())?;
        }
        rx.recv_timeout(Duration::from_secs(2)).map_err(|_| "hotkey thread did not answer".to_string())?
    }
}

impl Drop for InputThread {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn thread_main(tx: Sender<Cmd>, ready: Sender<Result<u32, String>>) {
    unsafe {
        // Touch the message queue so PostThreadMessage works as soon as we report ready.
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);

        // Three narrow hooks instead of one wide range: the system only wakes us
        // for exactly the events we care about.
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let hooks = [
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(win_event_proc), 0, 0, flags),
            // CREATE (0x8000), DESTROY (0x8001), SHOW (0x8002) are contiguous.
            SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, None, Some(win_event_proc), 0, 0, flags),
            SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(win_event_proc), 0, 0, flags),
        ];
        if hooks.iter().any(|h| h.0.is_null()) {
            let _ = ready.send(Err("SetWinEventHook failed".into()));
            for h in hooks.iter().filter(|h| !h.0.is_null()) {
                let _ = UnhookWinEvent(*h);
            }
            return;
        }
        let _ = ready.send(Ok(GetCurrentThreadId()));

        let mut registered = false;
        loop {
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 <= 0 {
                break; // WM_QUIT (0) or error (-1)
            }
            match msg.message {
                WM_HOTKEY => {
                    let _ = tx.send(Cmd::HotkeyPressed);
                }
                WM_APP_HOTKEY => {
                    let req = HOTKEY_REQ.lock().ok().and_then(|mut g| g.take());
                    if let Some(req) = req {
                        if registered {
                            let _ = UnregisterHotKey(None, HOTKEY_ID);
                            registered = false;
                        }
                        let result = match req.def {
                            None => Ok(()),
                            Some(def) => {
                                // MOD_NOREPEAT: holding the keys must not toggle repeatedly.
                                let mods = HOT_KEY_MODIFIERS(def.modifiers()) | MOD_NOREPEAT;
                                match RegisterHotKey(None, HOTKEY_ID, mods, def.vk) {
                                    Ok(()) => {
                                        registered = true;
                                        Ok(())
                                    }
                                    Err(e) if e.code().0 as u32 == 0x8007_0581 => {
                                        Err(format!("{def} is already in use by another application"))
                                    }
                                    Err(e) => Err(format!("could not register {def}: {e}")),
                                }
                            }
                        };
                        let _ = req.reply.send(result);
                    }
                }
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        if registered {
            let _ = UnregisterHotKey(None, HOTKEY_ID);
        }
        for h in hooks {
            let _ = UnhookWinEvent(h);
        }
    }
}
