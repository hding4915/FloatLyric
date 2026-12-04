//! `config.toml`: hotkeys, appearance and window position. Pure parsing and formatting;
//! reading, watching and writing the file is the shell's job.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Hide the Lyric Bar while Spotify is paused (it always hides when Spotify closes).
    pub hide_when_paused: bool,
    pub font: String,
    /// DIPs. The bar's height and width follow it. The mouse wheel changes it while Unlocked.
    pub font_size: f32,
    /// Text colour, `#RRGGBB`.
    pub color: String,
    /// 0.0 (none) to 1.0 (opaque).
    pub background_opacity: f32,
    /// The Lyric Bar's width in DIPs; longer lines wrap. Dragging its side handles while Unlocked changes it.
    pub width: f32,
    /// A lyric line wraps to at most this many lines; past it the last one ends with "…".
    pub max_lines: u32,
    /// The Lyric Extractor program. Unset: no "generate lyrics for this track" in the Menu.
    pub lyric_extractor: Option<PathBuf>,
    /// Where the Lyric Bar was dragged to: its top centre, in screen pixels. Unset: above the taskbar.
    pub position: Option<Position>,
    /// Where Local Lyrics live. Unset: `%APPDATA%\FloatLyric\lyrics`. Changed from the Menu.
    pub lyrics_folder: Option<std::path::PathBuf>,
    /// The Settings Window's theme: dark (style A), light (style B), or following Windows.
    pub theme: Theme,
    /// The language of the Settings Window, the Menu and FloatLyric's own messages.
    pub language: Language,
    /// Show Simplified Chinese lyrics and Track Info in Traditional Chinese (files keep the original).
    pub traditional_chinese: bool,
    /// Tap Sync undo rewinds Spotify to a second before the line before the undone one.
    pub tap_undo_rewinds: bool,
    /// Entering Tap Sync rewinds Spotify to the start of the track.
    pub tap_sync_from_start: bool,
    pub hotkeys: Hotkeys,
}

/// Unknown values fall back to `System` instead of rejecting the whole file.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
    #[default]
    #[serde(other)]
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "zh-TW")]
    ZhTw,
    #[serde(rename = "en")]
    En,
    #[default]
    #[serde(rename = "system", other)]
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hotkeys {
    pub show_hide: String,
    pub lock_unlock: String,
    /// Offset +0.5 s: every line of the current track shows 0.5 s sooner.
    pub lyrics_earlier: String,
    /// Offset −0.5 s: every line shows 0.5 s later.
    pub lyrics_later: String,
    pub next_candidate: String,
    /// Enter or leave Tap Sync.
    pub tap_sync: String,
    /// In Tap Sync: the marked line starts now.
    pub tap_next: String,
    /// In Tap Sync: take the last tap back.
    pub tap_undo: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hide_when_paused: false,
            font: "Segoe UI".into(),
            font_size: 28.0,
            color: "#FFFFFF".into(),
            background_opacity: 0.62,
            width: 640.0,
            max_lines: 3,
            lyric_extractor: None,
            position: None,
            lyrics_folder: None,
            theme: Theme::System,
            language: Language::System,
            traditional_chinese: true,
            tap_undo_rewinds: true,
            tap_sync_from_start: false,
            hotkeys: Hotkeys::default(),
        }
    }
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            show_hide: "Ctrl+Alt+H".into(),
            lock_unlock: "Ctrl+Alt+L".into(),
            lyrics_earlier: "Ctrl+Alt+Z".into(),
            lyrics_later: "Ctrl+Alt+X".into(),
            next_candidate: "Ctrl+Alt+N".into(),
            tap_sync: "Ctrl+Alt+T".into(),
            tap_next: "Ctrl+Alt+J".into(),
            tap_undo: "Ctrl+Alt+U".into(),
        }
    }
}

pub const MIN_FONT_SIZE: f32 = 8.0;
pub const MAX_FONT_SIZE: f32 = 120.0;
/// Narrower and a CJK line at the default font size wraps every few characters.
pub const MIN_WIDTH: f32 = 240.0;
pub const MAX_WIDTH: f32 = 4000.0;
pub const MAX_LINES: u32 = 10;

/// A dragged width, kept in range.
pub fn clamp_width(width: f32) -> f32 {
    width.clamp(MIN_WIDTH, MAX_WIDTH)
}

