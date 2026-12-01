//! Settings: typed config, `settings.toml` location, comment-preserving save,
//! atomic writes, and tolerant loading. Nothing here panics on bad input.

use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

pub const DEFAULT_TOML: &str = include_str!("../settings.example.toml");
pub const FILE_NAME: &str = "settings.toml";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Fixed,
    Moveable,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Preset {
    #[default]
    #[serde(rename = "720p")]
    P720,
    #[serde(rename = "1080p")]
    P1080,
    #[serde(rename = "1440p")]
    P1440,
    #[serde(rename = "custom")]
    Custom,
}

impl Preset {
    pub const ALL: [Preset; 4] = [Preset::P720, Preset::P1080, Preset::P1440, Preset::Custom];
    pub fn label(self) -> &'static str {
        match self {
            Preset::P720 => "720p",
            Preset::P1080 => "1080p",
            Preset::P1440 => "1440p",
            Preset::Custom => "Custom",
        }
    }
    pub fn size(self) -> Option<(i32, i32)> {
        match self {
            Preset::P720 => Some((1280, 720)),
            Preset::P1080 => Some((1920, 1080)),
            Preset::P1440 => Some((2560, 1440)),
            Preset::Custom => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum MonitorChoice {
    #[default]
    Gfn,
    Primary,
    Index,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct AppCfg {
    pub start_with_windows: bool,
    pub start_minimized: bool,
    pub minimize_to_tray: bool,
    pub close_to_tray: bool,
}
impl Default for AppCfg {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            start_minimized: false,
            minimize_to_tray: true,
            close_to_tray: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct HotkeyCfg {
    pub combo: String,
}
impl Default for HotkeyCfg {
    fn default() -> Self {
        Self {
            combo: "Ctrl+Shift+G".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct TargetCfg {
    pub process: String,
    pub title_contains: String,
    pub class_name: String,
}
impl Default for TargetCfg {
    fn default() -> Self {
        Self {
            process: "GeForceNOW.exe".into(),
            title_contains: String::new(),
            class_name: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct WindowCfg {
    pub mode: Mode,
    pub always_on_top: bool,
    pub clamp_to_desktop: bool,
    pub remember_geometry: bool,
}
impl Default for WindowCfg {
    fn default() -> Self {
        Self {
            mode: Mode::Fixed,
            always_on_top: false,
            clamp_to_desktop: true,
            remember_geometry: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct GeometryCfg {
    pub preset: Preset,
    pub width: i32,
    pub height: i32,
    pub center: bool,
    pub x: i32,
    pub y: i32,
    pub monitor: MonitorChoice,
    pub monitor_index: i32,
}
impl Default for GeometryCfg {
    fn default() -> Self {
        Self {
            preset: Preset::P720,
            width: 1280,
            height: 720,
            center: true,
            x: 100,
            y: 100,
            monitor: MonitorChoice::Gfn,
            monitor_index: 0,
        }
    }
}
impl GeometryCfg {
    /// Client size actually used (a preset overrides width/height).
    pub fn effective_size(&self) -> (i32, i32) {
        self.preset.size().unwrap_or((self.width, self.height))
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct AutoCfg {
    pub enabled: bool,
    pub delay_ms: u32,
    pub fight_max: u32,
    pub fight_window_secs: u32,
    pub fight_backoff_secs: u32,
}
impl Default for AutoCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            delay_ms: 0,
            fight_max: 6,
            fight_window_secs: 5,
            fight_backoff_secs: 30,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct DebugCfg {
    pub console: bool,
    pub file_log: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct RememberedCfg {
    pub valid: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}
impl Default for RememberedCfg {
    fn default() -> Self {
        Self {
            valid: false,
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Config {
    pub app: AppCfg,
    pub hotkey: HotkeyCfg,
    pub target: TargetCfg,
    pub window: WindowCfg,
    pub geometry: GeometryCfg,
    pub auto: AutoCfg,
    pub debug: DebugCfg,
    pub remembered: RememberedCfg,
}

impl Config {
    /// Clamp values into sane ranges so later code never sees nonsense.
    pub fn sanitize(&mut self) {
        let g = &mut self.geometry;
        g.width = g.width.clamp(200, 16384);
        g.height = g.height.clamp(200, 16384);
        g.x = g.x.clamp(-32768, 32768);
        g.y = g.y.clamp(-32768, 32768);
        g.monitor_index = g.monitor_index.clamp(0, 32);
        let r = &mut self.remembered;
        r.width = r.width.clamp(200, 16384);
        r.height = r.height.clamp(200, 16384);
        let a = &mut self.auto;
        a.delay_ms = a.delay_ms.min(60_000);
        a.fight_max = a.fight_max.clamp(2, 100);
        a.fight_window_secs = a.fight_window_secs.clamp(1, 120);
        a.fight_backoff_secs = a.fight_backoff_secs.clamp(1, 3600);
        self.target.process = self.target.process.trim().to_string();
        self.hotkey.combo = self.hotkey.combo.trim().to_string();
    }
}

/// Parse and sanitize a settings document.
pub fn parse(text: &str) -> Result<Config, String> {
    let mut cfg: Config = toml_edit::de::from_str(text).map_err(|e| e.to_string())?;
    cfg.sanitize();
    Ok(cfg)
}

fn hash_str(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// Where the settings file lives and why.
pub fn resolve_path() -> (PathBuf, Option<String>) {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    if let Some(dir) = exe_dir {
        if dir_writable(&dir) {
            return (dir.join(FILE_NAME), None);
        }
        // Fallback: the EXE folder is read-only (e.g. Program Files).
        if let Some(base) = std::env::var_os("LOCALAPPDATA") {
            let fb = PathBuf::from(base).join("GFNWindower");
            if std::fs::create_dir_all(&fb).is_ok() && dir_writable(&fb) {
                let note = format!(
                    "The EXE folder is not writable, so settings are stored in {}",
                    fb.display()
                );
                return (fb.join(FILE_NAME), Some(note));
            }
        }
        return (
            dir.join(FILE_NAME),
            Some("No writable settings location found; changes will not be saved.".into()),
        );
    }
    (
        PathBuf::from(FILE_NAME),
        Some("Could not locate the EXE folder; using the working directory.".into()),
    )
}

fn dir_writable(dir: &Path) -> bool {
    let probe = dir.join(".gfnw_write_test");
    let ok = std::fs::write(&probe, b"x").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// Runtime settings holder shared between the GUI, the core and the file watcher.
pub struct ConfigStore {
    pub path: PathBuf,
    pub location_note: Option<String>,
    cfg: RwLock<Config>,
    last_written_hash: Mutex<u64>,
    /// Last load error (None = file OK).
    pub error: Mutex<Option<String>>,
}

impl ConfigStore {
    /// Loads settings; creates a commented default file on first run.
    pub fn load(path: PathBuf, location_note: Option<String>) -> Self {
        let store = Self {
            path,
            location_note,
            cfg: RwLock::new(Config::default()),
            last_written_hash: Mutex::new(0),
            error: Mutex::new(None),
        };
        match std::fs::read_to_string(&store.path) {
            Ok(text) => {
                store.apply_text(&text);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Err(e) = store.write_atomic(DEFAULT_TOML) {
                    store.set_error(Some(format!("Could not create settings file: {e}")));
                }
            }
            Err(e) => store.set_error(Some(format!("Could not read settings file: {e}"))),
        }
        store
    }

    fn set_error(&self, e: Option<String>) {
        if let Ok(mut g) = self.error.lock() {
            *g = e;
        }
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|g| g.clone())
    }

    pub fn get(&self) -> Config {
        self.cfg.read().map(|c| c.clone()).unwrap_or_default()
    }

    /// Replace the in-memory config. Returns true if it changed.
    pub fn set(&self, mut new: Config) -> bool {
        new.sanitize();
        match self.cfg.write() {
            Ok(mut c) => {
                if *c == new {
                    false
                } else {
                    *c = new;
                    true
                }
            }
            Err(_) => false,
        }
    }

    /// Apply file text: on success replace config, on failure keep the last good
    /// config, back the bad file up and record the error. Returns true if the config changed.
    fn apply_text(&self, text: &str) -> bool {
        match parse(text) {
            Ok(cfg) => {
                self.set_error(None);
                self.set(cfg)
            }
            Err(e) => {
                let bad = self.path.with_file_name(format!("{FILE_NAME}.bad"));
                let _ = std::fs::write(&bad, text);
                self.set_error(Some(format!(
                    "settings.toml is invalid (kept previous settings): {e}"
                )));
                false
            }
        }
    }

    /// Reload from disk after a change notification. Returns Some(changed) if
    /// the file was actually read, None if it was our own write / unreadable.
    pub fn reload_from_disk(&self) -> Option<bool> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        let h = hash_str(&text);
        if self
            .last_written_hash
            .lock()
            .map(|g| *g == h)
            .unwrap_or(false)
        {
            return None; // our own write
        }
        if let Ok(mut g) = self.last_written_hash.lock() {
            *g = h;
        }
        Some(self.apply_text(&text))
    }

    /// Merge the current config into the existing file (keeping comments and
    /// unknown keys) and write it atomically.
    pub fn save(&self) -> Result<(), String> {
        let cfg = self.get();
        let existing = std::fs::read_to_string(&self.path).unwrap_or_default();
        let mut doc: toml_edit::DocumentMut = existing
            .parse()
            .or_else(|_| DEFAULT_TOML.parse())
            .map_err(|e: toml_edit::TomlError| e.to_string())?;
        let fresh = toml_edit::ser::to_document(&cfg).map_err(|e| e.to_string())?;
        merge_table(doc.as_table_mut(), fresh.as_table());
        self.write_atomic(&doc.to_string())
            .map_err(|e| e.to_string())
    }

    fn write_atomic(&self, text: &str) -> std::io::Result<()> {
        if let Ok(mut g) = self.last_written_hash.lock() {
            *g = hash_str(text);
        }
        let tmp = self.path.with_file_name(format!("{FILE_NAME}.tmp"));
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &self.path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }
}

/// Copy values from `src` into `dst`, keeping `dst`'s comments/formatting.
/// (`toml_edit`'s serializer emits sections as inline tables, so both sides are
/// handled through `TableLike`.)
fn merge_table(dst: &mut dyn toml_edit::TableLike, src: &dyn toml_edit::TableLike) {
    for (key, item) in src.iter() {
        if let Some(src_t) = item.as_table_like() {
            if !dst.get(key).is_some_and(|i| i.is_table_like()) {
                dst.insert(key, toml_edit::Item::Table(toml_edit::Table::new()));
            }
            if let Some(d) = dst.get_mut(key).and_then(|i| i.as_table_like_mut()) {
                merge_table(d, src_t);
            }
        } else if let toml_edit::Item::Value(v) = item {
            let mut v = v.clone();
            // Overwrite in place: `insert` would replace the key too and drop the
            // comment lines that precede it (those live in the key's decor).
            if let Some(slot) = dst.get_mut(key) {
                if let Some(old) = slot.as_value() {
                    *v.decor_mut() = old.decor().clone(); // keep trailing inline comment
                }
                *slot = toml_edit::Item::Value(v);
            } else {
                dst.insert(key, toml_edit::Item::Value(v));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_matches_default_config() {
        assert_eq!(
            parse(DEFAULT_TOML).expect("default parses"),
            Config::default()
        );
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        assert!(parse("this is = = not toml").is_err());
        assert!(parse("[geometry]\nwidth = \"abc\"").is_err());
    }

    #[test]
    fn unknown_and_missing_keys_are_fine() {
        let c = parse("[foo]\nbar=1\n[auto]\nenabled = true\nmystery = 3").expect("parses");
        assert!(c.auto.enabled);
        assert_eq!(c.auto.delay_ms, AutoCfg::default().delay_ms);
    }

    #[test]
    fn save_preserves_comments() {
        let mut doc: toml_edit::DocumentMut = DEFAULT_TOML.parse().expect("parse");
        let mut cfg = Config::default();
        cfg.auto.enabled = true;
        let fresh = toml_edit::ser::to_document(&cfg).expect("ser");
        merge_table(doc.as_table_mut(), fresh.as_table());
        let out = doc.to_string();
        assert!(out.contains("# Automatically window GFN"));
        assert!(out.contains("# Process name of the window to manage"));
        assert!(out.contains("enabled = true"));
        assert!(parse(&out).expect("reparse").auto.enabled);
    }
}
