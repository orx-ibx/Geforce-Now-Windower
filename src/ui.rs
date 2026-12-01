//! The egui user interface: minimalist dark theme, NVIDIA green as the only accent.

use crate::config::{Config, Mode, MonitorChoice, Preset};
use crate::hotkey::HotkeyDef;
use crate::shared::{Cmd, Shared, TargetState};
use crate::{app, log, win};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, RichText, Sense, Stroke, StrokeKind, Ui, vec2,
};
use std::sync::Arc;
use std::time::Duration;

const BG: Color32 = Color32::from_rgb(10, 10, 10);
const SURFACE: Color32 = Color32::from_rgb(20, 20, 20);
const SURFACE2: Color32 = Color32::from_rgb(30, 30, 30);
const BORDER: Color32 = Color32::from_rgb(42, 42, 42);
const TEXT: Color32 = Color32::from_rgb(232, 232, 232);
const MUTED: Color32 = Color32::from_rgb(138, 138, 138);
const GREEN: Color32 = Color32::from_rgb(0x76, 0xB9, 0x00);
const ON_GREEN: Color32 = Color32::from_rgb(10, 10, 10);
const R: u8 = 4; // small corner radius everywhere

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Main,
    Settings,
    Log,
}

#[derive(Default)]
pub struct UiState {
    page: Page,
    recording: bool,
    record_hint: Option<String>,
    window_list_open: bool,
}

pub fn apply_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = BG;
    v.extreme_bg_color = SURFACE;
    v.faint_bg_color = SURFACE;
    v.hyperlink_color = GREEN;
    v.selection.bg_fill = Color32::from_rgb(0x2E, 0x48, 0x00);
    v.selection.stroke = Stroke::new(1.0, GREEN);
    v.window_corner_radius = CornerRadius::same(R);
    v.menu_corner_radius = CornerRadius::same(R);
    let w = &mut v.widgets;
    for (wv, fill) in [
        (&mut w.noninteractive, SURFACE),
        (&mut w.inactive, SURFACE2),
        (&mut w.hovered, Color32::from_rgb(40, 40, 40)),
        (&mut w.active, Color32::from_rgb(48, 48, 48)),
        (&mut w.open, SURFACE2),
    ] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.bg_stroke = Stroke::new(1.0, BORDER);
        wv.fg_stroke = Stroke::new(1.0, TEXT);
        wv.corner_radius = CornerRadius::same(R);
        wv.expansion = 0.0;
    }
    w.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
    w.hovered.bg_stroke = Stroke::new(1.0, GREEN);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(10.0, 6.0);
        s.interaction.selectable_labels = false;
    });
}

// ------------------------------------------------------------------ widgets

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(title.to_uppercase()).size(10.0).color(MUTED).strong());
}

fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.0).color(MUTED));
}

fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::NONE
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(R))
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Flat capsule toggle.
fn toggle(ui: &mut Ui, on: &mut bool) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let bg = SURFACE2.lerp_to_gamma(GREEN, t);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), bg);
    if !*on {
        p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, BORDER), StrokeKind::Inside);
    }
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    p.circle_filled(egui::pos2(x, rect.center().y), 7.0, if *on { ON_GREEN } else { MUTED });
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn toggle_row(ui: &mut Ui, label: &str, hint: &str, value: &mut bool) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(label).color(TEXT));
            if !hint.is_empty() {
                muted(ui, hint);
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            toggle(ui, value);
        });
    });
}

/// Equal-width segmented control. Returns true when the selection changed.
fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let gap = 2.0;
    let n = options.len().max(1) as f32;
    let bw = ((ui.available_width() - gap * (n - 1.0)) / n).floor();
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (v, label) in options {
            let (rect, resp) = ui.allocate_exact_size(vec2(bw, 28.0), Sense::click());
            let sel = *value == *v;
            let fill = if sel { GREEN } else if resp.hovered() { Color32::from_rgb(40, 40, 40) } else { SURFACE2 };
            ui.painter().rect_filled(rect, CornerRadius::same(R), fill);
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::proportional(12.0),
                if sel { ON_GREEN } else { TEXT },
            );
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !sel {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}