impl Config {
    /// Missing keys take their defaults. Anything invalid is an error, so the caller can keep
    /// the config it already has instead of crashing or silently resetting.
    pub fn parse(text: &str) -> Result<Self, String> {
        let c: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        if !(MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&c.font_size) {
            return Err(format!("font_size must be {MIN_FONT_SIZE}–{MAX_FONT_SIZE}"));
        }
        if !(MIN_WIDTH..=MAX_WIDTH).contains(&c.width) {
            return Err(format!("width must be {MIN_WIDTH}–{MAX_WIDTH}"));
        }
        if !(1..=MAX_LINES).contains(&c.max_lines) {
            return Err(format!("max_lines must be 1–{MAX_LINES}"));
        }
        if !(0.0..=1.0).contains(&c.background_opacity) {
            return Err("background_opacity must be 0.0–1.0".into());
        }
        if c.font.trim().is_empty() {
            return Err("font must not be empty".into());
        }
        c.rgb()?;
        for combo in [
            &c.hotkeys.show_hide,
            &c.hotkeys.lock_unlock,
            &c.hotkeys.lyrics_earlier,
            &c.hotkeys.lyrics_later,
            &c.hotkeys.next_candidate,
            &c.hotkeys.tap_sync,
            &c.hotkeys.tap_next,
            &c.hotkeys.tap_undo,
        ] {
            parse_hotkey(combo)?;
        }
        Ok(c)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("Config always serializes")
    }

    /// Text colour as 0.0–1.0 RGB.
    pub fn rgb(&self) -> Result<[f32; 3], String> {
        let bad = || format!("color must be #RRGGBB, got {:?}", self.color);
        let hex = self.color.strip_prefix('#').filter(|h| h.len() == 6).ok_or_else(bad)?;
        let n = u32::from_str_radix(hex, 16).map_err(|_| bad())?;
        Ok([16, 8, 0].map(|s| ((n >> s) & 0xFF) as f32 / 255.0))
    }

    /// `font_size` after `notches` mouse-wheel notches (positive grows), kept in range.
    pub fn wheel_font_size(&self, notches: i32) -> f32 {
        (self.font_size + 2.0 * notches as f32).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
    }
}

