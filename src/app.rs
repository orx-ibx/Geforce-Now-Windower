//! eframe application glue: window creation, close handling and the quit path.

use crate::shared::{Cmd, Shared};
use crate::{icon_gen, tray, ui, win};
use eframe::egui;
use std::sync::atomic::Ordering;
use std::sync::mpsc::sync_channel;
use std::sync::Arc;
use std::time::Duration;

pub const WINDOW_SIZE: [f32; 2] = [380.0, 600.0];

pub struct GfnApp {
    shared: Arc<Shared>,
    ui: ui::UiState,
    hide_frames: u8,
}

/// Restore the GFN window, remove the tray icon and terminate. Safe to call
/// while the GUI is hidden (no egui involvement).
pub fn quit(shared: &Arc<Shared>) -> ! {
    shared.quitting.store(true, Ordering::Relaxed);
    let (tx, rx) = sync_channel(1);
    shared.send(Cmd::Shutdown(tx));
    let _ = rx.recv_timeout(Duration::from_secs(3));
    tray::remove();
    std::process::exit(0);
}

pub fn restart_as_admin(shared: &Arc<Shared>) {
    if win::relaunch_as_admin() {
        quit(shared);
    } else {
        shared.notice("Administrator restart was cancelled or failed");
    }
}

pub fn run(shared: Arc<Shared>, start_hidden: bool) -> eframe::Result<()> {
    let icon = egui::IconData { rgba: icon_gen::rgba(64), width: 64, height: 64 };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("GFN Windower")
        .with_inner_size(WINDOW_SIZE)
        .with_resizable(true)
        .with_maximize_button(false)
        .with_icon(Arc::new(icon));
    if start_hidden {
        viewport = viewport.with_visible(false);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "GFN Windower",
        options,
        Box::new(move |cc| {
            ui::apply_style(&cc.egui_ctx);
            let _ = shared.ctx.set(cc.egui_ctx.clone());
            if let Some(h) = win::gui::hwnd_of(cc) {
                shared.gui_hwnd.store(h, Ordering::Relaxed);
                win::gui::dark_title_bar(h);
                win::gui::install_minimize_hook(h);
                if start_hidden {
                    win::gui::hide(h); // belt and braces: never flash
                }
            }
            match tray::install(&shared) {
                Ok(()) => shared.tray_ok.store(true, Ordering::Relaxed),
                Err(e) => {
                    crate::glog!("tray unavailable: {e}");
                    shared.notice(format!("Tray icon unavailable: {e}"));
                    // Without a tray the window must stay reachable.
                    let h = shared.gui_hwnd.load(Ordering::Relaxed);
                    if start_hidden && h != 0 {
                        win::gui::show(h);
                    }
                }
            }
            Ok(Box::new(GfnApp {
                shared,
                ui: ui::UiState::default(),
                hide_frames: if start_hidden { 3 } else { 0 },
            }))
        }),
    )
}

impl eframe::App for GfnApp {
    /// Runs before every `ui` pass and also while the window is hidden but a repaint was requested.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // eframe force-shows the window after its first painted frame, so keep
        // hiding it for the first few passes when "start minimized" is on.
        if self.hide_frames > 0 {
            self.hide_frames -= 1;
            if self.shared.tray_ok.load(Ordering::Relaxed) {
                win::gui::hide(self.shared.gui_hwnd.load(Ordering::Relaxed));
            }
            ctx.request_repaint();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            let to_tray = self.shared.store.get().app.close_to_tray
                && self.shared.tray_ok.load(Ordering::Relaxed)
                && !self.shared.quitting.load(Ordering::Relaxed);
            if to_tray {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                win::gui::hide(self.shared.gui_hwnd.load(Ordering::Relaxed));
            }
            // Otherwise the close proceeds and `main` restores the window on the way out.
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui::draw(ui, &self.shared, &mut self.ui);
    }
}
