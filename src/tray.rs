//! System tray icon and its menu.
//!
//! Everything here lives on the main (winit) thread: the tray window's messages
//! are pumped by the same loop that drives eframe, so tray clicks keep working
//! while the GUI window is hidden. Handlers never touch egui; they send
//! commands to the core or call Win32 directly on our window.

use crate::shared::{self, Cmd, Shared, TargetState};
use crate::{icon_gen, win};
use std::cell::RefCell;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

struct Items {
    // Kept alive for the lifetime of the tray; `toggle`, `auto` and `show` are updated before the menu opens.
    _icon: TrayIcon,
    toggle: MenuItem,
    auto: CheckMenuItem,
    show: MenuItem,
}

struct Ids {
    toggle: MenuId,
    auto: MenuId,
    show: MenuId,
    settings: MenuId,
    exit: MenuId,
}

thread_local! {
    // muda menu items are not `Send`; they are only ever used on the main thread.
    static TRAY: RefCell<Option<Items>> = const { RefCell::new(None) };
}
static IDS: OnceLock<Ids> = OnceLock::new();

pub fn install(shared: &Arc<Shared>) -> Result<(), String> {
    let toggle = MenuItem::new("Make Windowed", true, None);
    let auto = CheckMenuItem::new("Auto mode", true, shared.store.get().auto.enabled, None);
    let show = MenuItem::new("Show window", true, None);
    let settings = MenuItem::new("Open settings file", true, None);
    let exit = MenuItem::new("Exit", true, None);
    let menu = Menu::new();
    menu.append_items(&[&toggle, &auto, &PredefinedMenuItem::separator(), &show, &settings, &PredefinedMenuItem::separator(), &exit])
        .map_err(|e| e.to_string())?;

    let _ = IDS.set(Ids {
        toggle: toggle.id().clone(),
        auto: auto.id().clone(),
        show: show.id().clone(),
        settings: settings.id().clone(),
        exit: exit.id().clone(),
    });

    let icon = Icon::from_rgba(icon_gen::rgba(32), 32, 32).map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false) // left click toggles the GUI; right click opens the menu
        .with_tooltip("GFN Windower")
        .with_icon(icon)
        .build()
        .map_err(|e| e.to_string())?;

    TRAY.with(|t| *t.borrow_mut() = Some(Items { _icon: tray, toggle, auto, show }));
    TrayIconEvent::set_event_handler(Some(on_tray_event));
    MenuEvent::set_event_handler(Some(Arc::new(on_menu_event)));
    Ok(())
}

/// Remove the icon immediately (otherwise Windows keeps a ghost until hovered).
pub fn remove() {
    TRAY.with(|t| *t.borrow_mut() = None);
}

fn on_tray_event(ev: TrayIconEvent) {
    let Some(s) = shared::global() else { return };
    if let TrayIconEvent::Click { button, button_state, .. } = ev {
        match (button, button_state) {
            (MouseButton::Left, MouseButtonState::Up) => {
                let h = s.gui_hwnd.load(Ordering::Relaxed);
                if h != 0 {
                    win::gui::toggle(h);
                }
            }
            // The menu opens on button-up; refresh its labels on button-down.
            (MouseButton::Right, MouseButtonState::Down) => refresh_menu(s),
            _ => {}
        }
    }
}

fn refresh_menu(s: &Arc<Shared>) {
    let st = s.status();
    let auto = s.store.get().auto.enabled;
    let hidden = win::gui::is_hidden(s.gui_hwnd.load(Ordering::Relaxed));
    TRAY.with(|t| {
        if let Some(items) = t.borrow().as_ref() {
            items.toggle.set_text(if st.managed { "Restore Fullscreen" } else { "Make Windowed" });
            items.toggle.set_enabled(st.target != TargetState::NotRunning);
            items.auto.set_checked(auto);
            items.show.set_text(if hidden { "Show window" } else { "Hide window" });
        }
    });
}

fn on_menu_event(ev: MenuEvent) {
    let (Some(s), Some(ids)) = (shared::global(), IDS.get()) else { return };
    if ev.id == ids.toggle {
        s.send(Cmd::Toggle);
    } else if ev.id == ids.auto {
        let now = s.store.get().auto.enabled;
        s.send(Cmd::SetAuto(!now));
    } else if ev.id == ids.show {
        let h = s.gui_hwnd.load(Ordering::Relaxed);
        if h != 0 {
            win::gui::toggle(h);
        }
    } else if ev.id == ids.settings {
        win::open_file(&s.store.path);
    } else if ev.id == ids.exit {
        crate::app::quit(s);
    }
}