fn big_button(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    let (fill, fg) = if !enabled {
        (SURFACE2, MUTED)
    } else if resp.hovered() {
        (Color32::from_rgb(0x8A, 0xD1, 0x0A), ON_GREEN)
    } else {
        (GREEN, ON_GREEN)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(R), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(15.0), fg);
    enabled && resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn flat_button(ui: &mut Ui, text: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    let hov = resp.hovered();
    ui.painter().rect_filled(rect, CornerRadius::same(R), if hov { Color32::from_rgb(40, 40, 40) } else { SURFACE2 });
    ui.painter().rect_stroke(rect, CornerRadius::same(R), Stroke::new(1.0, if hov { GREEN } else { BORDER }), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(12.0), TEXT);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn small_button(ui: &mut Ui, text: &str) -> bool {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(12.0), TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 20.0, 26.0), Sense::click());
    let hov = resp.hovered();
    ui.painter().rect_filled(rect, CornerRadius::same(R), if hov { Color32::from_rgb(40, 40, 40) } else { SURFACE2 });
    ui.painter().rect_stroke(rect, CornerRadius::same(R), Stroke::new(1.0, if hov { GREEN } else { BORDER }), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(12.0), TEXT);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn banner(ui: &mut Ui, text: &str, button: Option<&str>) -> bool {
    let mut clicked = false;
    egui::Frame::NONE
        .stroke(Stroke::new(1.0, MUTED))
        .corner_radius(CornerRadius::same(R))
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(11.5).color(TEXT));
            if let Some(b) = button {
                clicked = small_button(ui, b);
            }
        });
    clicked
}

fn labeled_text(ui: &mut Ui, label: &str, value: &mut String, hint: &str) {
    muted(ui, label);
    ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY).hint_text(hint));
}

fn drag<N: egui::emath::Numeric>(ui: &mut Ui, label: &str, v: &mut N, range: std::ops::RangeInclusive<N>, suffix: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(TEXT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = ui.add(egui::DragValue::new(v).range(range).speed(4.0).suffix(suffix)).changed();
        });
    });
    changed
}

// ------------------------------------------------------------------ layout

pub fn draw(ui: &mut Ui, shared: &Arc<Shared>, st: &mut UiState) {
    let ctx = ui.ctx().clone();
    let status = shared.status();
    let mut cfg = shared.store.get();
    let before = cfg.clone();

    handle_recording(&ctx, shared, st, &mut cfg);

    egui::Panel::bottom("nav")
        .frame(egui::Frame::NONE.fill(BG).inner_margin(egui::Margin::symmetric(16, 10)))
        .show(ui, |ui| {
            let mut page = st.page;
            segmented(ui, &mut page, &[(Page::Main, "MAIN"), (Page::Settings, "SETTINGS"), (Page::Log, "LOG")]);
            st.page = page;
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(BG).inner_margin(egui::Margin { left: 16, right: 16, top: 14, bottom: 0 }))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("GFN WINDOWER").size(13.0).strong().color(GREEN));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    muted(ui, concat!("v", env!("CARGO_PKG_VERSION")));
                });
            });
            ui.add_space(4.0);
            banners(ui, shared, &status);
            match st.page {
                Page::Main => main_page(ui, shared, st, &status, &mut cfg),
                Page::Settings => settings_page(ui, shared, st, &status, &mut cfg),
                Page::Log => log_page(ui, shared),
            }
        });

    if cfg != before && shared.store.set(cfg) {
        shared.send(Cmd::ConfigChanged);
    }
    if let Some((_, at)) = &status.notice {
        let left = Duration::from_secs(6).saturating_sub(at.elapsed());
        if !left.is_zero() {
            ctx.request_repaint_after(left); // so the notice disappears on time
        }
    }
}

