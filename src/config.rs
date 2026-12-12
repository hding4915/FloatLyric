//! `config.toml`: hotkeys, appearance and window position. Pure parsing and formatting;
//! reading, watching and writing the file is the shell's job.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Hide the Lyric Bar while the player is paused (it always hides when the player closes).
    pub hide_when_paused: bool,
    /// Follow any media player's SMTC session (Spotify still first), not only Spotify's. A config.toml
    /// without the key (written before it existed) keeps Spotify only, so upgrading changes nothing;
    /// a new install writes the default, on.
    #[serde(default)]
    pub any_player: bool,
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
    /// Whisper model name (or Hugging Face repo ID) passed to the Lyric Extractor via `--model`.
    pub lyric_extractor_model: String,
    /// Compute device passed to the Lyric Extractor via `--device`.
    pub lyric_extractor_device: ExtractorDevice,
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
    /// Highlight the current line word by word when it has Word Timing (off: whole line, files keep tags).
    pub word_highlight: bool,
    /// Search NetEase Cloud Music's unofficial API when LRCLIB has no Synced Lyrics.
    pub netease_lyrics: bool,
    /// Ask NetEase Cloud Music's unofficial API for word-timed lyrics for every track, before LRCLIB.
    pub netease_word_timing: bool,
    /// Tap Sync undo rewinds the player to a second before the line before the undone one.
    pub tap_undo_rewinds: bool,
    /// Entering Tap Sync rewinds the player to the start of the track.
    pub tap_sync_from_start: bool,
    /// Check GitHub Releases for a newer version on startup.
    pub check_updates: bool,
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

/// Compute device for the Lyric Extractor. Unknown values fall back to `Auto`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtractorDevice {
    Cuda,
    Cpu,
    #[default]
    #[serde(other)]
    Auto,
}

impl ExtractorDevice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Cuda => "cuda",
            Self::Cpu => "cpu",
        }
    }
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
            any_player: true,
            font: "Segoe UI".into(),
            font_size: 28.0,
            color: "#FFFFFF".into(),
            background_opacity: 0.62,
            width: 640.0,
            max_lines: 3,
            lyric_extractor: None,
            lyric_extractor_model: "large-v3".into(),
            lyric_extractor_device: ExtractorDevice::Auto,
            position: None,
            lyrics_folder: None,
            theme: Theme::System,
            language: Language::System,
            traditional_chinese: true,
            word_highlight: true,
            netease_lyrics: false,
            netease_word_timing: false,
            tap_undo_rewinds: true,
            tap_sync_from_start: false,
            check_updates: true,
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

impl Hotkeys {
    /// Every hotkey, in `[hotkeys]` order; "" is off.
    pub fn all(&self) -> [&str; 8] {
        [&self.show_hide, &self.lock_unlock, &self.lyrics_earlier, &self.lyrics_later, &self.next_candidate, &self.tap_sync, &self.tap_next, &self.tap_undo].map(String::as_str)
    }

    /// The hotkey at `i` in `all` order.
    pub fn get_mut(&mut self, i: usize) -> &mut String {
        [&mut self.show_hide, &mut self.lock_unlock, &mut self.lyrics_earlier, &mut self.lyrics_later, &mut self.next_candidate, &mut self.tap_sync, &mut self.tap_next, &mut self.tap_undo]
            .into_iter()
            .nth(i)
            .expect("8 hotkeys")
    }

