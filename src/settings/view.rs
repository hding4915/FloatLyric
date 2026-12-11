//! What the Settings Window shows: the `View` the main loop hands it every tick.

use crate::config::Config;
use crate::core::Track;
use crate::i18n::S;
use crate::lrc::Lyrics;
use crate::update::Status as UpdateStatus;
use std::path::PathBuf;

/// What the Settings Window shows, from the main loop.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub config: Config,
    pub lyrics_folder: PathBuf,
    pub shown: bool,
    pub locked: bool,
    pub start_with_windows: bool,
    pub track: Option<Track>,
    /// The current track's lyrics, as found (Offset included).
    pub lyrics: Option<Lyrics>,
    /// Where they came from: "Local", "LRCLIB", "NetEase"; `None` if not known.
    pub source: Option<&'static str>,
    /// Index of the line being sung.
    pub sung: Option<usize>,
    /// In Tap Sync: the times tapped so far.
    pub taps: Option<Vec<i64>>,
    /// As the Menu: `None` hides "Generate lyrics", `Some(enabled)` shows it.
    pub can_generate: Option<bool>,
    pub extractor_models: ExtractorModels,
    pub hotkey_problem: Option<(usize, HotkeyProblem)>,
    pub update_status: UpdateStatus,
}

/// One Whisper model reported by `extractor --list-models`.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtractorModel {
    pub name: String,
    pub cached: bool,
}

/// State of the async `extractor --list-models` query for the configured `lyric_extractor`.
#[derive(Debug, Clone, PartialEq)]
pub enum ExtractorModels {
    Loading,
    Ready(Vec<ExtractorModel>),
    Unavailable,
}

/// Why a recorded hotkey wasn't saved.
#[derive(Debug, Clone, PartialEq)]
pub enum HotkeyProblem {
    /// Another app holds it (`RegisterHotKey` refused).
    Taken(String),
    /// FloatLyric's hotkey at this index already uses it.
    Duplicate(String, usize),
}

/// The hotkey rows, in `Hotkeys::all` order.
pub const HOTKEY_LABELS: [S; 8] = [S::HkShowHide, S::HkLock, S::HkEarlier, S::HkLater, S::HkNextCandidate, S::HkTapSync, S::HkTapNext, S::HkTapUndo];