/// `"Ctrl+Alt+L"` → (`RegisterHotKey` modifier flags, virtual-key code).
/// Modifiers: Ctrl, Alt, Shift, Win. Keys: A–Z, 0–9, F1–F24.
pub fn parse_hotkey(s: &str) -> Result<(u32, u32), String> {
    let bad = || format!("hotkey {s:?} is not like \"Ctrl+Alt+L\"");
    let mut parts: Vec<&str> = s.split('+').map(str::trim).collect();
    let key = parts.pop().ok_or_else(bad)?.to_ascii_uppercase();
    let mut mods = 0;
    for m in parts {
        mods |= match m.to_ascii_lowercase().as_str() {
            "alt" => 0x1,
            "ctrl" | "control" => 0x2,
            "shift" => 0x4,
            "win" => 0x8,
            _ => return Err(bad()),
        };
    }
    let vk = match key.as_bytes() {
        [c @ (b'A'..=b'Z' | b'0'..=b'9')] => *c as u32,
        [b'F', ..] => match key[1..].parse::<u32>() {
            Ok(n @ 1..=24) => 0x6F + n, // VK_F1 = 0x70
            _ => return Err(bad()),
        },
        _ => return Err(bad()),
    };
    if mods == 0 {
        return Err(format!("hotkey {s:?} needs a modifier (Ctrl, Alt, Shift or Win)"));
    }
    Ok((mods, vk))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        assert_eq!(Config::parse(""), Ok(Config::default()));
    }

    #[test]
    fn missing_keys_take_defaults() {
        let c = Config::parse("hide_when_paused = true\n[hotkeys]\nshow_hide = \"Win+F9\"\n").unwrap();
        assert!(c.hide_when_paused);
        assert_eq!(c.font_size, 28.0);
        assert_eq!(c.hotkeys.show_hide, "Win+F9");
        assert_eq!(c.hotkeys.lock_unlock, "Ctrl+Alt+L");
        assert_eq!(c.hotkeys.lyrics_earlier, "Ctrl+Alt+Z");
    }

    #[test]
    fn invalid_values_are_errors_not_panics() {
        for bad in [
            "font_size = \"big\"",
            "font_size = 0",
            "font_size = 500",
            "background_opacity = 2.0",
            "color = \"white\"",
            "color = \"#GG0000\"",
            "font = \"\"",
            "[hotkeys]\nshow_hide = \"Ctrl+Alt+Nope\"",
            "[hotkeys]\nlock_unlock = \"L\"",
            "[hotkeys]\nlyrics_later = \"Ctrl+Alt+?\"",
            "[hotkeys]\ntap_next = \"Ctrl+Alt+Space\"",
            "fnot_size = 30", // typo
            "position = { x = 1 }",
            "width = 50",
            "width = 99999",
            "width = \"wide\"",
            "max_lines = 0",
            "max_lines = 11",
            "max_lines = -1",
            "this is not toml",
        ] {
            assert!(Config::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn round_trips_through_toml() {
        let c = Config { font_size: 34.0, width: 812.5, max_lines: 5, lyric_extractor: Some(r"C:\Tools\extractor.exe".into()), position: Some(Position { x: 960, y: -20 }), lyrics_folder: Some(r"D:\Music\歌詞".into()), ..Config::default() };
        assert_eq!(Config::parse(&c.to_toml()), Ok(c));
    }

    #[test]
    fn width_defaults_and_is_kept_in_range() {
        assert_eq!(Config::default().width, 640.0);
        assert_eq!(Config::parse("width = 900").unwrap().width, 900.0);
        assert_eq!(Config::parse(&format!("width = {MIN_WIDTH}")).unwrap().width, MIN_WIDTH);
        assert_eq!(clamp_width(10.0), MIN_WIDTH);
        assert_eq!(clamp_width(1e6), MAX_WIDTH);
        assert_eq!(clamp_width(500.0), 500.0);
    }

    #[test]
    fn max_lines_defaults_to_three() {
        assert_eq!(Config::default().max_lines, 3);
        assert_eq!(Config::parse("max_lines = 1").unwrap().max_lines, 1);
        assert_eq!(Config::parse("max_lines = 10").unwrap().max_lines, 10);
    }

    #[test]
    fn settings_window_keys_default_and_invalid_values_fall_back() {
        let c = Config::default();
        assert_eq!((c.theme, c.language), (Theme::System, Language::System));
        assert!(c.traditional_chinese && c.tap_undo_rewinds && !c.tap_sync_from_start);
        let c = Config::parse("theme = \"dark\"
language = \"zh-TW\"
traditional_chinese = false").unwrap();
        assert_eq!((c.theme, c.language, c.traditional_chinese), (Theme::Dark, Language::ZhTw, false));
        assert_eq!(Config::parse("theme = \"light\"
language = \"en\"").map(|c| (c.theme, c.language)), Ok((Theme::Light, Language::En)));
        let c = Config::parse("theme = \"purple\"
language = \"fr\"").unwrap();
        assert_eq!((c.theme, c.language), (Theme::System, Language::System), "unknown values follow Windows");
        let c = Config { theme: Theme::Dark, language: Language::En, tap_sync_from_start: true, ..Config::default() };
        assert_eq!(Config::parse(&c.to_toml()), Ok(c));
    }

    #[test]
    fn colour() {
        let c = Config { color: "#FF8000".into(), ..Config::default() };
        assert_eq!(c.rgb(), Ok([1.0, 128.0 / 255.0, 0.0]));
    }

    #[test]
    fn hotkeys() {
        assert_eq!(parse_hotkey("Ctrl+Alt+L"), Ok((0x3, 0x4C)));
        assert_eq!(parse_hotkey("win + shift + f12"), Ok((0xC, 0x7B)));
        assert_eq!(parse_hotkey("Alt+1"), Ok((0x1, 0x31)));
        assert!(parse_hotkey("Ctrl+F25").is_err());
        assert!(parse_hotkey("Ctrl+").is_err());
    }

    #[test]
    fn wheel_grows_and_shrinks_font_size_within_range() {
        let c = Config::default();
        assert_eq!(c.wheel_font_size(1), 30.0);
        assert_eq!(c.wheel_font_size(-3), 22.0);
        assert_eq!(c.wheel_font_size(-100), MIN_FONT_SIZE);
        assert_eq!(c.wheel_font_size(100), MAX_FONT_SIZE);
    }
}
