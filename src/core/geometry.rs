//! Pure-ish geometry planning: where should the window go and with what style.

use crate::config::{Config, Mode, MonitorChoice};
use crate::win::monitor::{self, MonInfo};
use crate::win::window::{self, SavedWindow, ZOrder};
use windows::Win32::Foundation::RECT;

const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_MINIMIZEBOX: u32 = 0x0002_0000;
const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
const WS_MAXIMIZE: u32 = 0x0100_0000;

pub struct Plan {
    /// Outer window rectangle in physical pixels.
    pub rect: RECT,
    pub style: u32,
    pub z: ZOrder,
}

fn pick_monitor(cfg: &Config, saved: &SavedWindow, warnings: &mut Vec<String>) -> Option<MonInfo> {
    match cfg.geometry.monitor {
        // Use the monitor the window was on *before* we touched it, so re-applying
        // never "drifts" to the monitor our own rectangle happens to overlap most.
        MonitorChoice::Gfn => monitor::from_rect(&saved.rect),
        MonitorChoice::Primary => monitor::primary(),
        MonitorChoice::Index => {
            let list = monitor::list();
            match list.get(cfg.geometry.monitor_index.max(0) as usize) {
                Some(m) => Some(*m),
                None => {
                    warnings.push(format!(
                        "monitor index {} does not exist ({} found); using primary",
                        cfg.geometry.monitor_index,
                        list.len()
                    ));
                    monitor::primary()
                }
            }
        }
    }
}

pub fn plan(cfg: &Config, saved: &SavedWindow, h: isize, warnings: &mut Vec<String>) -> Plan {
    let style = match cfg.window.mode {
        Mode::Fixed => saved.style & !WS_MAXIMIZE,
        Mode::Moveable => {
            (saved.style | window::WS_CAPTION_BITS | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)
                & !WS_MAXIMIZE
        }
    };
    let ex = window::ex_style(h);
    let dpi = window::dpi(h);
    let mon = pick_monitor(cfg, saved, warnings);

    let r = &cfg.remembered;
    let use_remembered = cfg.window.mode == Mode::Moveable && cfg.window.remember_geometry && r.valid;
    let (cw, ch) = if use_remembered { (r.width, r.height) } else { cfg.geometry.effective_size() };
    let (mut w, mut hgt) = window::outer_size_for_client(cw, ch, style, ex, dpi);

    let (mut x, mut y) = if use_remembered {
        (r.x, r.y)
    } else if cfg.geometry.center {
        match mon {
            Some(m) => (
                m.work.left + ((m.work.right - m.work.left) - w) / 2,
                m.work.top + ((m.work.bottom - m.work.top) - hgt) / 2,
            ),
            None => (cfg.geometry.x, cfg.geometry.y),
        }
    } else {
        (cfg.geometry.x, cfg.geometry.y)
    };

    if cfg.window.clamp_to_desktop {
        let probe = RECT { left: x, top: y, right: x + w, bottom: y + hgt };
        if let Some(m) = monitor::from_rect(&probe).or(mon) {
            let (mw, mh) = (m.rect.right - m.rect.left, m.rect.bottom - m.rect.top);
            w = w.min(mw);
            hgt = hgt.min(mh);
            x = x.clamp(m.rect.left, m.rect.right - w);
            y = y.clamp(m.rect.top, m.rect.bottom - hgt);
        }
    }

    let z = if cfg.window.always_on_top { ZOrder::Topmost } else { ZOrder::NotTopmost };
    Plan { rect: RECT { left: x, top: y, right: x + w, bottom: y + hgt }, style, z }
}
