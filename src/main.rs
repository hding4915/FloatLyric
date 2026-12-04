//! FloatLyric: feeds Spotify's Now Playing and lyrics through the core and draws the Lyric Bar.
// Release has no console window; quit from the Menu. Debug keeps it for eprintln! output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use floatlyric::bar::{self, Input, LyricBar};
use floatlyric::config::Config;
use floatlyric::core::{self, Core, Effect, Event, LyricSource, LyricStore, MediaSource};
use floatlyric::{folder::LyricsFolder, lrclib::Lrclib, netease::NetEase, smtc::Smtc, startup};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The Clock: Unix ms, the same epoch the SMTC adapter uses for `updated_at_ms`.
fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

fn main() -> windows::core::Result<()> {
    // One instance only: a second one would double the hotkeys, tray icon and gear.
    let _single = unsafe { windows::Win32::System::Threading::CreateMutexW(None, true, windows::core::w!("FloatLyric.SingleInstance"))? };
    if unsafe { windows::Win32::Foundation::GetLastError() } == windows::Win32::Foundation::ERROR_ALREADY_EXISTS {
        return Ok(());
    }
    let config = ConfigFile::open(Path::new(&std::env::var("APPDATA").unwrap_or_default()).join("FloatLyric").join("config.toml"));
    let lyric_bar = LyricBar::new(&config.config)?;
    run(Smtc::new()?, &[&Lrclib, &NetEase], lyric_bar, config);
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

/// Runs the Lyric Extractor (blocking) and returns the Synced Lyrics it wrote to the Lyrics Folder:
/// `extractor --artist <artist> --title <title> --duration <seconds> <plain-lyrics.txt> -o <out.lrc>`.
/// It finds the audio itself; FloatLyric has none. Each line it prints to stdout goes to `progress` as it comes.
fn extract(exe: &Path, track: &core::Track, plain: &str, folder: &LyricsFolder, mut progress: impl FnMut(&str)) -> Result<floatlyric::lrc::Lyrics, String> {
    use std::io::{BufRead, Read};
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000; // a console extractor would otherwise flash a window
    let out = folder.path(track);
    let input = std::env::temp_dir().join(out.with_extension("txt").file_name().unwrap_or_default());
    std::fs::write(&input, plain).map_err(|e| format!("{}: {e}", input.display()))?;
    std::fs::create_dir_all(&folder.0).map_err(|e| format!("{}: {e}", folder.0.display()))?;
    let run = std::process::Command::new(exe)
        .args(["--artist", &track.artist, "--title", &track.title, "--duration", &(track.duration_ms / 1000).to_string()])
        .arg(&input)
        .arg("-o")
        .arg(&out)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .and_then(|mut child| {
            // stderr on its own thread, so a chatty one can't fill its pipe and stall the child while we read stdout.
            let mut stderr = child.stderr.take().expect("piped");
            let errors = std::thread::spawn(move || {
                let mut text = Vec::new();
                let _ = stderr.read_to_end(&mut text);
                String::from_utf8_lossy(&text).trim().to_string()
            });
            for line in std::io::BufReader::new(child.stdout.take().expect("piped")).split(b'\n') {
                let line = line?;
                let line = String::from_utf8_lossy(&line);
                if !line.trim().is_empty() {
                    progress(line.trim());
                }
            }
            Ok((child.wait()?, errors.join().unwrap_or_default()))
        });
    let _ = std::fs::remove_file(&input);
    let (status, errors) = run.map_err(|e| format!("{}: {e}", exe.display()))?;
    if !status.success() {
        return Err(format!("{errors} ({status})"));
    }
    match folder.load(track) {
        Some(l @ floatlyric::lrc::Lyrics::Synced { .. }) => Ok(l),
        _ => Err(format!("{} has no Synced Lyrics", out.display())),
    }
}

/// The configured Lyrics Folder, or the default one.
fn lyrics_folder(config: &Config) -> LyricsFolder {
    match &config.lyrics_folder {
        Some(path) => LyricsFolder(path.clone()),
        None => LyricsFolder::default_location().expect("APPDATA is not set"),
    }
}

/// `sources`: the online LyricSources in lookup order.
fn run(media: impl MediaSource, sources: &'static [&'static (dyn LyricSource + Sync)], mut lyric_bar: LyricBar, mut config: ConfigFile) {
    let mut store = Arc::new(lyrics_folder(&config.config));
    let (tx, rx) = mpsc::channel();
    let mut core = Core::default();
    core.handle(Event::HideWhenPaused(config.config.hide_when_paused));
    lyric_bar.register_hotkeys(&config.config.hotkeys);
    let mut shown: Option<Option<core::BarText>> = None; // None until the first display is drawn, or after a style change
    // The lyrics file opened with "edit lyrics file", reloaded whenever its modified time changes (like config.toml).
    let mut editing: Option<(core::Track, PathBuf, Option<SystemTime>)> = None;
    let modified = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    loop {
        let mut restyle = config.changed_on_disk();
        let mut events = Vec::new();
        if let Some((track, path, seen)) = &mut editing {
            let now = modified(path);
            if now != *seen {
                *seen = now;
                events.push(Event::LyricsResolved(track.clone(), store.load(track)));
            }
        }
        for input in bar::pump_messages() {
            match input {
                Input::ShowHideHotkey => {
                    core.handle(Event::ToggleShown);
                }
                Input::TapSyncHotkey => events.push(Event::TapSync),
                Input::TapNextHotkey => events.push(Event::TapNext(now_ms())),
                Input::TapUndoHotkey => events.push(Event::TapUndo),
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
                Input::Resize { width, done } => {
                    config.config.width = floatlyric::config::clamp_width(width);
                    lyric_bar.set_width(config.config.width);
                    shown = None; // shortcut: redrawn on the 100 ms tick, so the drag runs at ~10 fps; draw from wndproc if it feels laggy.
                    if done {
                        config.save();
                    }
                }
                Input::Wheel(notches) => {
                    config.config.font_size = config.config.wheel_font_size(notches);
                    config.save();
                    restyle = true;
                }
                Input::OpenMenu => {
                    lyric_bar.open_menu(config.config.lyric_extractor.as_ref().map(|_| core.can_generate_lyrics()), core.track().is_some());
                }
                Input::EditLyrics => {
                    if let Some(track) = core.track() {
                        // A new empty file is where lyrics found elsewhere get pasted; saved text becomes Plain Lyrics.
                        match store.create_if_missing(track) {
                            Ok(path) => {
                                bar::open_file(&path);
                                editing = Some((track.clone(), path.clone(), modified(&path)));
                            }
                            Err(e) => bar::report_error(&format!("Creating the lyrics file for {} failed: {e}", track.title)),
                        }
                    }
                }
                Input::SearchLyrics => {
                    if let Some(track) = core.track() {
                        bar::open_file(Path::new(&lyrics_search_url(track)));
                    }
                }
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
                Input::GenerateLyrics => events.push(Event::GenerateLyrics),
                Input::Quit => return,
            }
        }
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
                        let (tx, store) = (tx.clone(), store.clone());
                        std::thread::spawn(move || {
                            let found = core::lookup(&track, &*store, sources);
                            let _ = tx.send(Event::LyricsResolved(track, found));
                        });
                    }
                    Effect::FetchCandidates(track) => {
                        let tx = tx.clone();
                        std::thread::spawn(move || {
                            let found = core::candidates(&track, sources);
                            let _ = tx.send(Event::CandidatesResolved(track, found));
                        });
                    }
                    Effect::SaveLyrics(track, l) => store.save(&track, &l), // one small file write
                    Effect::RunExtractor(track, text) => {
                        let Some(exe) = config.config.lyric_extractor.clone() else { continue };
                        let (tx, store) = (tx.clone(), store.clone());
                        std::thread::spawn(move || {
                            let progress = |line: &str| drop(tx.send(Event::GenerateProgress(track.clone(), line.into())));
                            match extract(&exe, &track, &text, &store, progress) {
                                Ok(found) => drop(tx.send(Event::LyricsResolved(track, Some(found)))),
                                Err(e) => {
                                    let _ = tx.send(Event::GenerateFailed(track.clone()));
                                    bar::report_error(&format!("Generating lyrics for {} failed: {e}", track.title));
                                }
                            }
                        });
                    }
                }
            }
        }
        let mut now = core.display(now_ms());
        if config.config.traditional_chinese {
            now = now.map(|t| traditional(t, core.lyrics()));
        }
        if shown.as_ref() != Some(&now) || lyric_bar.scrolling() {
            match lyric_bar.show(now.as_ref()) {
                Ok(()) => shown = Some(now),
                Err(e) => eprintln!("Lyric Bar draw failed: {e}"), // retried next tick
            }
        }
        lyric_bar.track_hover(now_ms()); // after drawing, so the gear follows this tick's bar size
        // ~30 fps only while Track Info scrolls; otherwise idle CPU stays where it was.
        // shortcut: each frame redraws the whole bar (~5% of a core); cache the box and redraw only the marquee if that matters.
        std::thread::sleep(Duration::from_millis(if lyric_bar.scrolling() { 33 } else { 100 }));
    }
}