    /// Which other hotkey (index in `all`) already has the same keys as `combo`.
    pub fn used_by(&self, combo: &str, except: usize) -> Option<usize> {
        let keys = parse_hotkey(combo).ok()?;
        self.all().iter().enumerate().position(|(i, c)| i != except && parse_hotkey(c).ok() == Some(keys))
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
        if c.lyric_extractor_model.trim().is_empty() {
            return Err("lyric_extractor_model must not be empty".into());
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
            if !combo.is_empty() {
                parse_hotkey(combo)?; // empty: the hotkey is off
            }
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

/// The inverse of `parse_hotkey`: `"Ctrl+Alt+L"`, or `None` for keys a hotkey can't use.
pub fn format_hotkey(mods: u32, vk: u32) -> Option<String> {
    let key = match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => return None,
    };
    let names = [(0x2, "Ctrl"), (0x1, "Alt"), (0x4, "Shift"), (0x8, "Win")];
    let mut parts: Vec<&str> = names.iter().filter(|(m, _)| mods & m != 0).map(|(_, n)| *n).collect();
    if parts.is_empty() {
        return None;
    }
    parts.push(&key);
    Some(parts.join("+"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        // any_player: a file without the key predates it, so it keeps Spotify only.
        assert_eq!(Config::parse(""), Ok(Config { any_player: false, ..Config::default() }));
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
            "lyric_extractor_model = \"\"",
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
        let c = Config {
            font_size: 34.0,
            width: 812.5,
            max_lines: 5,
            lyric_extractor: Some(r"C:\Tools\extractor.exe".into()),
            lyric_extractor_model: "large-v3-turbo".into(),
            lyric_extractor_device: ExtractorDevice::Cpu,
            position: Some(Position { x: 960, y: -20 }),
            lyrics_folder: Some(r"D:\Music\歌詞".into()),
            ..Config::default()
        };
        assert_eq!(Config::parse(&c.to_toml()), Ok(c));
    }

    #[test]
    fn extractor_device_defaults_and_unknown_falls_back_to_auto() {
        assert_eq!(Config::default().lyric_extractor_model, "large-v3");
        assert_eq!(Config::default().lyric_extractor_device, ExtractorDevice::Auto);
        assert_eq!(Config::parse("lyric_extractor_device = \"cuda\"").unwrap().lyric_extractor_device, ExtractorDevice::Cuda);
        assert_eq!(Config::parse("lyric_extractor_device = \"cpu\"").unwrap().lyric_extractor_device, ExtractorDevice::Cpu);
        assert_eq!(Config::parse("lyric_extractor_device = \"tpu\"").unwrap().lyric_extractor_device, ExtractorDevice::Auto);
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
        assert!(c.traditional_chinese && !c.netease_lyrics && !c.netease_word_timing && c.tap_undo_rewinds && !c.tap_sync_from_start && c.check_updates);
        let c = Config::parse("theme = \"dark\"
language = \"zh-TW\"
traditional_chinese = false
netease_lyrics = true
check_updates = false").unwrap();
        assert_eq!((c.theme, c.language, c.traditional_chinese, c.netease_lyrics, c.check_updates), (Theme::Dark, Language::ZhTw, false, true, false));
        assert_eq!(Config::parse("theme = \"light\"
language = \"en\"").map(|c| (c.theme, c.language)), Ok((Theme::Light, Language::En)));
        let c = Config::parse("theme = \"purple\"
language = \"fr\"").unwrap();
        assert_eq!((c.theme, c.language), (Theme::System, Language::System), "unknown values follow Windows");
        let c = Config { theme: Theme::Dark, language: Language::En, tap_sync_from_start: true, ..Config::default() };
        assert_eq!(Config::parse(&c.to_toml()), Ok(c));
    }

    #[test]
    fn any_player_is_on_for_new_installs_and_off_for_configs_from_before_it() {
        assert!(Config::default().any_player, "a new install writes the default");
        assert!(!Config::parse("hide_when_paused = true").unwrap().any_player, "an older config.toml keeps Spotify only");
        assert!(Config::parse("any_player = true").unwrap().any_player);
        assert!(Config::parse(&Config::default().to_toml()).unwrap().any_player, "the written default survives a reload");
    }

    #[test]
    fn netease_word_timing_defaults_to_off_and_persists() {
        assert!(!Config::default().netease_word_timing, "off for new installs");
        assert!(!Config::parse("hide_when_paused = true").unwrap().netease_word_timing, "off for existing configs");
        let on = Config { netease_word_timing: true, ..Config::default() };
        assert!(Config::parse(&on.to_toml()).unwrap().netease_word_timing, "survives a reload");
    }

    #[test]
    fn word_highlight_defaults_to_on_and_persists() {
        assert!(Config::default().word_highlight, "on for new installs");
        assert!(Config::parse("hide_when_paused = true").unwrap().word_highlight, "on for existing configs");
        let off = Config { word_highlight: false, ..Config::default() };
        assert!(!Config::parse(&off.to_toml()).unwrap().word_highlight, "survives a reload");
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
    fn recorded_combos_round_trip_through_parse_hotkey() {
        for combo in ["Ctrl+Alt+L", "Shift+Win+F12", "Ctrl+Alt+Shift+Win+0", "Alt+Z"] {
            let (mods, vk) = parse_hotkey(combo).unwrap();
            assert_eq!(format_hotkey(mods, vk).as_deref(), Some(combo));
        }
        assert_eq!(format_hotkey(0x2, 0x20), None, "Space isn't a hotkey key");
        assert_eq!(format_hotkey(0, 0x41), None, "needs a modifier");
    }

    #[test]
    fn a_cleared_hotkey_is_off_and_duplicates_are_found_by_keys_not_spelling() {
        let c = Config::parse("[hotkeys]
tap_undo = \"\"").unwrap();
        assert_eq!(c.hotkeys.tap_undo, "");
        let h = Hotkeys::default();
        assert_eq!(h.used_by("alt + ctrl + h", 7), Some(0), "show_hide has it");
        assert_eq!(h.used_by("Ctrl+Alt+H", 0), None, "its own row doesn't count");
        assert_eq!(h.used_by("Ctrl+Alt+Q", 7), None);
        let mut h = h;
        *h.get_mut(7) = "Win+F9".into();
        assert_eq!(h.tap_undo, "Win+F9");
        assert_eq!(h.all()[7], "Win+F9");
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