fn banners(ui: &mut Ui, shared: &Arc<Shared>, status: &crate::shared::Status) {
    if let Some(e) = shared.store.error() {
        banner(ui, &e, None);
    }
    if let Some(n) = &shared.store.location_note {
        banner(ui, n, None);
    }
    if let Some(e) = &status.hotkey_error {
        banner(ui, &format!("Hotkey: {e}"), None);
    }
    if status.access_denied {
        let text = if shared.elevated {
            "Access denied even though GFN Windower is elevated. The target may be a protected process."
        } else {
            "Access denied: the target window belongs to an elevated (administrator) process. Windows blocks changes from a normal app."
        };
        if banner(ui, text, if shared.elevated { None } else { Some("Restart as administrator") }) {
            app::restart_as_admin(shared);
        }
    }
    if let Some(w) = &status.warning {
        banner(ui, w, None);
    }
    if let Some((n, at)) = &status.notice {
        if at.elapsed() < Duration::from_secs(6) {
            banner(ui, n, None);
        }
    }
}

fn main_page(ui: &mut Ui, shared: &Arc<Shared>, st: &mut UiState, status: &crate::shared::Status, cfg: &mut Config) {
    ui.add_space(6.0);
    // Status badge
    let (label, dot, color) = match status.target {
        TargetState::NotRunning => ("NOT RUNNING", MUTED, MUTED),
        TargetState::Fullscreen => ("FULLSCREEN", TEXT, TEXT),
        TargetState::Windowed => ("WINDOWED", GREEN, GREEN),
    };
    ui.vertical_centered(|ui| {
        let galley = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(11.0), color);
        let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 40.0, 26.0), Sense::hover());
        ui.painter().rect_stroke(rect, CornerRadius::same(13), Stroke::new(1.0, if color == GREEN { GREEN } else { BORDER }), StrokeKind::Inside);
        ui.painter().circle_filled(egui::pos2(rect.left() + 14.0, rect.center().y), 3.5, dot);
        ui.painter().text(egui::pos2(rect.left() + 26.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(11.0), color);
    });
    ui.add_space(6.0);

    let text = if status.managed { "Restore Fullscreen" } else { "Make Windowed" };
    if big_button(ui, text, status.target != TargetState::NotRunning) {
        shared.send(Cmd::Toggle);
    }

    section(ui, "Automation");
    card(ui, |ui| {
        toggle_row(ui, "Auto mode", "Window GFN when it goes fullscreen", &mut cfg.auto.enabled);
    });

    section(ui, "Mode");
    let mut mode = cfg.window.mode;
    segmented(ui, &mut mode, &[(Mode::Fixed, "FIXED"), (Mode::Moveable, "MOVEABLE")]);
    cfg.window.mode = mode;
    muted(ui, match mode {
        Mode::Fixed => "Locked to the configured size and position.",
        Mode::Moveable => "Adds a title bar so you can drag and resize.",
    });

    section(ui, "Size");
    preset_control(ui, cfg);

    section(ui, "Hotkey");
    hotkey_row(ui, shared, st, cfg);

    ui.add_space(6.0);
    if flat_button(ui, "Capture current size / position") {
        shared.send(Cmd::CaptureGeometry);
    }
}

fn preset_control(ui: &mut Ui, cfg: &mut Config) {
    let mut p = cfg.geometry.preset;
    let opts: Vec<(Preset, &str)> = Preset::ALL.iter().map(|p| (*p, p.label())).collect();
    if segmented(ui, &mut p, &opts) {
        cfg.geometry.preset = p;
        if let Some((w, h)) = p.size() {
            cfg.geometry.width = w;
            cfg.geometry.height = h;
        }
    }
    let (w, h) = cfg.geometry.effective_size();
    muted(ui, &format!("{w} x {h} px (client area)"));
}