/// The bar's text in Traditional Chinese, converted for display only (#33). Japanese (any kana in
/// the lyrics or Track Info) is left alone, since its kanji are not Simplified Chinese.
fn traditional(text: core::BarText, lyrics: Option<&floatlyric::lrc::Lyrics>) -> core::BarText {
    use floatlyric::chinese::{has_kana, to_traditional};
    use floatlyric::lrc::Lyrics;
    let japanese = has_kana(&text.info)
        || match lyrics {
            Some(Lyrics::Synced { lines, .. }) => lines.iter().any(|l| has_kana(&l.text)),
            Some(Lyrics::Plain(t)) => has_kana(t),
            None => false,
        };
    if japanese {
        return text;
    }
    core::BarText { lyric: text.lyric.map(|l| to_traditional(&l)), info: to_traditional(&text.info) }
}

/// A web search for the track's lyrics, for when no source has them: the user copies them from
/// Genius, Mojim, Uta-Net or wherever the search leads.
fn lyrics_search_url(track: &core::Track) -> String {
    let query = format!("{} {} lyrics", track.title, track.artist);
    let encoded: String = query
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    format!("https://www.google.com/search?q={encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyrics_search_url_percent_encodes_the_title_and_artist() {
        let track = core::Track { title: "塵外客 & Co".into(), artist: "Wuthering Waves".into(), duration_ms: 0 };
        assert_eq!(
            lyrics_search_url(&track),
            "https://www.google.com/search?q=%E5%A1%B5%E5%A4%96%E5%AE%A2%20%26%20Co%20Wuthering%20Waves%20lyrics"
        );
    }
    use floatlyric::lrc::{Line, Lyrics};

    #[test]
    fn simplified_lyrics_show_traditional_but_japanese_is_left_alone() {
        let bar = |lyric: &str, info: &str| core::BarText { lyric: Some(lyric.into()), info: info.into() };
        let chinese = Lyrics::Plain("风起时
谁在山外等".into());
        assert_eq!(traditional(bar("风起时", "尘外客 · 鸣潮"), Some(&chinese)), bar("風起時", "塵外客 · 鳴潮"));
        // a kanji-only line of a Japanese song: the kana elsewhere in the lyrics keep it as is
        let japanese = Lyrics::Synced { lines: vec![Line { time_ms: 0, text: "国境".into() }, Line { time_ms: 1, text: "雪国であった".into() }], offset_ms: 0 };
        assert_eq!(traditional(bar("国境", "雪国 · 歌手"), Some(&japanese)), bar("国境", "雪国 · 歌手"));
    }

    /// A stub Lyric Extractor (a .cmd script) in a fresh temp folder that also holds the Lyrics Folder.
    fn stub(name: &str, script: &str) -> (PathBuf, LyricsFolder) {
        let dir = std::env::temp_dir().join(format!("floatlyric-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("extractor.cmd");
        std::fs::write(&exe, script).unwrap();
        (exe, LyricsFolder(dir.join("lyrics")))
    }

    fn track() -> core::Track {
        core::Track { title: "Song".into(), artist: "Artist".into(), duration_ms: 200_000 }
    }

    #[test]
    fn extractor_output_is_read_back_as_synced_lyrics() {
        // %9 is the path after -o; %7 the Plain Lyrics file, which must hold the text.
        let (exe, folder) =
            stub("ok", "@echo off\r\necho 1/2 Finding\r\nfindstr /c:\"la la\" %7 >nul || exit /b 3\r\necho 2/2 Aligning\r\n> %9 echo [00:01.00]la la\r\n");
        let mut progress = vec![];
        let found = extract(&exe, &track(), "la la", &folder, |line| progress.push(line.to_string()));
        assert_eq!(found, Ok(Lyrics::Synced { lines: vec![Line { time_ms: 1_000, text: "la la".into() }], offset_ms: 0 }));
        assert_eq!(progress, ["1/2 Finding", "2/2 Aligning"], "stdout lines pass on as they come");
    }

    #[test]
    fn extractor_failure_is_an_error_not_a_panic() {
        let (exe, folder) = stub("fail", "@echo off\r\necho no audio found 1>&2\r\nexit /b 2\r\n");
        let err = extract(&exe, &track(), "la la", &folder, |_| ()).unwrap_err();
        assert!(err.contains("no audio found"), "{err}");

        let (exe, folder) = stub("silent", "@echo off\r\n");
        assert!(extract(&exe, &track(), "la la", &folder, |_| ()).is_err(), "exit 0 without a .lrc");

        assert!(extract(Path::new("does-not-exist.exe"), &track(), "x", &folder, |_| ()).is_err());
    }
}
