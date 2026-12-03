//! FloatLyric: feeds Spotify's Now Playing and lyrics through the core and draws the Lyric Bar.
// Release has no console window; quit from the Menu. Debug keeps it for eprintln! output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use floatlyric::bar::{self, Input, LyricBar};
use floatlyric::config::Config;
use floatlyric::core::{self, Core, Effect, Event, LyricSource, LyricStore, MediaSource};
use floatlyric::{folder::LyricsFolder, lrclib::Lrclib, smtc::Smtc, startup};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The Clock: Unix ms, the same epoch the SMTC adapter uses for `updated_at_ms`.
fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

fn main() -> windows::core::Result<()> {
    let config = ConfigFile::open(Path::new(&std::env::var("APPDATA").unwrap_or_default()).join("FloatLyric").join("config.toml"));
    let lyric_bar = LyricBar::new(&config.config)?;
    run(Smtc::new()?, Lrclib, lyric_bar, config);
    Ok(())
}

/// `config.toml`, applied on save: the main loop polls its modified time.
struct ConfigFile {
    path: PathBuf,
    config: Config,
    modified: Option<SystemTime>,
    /// False while the file on disk doesn't parse, so writing back can't overwrite the user's edit.
    writable: bool,
}

impl ConfigFile {
    fn open(path: PathBuf) -> Self {
        let mut file = Self { path, config: Config::default(), modified: None, writable: true };
        if file.path.exists() {
            file.reload();
        } else {
            file.save(); // a file to edit, with every key at its default
        }
        file
    }

    fn modified(&self) -> Option<SystemTime> {
        std::fs::metadata(&self.path).and_then(|m| m.modified()).ok()
    }

    /// True when the file changed on disk and parsed; an invalid file keeps the current config.
    fn reload(&mut self) -> bool {
        self.modified = self.modified();
        let parsed = std::fs::read_to_string(&self.path).map_err(|e| e.to_string()).and_then(|t| Config::parse(&t));
        self.writable = parsed.is_ok();
        match parsed {
            Ok(c) => self.config = c,
            Err(e) => eprintln!("{}: {e} (keeping the previous settings)", self.path.display()),
        }
        self.writable
    }

    fn changed_on_disk(&mut self) -> bool {
        self.modified() != self.modified && self.reload()
    }

    // shortcut: rewrites the whole file, dropping the user's comments; use toml_edit if that bites.
    fn save(&mut self) {
        if !self.writable {
            return;
        }
        let written = self.path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&self.path, self.config.to_toml()));
        match written {
            Ok(()) => self.modified = self.modified(),
            Err(e) => eprintln!("{}: not saved: {e}", self.path.display()),
        }
    }
}

/// The configured Lyrics Folder, or the default one.
fn lyrics_folder(config: &Config) -> LyricsFolder {
    match &config.lyrics_folder {
        Some(path) => LyricsFolder(path.clone()),
        None => LyricsFolder::default_location().expect("APPDATA is not set"),
    }
}

fn run<L>(media: impl MediaSource, source: L, mut lyric_bar: LyricBar, mut config: ConfigFile)
where
    L: LyricSource + Send + Sync + 'static,
{
    let source = Arc::new(source);
    let mut store = Arc::new(lyrics_folder(&config.config));
    let (tx, rx) = mpsc::channel();
    let mut core = Core::default();
    core.handle(Event::HideWhenPaused(config.config.hide_when_paused));
    lyric_bar.register_hotkeys(&config.config.hotkeys);
    let mut shown: Option<Option<String>> = None; // None until the first display is drawn, or after a style change
    loop {
        let mut restyle = config.changed_on_disk();
        let mut events = Vec::new();
        for input in bar::pump_messages() {
            match input {
                Input::ShowHideHotkey => {
                    core.handle(Event::ToggleShown);
                }
                Input::OffsetHotkey(delta_ms) => events.push(Event::ShiftOffset(delta_ms)),
                Input::NextCandidateHotkey => events.push(Event::NextCandidate),
                Input::LockUnlockHotkey => {
                    lyric_bar.set_locked(!lyric_bar.locked());
                    shown = None; // redraw the Unlocked outline
                }
                Input::Moved(p) => {
                    config.config.position = Some(p);
                    config.save();
                    restyle = true;
                }
                Input::Wheel(notches) => {
                    config.config.font_size = config.config.wheel_font_size(notches);
                    config.save();
                    restyle = true;
                }
                Input::OpenMenu => lyric_bar.open_menu(),
                Input::OpenConfig => bar::open_file(&config.path),
                Input::ChangeLyricsFolder => {
                    if let Some(new) = bar::pick_folder(&store.0).filter(|new| *new != store.0) {
                        if store.has_lyrics() && bar::ask(&format!("Move your lyrics from
{}
to
{}?", store.0.display(), new.display())) {
                            let m = store.move_to(&new);
                            let skipped = if m.skipped > 0 { " (same-named files stay in the old folder)" } else { "" };
                            bar::tell(&format!("Moved {}, skipped {}{skipped}.", m.moved, m.skipped));
                        }
                        config.config.lyrics_folder = Some(new);
                        config.save();
                        restyle = true;
                    }
                }
                Input::StartWithWindows => {
                    if let Err(e) = startup::set(!startup::enabled()) {
                        eprintln!("Start with Windows not changed: {e}");
                    }
                }
                Input::Quit => return,
            }
        }
        lyric_bar.track_hover(now_ms());
        if restyle {
            core.handle(Event::HideWhenPaused(config.config.hide_when_paused));
            store = Arc::new(lyrics_folder(&config.config));
            lyric_bar.register_hotkeys(&config.config.hotkeys);
            if let Err(e) = lyric_bar.apply(&config.config) {
                eprintln!("Lyric Bar style not applied: {e}");
            }
            shown = None;
        }

        events.extend(rx.try_iter().chain([Event::NowPlaying(media.now_playing())]));
        for event in events {
            for effect in core.handle(event) {
                match effect {
                    Effect::FetchLyrics(track) => {
                        let (tx, store, source) = (tx.clone(), store.clone(), source.clone());
                        std::thread::spawn(move || {
                            let found = core::lookup(&track, &*store, &*source);
                            let _ = tx.send(Event::LyricsResolved(track, found));
                        });
                    }
                    Effect::FetchCandidates(track) => {
                        let (tx, source) = (tx.clone(), source.clone());
                        std::thread::spawn(move || {
                            let found = core::candidates(&track, &*source);
                            let _ = tx.send(Event::CandidatesResolved(track, found));
                        });
                    }
                    Effect::SaveLyrics(track, l) => store.save(&track, &l), // one small file write
                }
            }
        }
        let now = core.display(now_ms());
        if shown.as_ref() != Some(&now) {
            match lyric_bar.show(now.as_deref()) {
                Ok(()) => shown = Some(now),
                Err(e) => eprintln!("Lyric Bar draw failed: {e}"), // retried next tick
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