fn hotkey_row(ui: &mut Ui, shared: &Arc<Shared>, st: &mut UiState, cfg: &mut Config) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            let text = if st.recording { "Press keys...  (Esc cancels)".to_string() } else { cfg.hotkey.combo.clone() };
            ui.label(RichText::new(text).monospace().color(if st.recording { GREEN } else { TEXT }));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if st.recording {
                    if small_button(ui, "Cancel") {
                        st.recording = false;
                        shared.send(Cmd::HotkeySuspend(false));
                    }
                } else if small_button(ui, "Change") {
                    st.recording = true;
                    st.record_hint = None;
                    // Unregister the global hotkey so pressing it is delivered to us.
                    shared.send(Cmd::HotkeySuspend(true));
                }
            });
        });
        if let Some(h) = &st.record_hint {
            muted(ui, h);
        }
    });
}

/// Reads key presses while the "press keys to record" picker is active.
fn handle_recording(ctx: &egui::Context, shared: &Arc<Shared>, st: &mut UiState, cfg: &mut Config) {
    if !st.recording {
        return;
    }
    if !ctx.input(|i| i.focused) {
        st.recording = false;
        shared.send(Cmd::HotkeySuspend(false));
        return;
    }
    let events = ctx.input(|i| i.events.clone());
    for ev in events {
        if let egui::Event::Key { key, pressed: true, modifiers, repeat: false, .. } = ev {
            if key == egui::Key::Escape {
                st.recording = false;
                shared.send(Cmd::HotkeySuspend(false));
            } else if let Some(def) = HotkeyDef::from_egui(&modifiers, key) {
                cfg.hotkey.combo = def.to_string();
                st.recording = false;
                st.record_hint = None;
                shared.send(Cmd::HotkeySuspend(false));
            } else {
                st.record_hint = Some("Hold Ctrl, Alt or Shift together with a key.".into());
            }
        }
    }
}

