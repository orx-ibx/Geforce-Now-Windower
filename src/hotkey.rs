//! Hotkey description: parsing/formatting "Ctrl+Shift+Y" and mapping to Win32.

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;

/// Canonical key names (what we write to the file) and their virtual-key codes.
const KEYS: &[(&str, u32)] = &[
    ("Space", 0x20), ("Enter", 0x0D), ("Tab", 0x09), ("Backspace", 0x08),
    ("Insert", 0x2D), ("Delete", 0x2E), ("Home", 0x24), ("End", 0x23),
    ("PageUp", 0x21), ("PageDown", 0x22),
    ("Left", 0x25), ("Up", 0x26), ("Right", 0x27), ("Down", 0x28),
    ("Minus", 0xBD), ("Equals", 0xBB), ("Comma", 0xBC), ("Period", 0xBE),
    ("Slash", 0xBF), ("Backslash", 0xDC), ("Semicolon", 0xBA), ("Quote", 0xDE),
    ("Backtick", 0xC0), ("OpenBracket", 0xDB), ("CloseBracket", 0xDD),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeyDef {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u32,
}

fn vk_for_name(name: &str) -> Option<u32> {
    let n = name.trim();
    if n.len() == 1 {
        let c = n.chars().next()?.to_ascii_uppercase();
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            return Some(c as u32);
        }
    }
    let lower = n.to_ascii_lowercase();
    if let Some(num) = lower.strip_prefix('f') {
        if let Ok(k) = num.parse::<u32>() {
            if (1..=24).contains(&k) {
                return Some(0x6F + k);
            }
        }
    }
    let alias = match lower.as_str() {
        "esc" | "escape" => return Some(0x1B),
        "return" => "enter",
        "pgup" => "pageup",
        "pgdn" | "pgdown" => "pagedown",
        "arrowleft" => "left",
        "arrowright" => "right",
        "arrowup" => "up",
        "arrowdown" => "down",
        "del" => "delete",
        "ins" => "insert",
        other => other,
    };
    KEYS.iter().find(|(k, _)| k.eq_ignore_ascii_case(alias)).map(|(_, v)| *v)
}

fn name_for_vk(vk: u32) -> Option<String> {
    if (0x41..=0x5A).contains(&vk) || (0x30..=0x39).contains(&vk) {
        return char::from_u32(vk).map(|c| c.to_string());
    }
    if (0x70..=0x87).contains(&vk) {
        return Some(format!("F{}", vk - 0x6F));
    }
    KEYS.iter().find(|(_, v)| *v == vk).map(|(k, _)| (*k).to_string())
}

impl HotkeyDef {
    pub fn parse(s: &str) -> Result<Self, String> {
        let mut def = HotkeyDef { ctrl: false, alt: false, shift: false, win: false, vk: 0 };
        for part in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => def.ctrl = true,
                "alt" => def.alt = true,
                "shift" => def.shift = true,
                "win" | "super" | "meta" => def.win = true,
                _ => {
                    if def.vk != 0 {
                        return Err(format!("more than one main key in \"{s}\""));
                    }
                    def.vk = vk_for_name(part).ok_or_else(|| format!("unknown key \"{part}\""))?;
                }
            }
        }
        if def.vk == 0 {
            return Err("no main key".into());
        }
        let is_fkey = (0x70..=0x87).contains(&def.vk);
        if !(def.ctrl || def.alt || def.shift || def.win) && !is_fkey {
            return Err("add at least one modifier (Ctrl/Alt/Shift)".into());
        }
        Ok(def)
    }

    pub fn modifiers(&self) -> u32 {
        (if self.ctrl { MOD_CONTROL } else { 0 })
            | (if self.alt { MOD_ALT } else { 0 })
            | (if self.shift { MOD_SHIFT } else { 0 })
            | (if self.win { MOD_WIN } else { 0 })
    }

    /// Build from what egui reports while recording. Returns None for keys we cannot register.
    pub fn from_egui(mods: &eframe::egui::Modifiers, key: eframe::egui::Key) -> Option<Self> {
        let vk = vk_for_name(key.name())?;
        let def = HotkeyDef { ctrl: mods.ctrl || mods.command, alt: mods.alt, shift: mods.shift, win: false, vk };
        // Re-validate with the same rules as the file parser.
        HotkeyDef::parse(&def.to_string()).ok()
    }
}

impl std::fmt::Display for HotkeyDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts: Vec<String> = Vec::new();
        if self.ctrl { parts.push("Ctrl".into()); }
        if self.alt { parts.push("Alt".into()); }
        if self.shift { parts.push("Shift".into()); }
        if self.win { parts.push("Win".into()); }
        parts.push(name_for_vk(self.vk).unwrap_or_else(|| format!("VK{:#x}", self.vk)));
        write!(f, "{}", parts.join("+"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let d = HotkeyDef::parse("ctrl+shift+y").expect("parse");
        assert_eq!(d.to_string(), "Ctrl+Shift+Y");
        assert_eq!(d.modifiers(), MOD_CONTROL | MOD_SHIFT);
        assert!(HotkeyDef::parse("Y").is_err());
        assert!(HotkeyDef::parse("F9").is_ok());
        assert!(HotkeyDef::parse("Ctrl+").is_err());
    }
}
