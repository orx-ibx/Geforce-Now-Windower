//! Procedural icon: a dark rounded square with a green "window" glyph.
//!
//! This file is shared by `build.rs` (to write the .ico embedded into the EXE)
//! and by the application itself (tray icon + window icon), so no binary
//! asset has to be checked in and the two can never drift apart.
#![allow(dead_code)]

const BG: [f32; 3] = [14.0, 14.0, 14.0];
const GREEN: [f32; 3] = [118.0, 185.0, 0.0];

/// Signed distance to a rounded rectangle (negative inside), in pixels.
fn sd_round_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hw + r;
    let qy = (py - cy).abs() - hh + r;
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// Anti-aliased coverage (0..1) from a signed distance.
fn cover(sd: f32) -> f32 {
    (0.5 - sd).clamp(0.0, 1.0)
}

fn blend(dst: &mut [f32; 4], color: [f32; 3], a: f32) {
    let out_a = a + dst[3] * (1.0 - a);
    if out_a <= 0.0 {
        return;
    }
    for i in 0..3 {
        dst[i] = (color[i] * a + dst[i] * dst[3] * (1.0 - a)) / out_a;
    }
    dst[3] = out_a;
}

/// Returns `size * size * 4` bytes of straight (non-premultiplied) RGBA.
pub fn rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let mut px_rgba = [0.0f32; 4];
            // Background tile.
            let bg = cover(sd_round_rect(px, py, s / 2.0, s / 2.0, s / 2.0, s / 2.0, s * 0.22));
            blend(&mut px_rgba, BG, bg);
            // Window frame: outer rounded rect minus inner rect.
            let outer = sd_round_rect(px, py, s / 2.0, s / 2.0, s * 0.33, s * 0.28, s * 0.06);
            let inner = sd_round_rect(px, py, s / 2.0, s * 0.55, s * 0.33 - s * 0.07, s * 0.28 - s * 0.10, s * 0.02);
            let frame = (cover(outer) - cover(inner)).max(0.0);
            // Title bar stripe.
            let bar = cover(sd_round_rect(px, py, s / 2.0, s * 0.30, s * 0.33, s * 0.035, 0.0)) * cover(outer);
            blend(&mut px_rgba, GREEN, frame.max(bar) * bg);
            out.extend_from_slice(&[
                px_rgba[0].round() as u8,
                px_rgba[1].round() as u8,
                px_rgba[2].round() as u8,
                (px_rgba[3] * 255.0).round() as u8,
            ]);
        }
    }
    out
}

/// Builds a multi-size .ico file using uncompressed 32-bit BMP frames
/// (understood by every Windows version and by `rc.exe`).
pub fn ico_bytes(sizes: &[u32]) -> Vec<u8> {
    let mut frames: Vec<Vec<u8>> = Vec::new();
    for &sz in sizes {
        let rgba = rgba(sz);
        let mut f = Vec::new();
        f.extend_from_slice(&40u32.to_le_bytes()); // BITMAPINFOHEADER
        f.extend_from_slice(&(sz as i32).to_le_bytes());
        f.extend_from_slice(&((sz * 2) as i32).to_le_bytes()); // height includes AND mask
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&32u16.to_le_bytes());
        f.extend_from_slice(&[0u8; 24]);
        for row in (0..sz).rev() {
            for col in 0..sz {
                let i = ((row * sz + col) * 4) as usize;
                f.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
            }
        }
        let mask_row = (sz.div_ceil(32) * 4) as usize;
        f.extend(std::iter::repeat_n(0u8, mask_row * sz as usize));
        frames.push(f);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (i, &sz) in sizes.iter().enumerate() {
        let b = if sz >= 256 { 0 } else { sz as u8 };
        out.extend_from_slice(&[b, b, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(frames[i].len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += frames[i].len() as u32;
    }
    for f in frames {
        out.extend_from_slice(&f);
    }
    out
}