fn settings_page(ui: &mut Ui, shared: &Arc<Shared>, st: &mut UiState, status: &crate::shared::Status, cfg: &mut Config) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.set_width(ui.available_width() - 6.0);

        section(ui, "Hotkey");
        hotkey_row(ui, shared, st, cfg);

        section(ui, "Target window");
        labeled_text(ui, "Process name", &mut cfg.target.process, "GeForceNOW.exe");
        labeled_text(ui, "Title contains (optional)", &mut cfg.target.title_contains, "any");
        labeled_text(ui, "Class name (optional)", &mut cfg.target.class_name, "any");
        if flat_button(ui, if st.window_list_open { "Hide window list" } else { "Pick window..." }) {
            st.window_list_open = !st.window_list_open;
            if st.window_list_open {
                shared.send(Cmd::ListWindows);
            }
        }
        if st.window_list_open {
            card(ui, |ui| {
                if small_button(ui, "Refresh list") {
                    shared.send(Cmd::ListWindows);
                }
                egui::ScrollArea::vertical().max_height(150.0).id_salt("winlist").show(ui, |ui| {
                    for w in &status.windows {
                        let title: String = w.title.chars().take(34).collect();
                        let resp = ui.selectable_label(false, RichText::new(format!("{}  -  {}", w.exe, title)).size(11.5));
                        if resp.on_hover_text(format!("class: {}\npid: {}", w.class, w.pid)).clicked() {
                            cfg.target.process = w.exe.clone();
                        }
                    }
                    if status.windows.is_empty() {
                        muted(ui, "No windows listed yet.");
                    }
                });
            });
        }

        section(ui, "Geometry");
        preset_control(ui, cfg);
        let (mut w, mut h) = (cfg.geometry.width, cfg.geometry.height);
        let (ew, eh) = cfg.geometry.effective_size();
        if cfg.geometry.preset != Preset::Custom {
            (w, h) = (ew, eh);
        }
        let c1 = drag(ui, "Width", &mut w, 200..=16384, " px");
        let c2 = drag(ui, "Height", &mut h, 200..=16384, " px");
        if c1 || c2 {
            cfg.geometry.width = w;
            cfg.geometry.height = h;
            cfg.geometry.preset = Preset::Custom;
        }
        toggle_row(ui, "Center on monitor", "", &mut cfg.geometry.center);
        ui.add_enabled_ui(!cfg.geometry.center, |ui| {
            drag(ui, "X", &mut cfg.geometry.x, -32768..=32768, " px");
            drag(ui, "Y", &mut cfg.geometry.y, -32768..=32768, " px");
        });
        muted(ui, "Monitor");
        let mut m = cfg.geometry.monitor;
        segmented(ui, &mut m, &[(MonitorChoice::Gfn, "GFN'S"), (MonitorChoice::Primary, "PRIMARY"), (MonitorChoice::Index, "INDEX")]);
        cfg.geometry.monitor = m;
        if m == MonitorChoice::Index {
            drag(ui, "Monitor number (0 = leftmost)", &mut cfg.geometry.monitor_index, 0..=32, "");
        }

        section(ui, "Behavior");
        card(ui, |ui| {
            toggle_row(ui, "Always on top", "", &mut cfg.window.always_on_top);
            toggle_row(ui, "Keep on screen", "Clamp to the monitor", &mut cfg.window.clamp_to_desktop);
            toggle_row(ui, "Remember position", "Moveable mode", &mut cfg.window.remember_geometry);
        });

        section(ui, "Auto mode");
        card(ui, |ui| {
            toggle_row(ui, "Enabled", "", &mut cfg.auto.enabled);
            drag(ui, "Delay", &mut cfg.auto.delay_ms, 0..=60000, " ms");
            drag(ui, "Loop guard: max undo count", &mut cfg.auto.fight_max, 2..=100, "");
            drag(ui, "...within", &mut cfg.auto.fight_window_secs, 1..=120, " s");
            drag(ui, "Back off for", &mut cfg.auto.fight_backoff_secs, 1..=3600, " s");
        });

        section(ui, "Application");
        card(ui, |ui| {
            let mut sw = cfg.app.start_with_windows;
            toggle_row(ui, "Start with Windows", "", &mut sw);
            cfg.app.start_with_windows = sw;
            toggle_row(ui, "Start minimized to tray", "", &mut cfg.app.start_minimized);
            toggle_row(ui, "Minimize button hides to tray", "", &mut cfg.app.minimize_to_tray);
            toggle_row(ui, "Close button hides to tray", "", &mut cfg.app.close_to_tray);
        });

        section(ui, "Debug");
        card(ui, |ui| {
            toggle_row(ui, "Console window", "Live log in a terminal", &mut cfg.debug.console);
            toggle_row(ui, "Write log file", "gfn-windower.log", &mut cfg.debug.file_log);
        });
        ui.add_space(4.0);
        muted(ui, &format!("Settings: {}", shared.store.path.display()));
        if flat_button(ui, "Open settings file") {
            win::open_file(&shared.store.path);
        }
        if !shared.elevated && flat_button(ui, "Restart as administrator") {
            app::restart_as_admin(shared);
        }
        if flat_button(ui, "Exit GFN Windower") {
            app::quit(shared);
        }
        ui.add_space(12.0);
    });
}

fn log_page(ui: &mut Ui, shared: &Arc<Shared>) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if small_button(ui, "Dump target info") {
            shared.send(Cmd::DumpTarget);
        }
        if small_button(ui, "Rescan") {
            shared.send(Cmd::Rescan);
        }
        if small_button(ui, "Clear") {
            log::clear();
        }
    });
    let lines = log::snapshot();
    egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for l in lines {
            ui.label(RichText::new(l).monospace().size(10.5).color(MUTED));
        }
    });
}
