//! FloatLyric: feeds the player's Now Playing and lyrics through the core and draws the Lyric Bar.
// Release has no console window; quit from the Menu. Debug keeps it for eprintln! output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use floatlyric::bar::{self, Input, LyricBar};
use floatlyric::config::{Config, ExtractorDevice};
use floatlyric::core::{self, Core, Effect, Event, LyricSource, LyricStore, MediaSource};
use floatlyric::i18n::{Lang, S};
use floatlyric::settings::{self, HotkeyProblem};
use floatlyric::{folder::LyricsFolder, lrclib::Lrclib, netease::{NetEase, NetEaseWordTiming}, smtc::Smtc, startup, update};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The Clock: Unix ms, the same epoch the SMTC adapter uses for `updated_at_ms`.
fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

enum Exit {
    Quit,
    Restart(PathBuf),
}

enum UpdateMsg {
    Checked { manual: bool, result: Result<Option<update::Release>, String> },
    Installed { exe: PathBuf, release: update::Release, result: Result<(), String> },
}

fn main() -> windows::core::Result<()> {
    // One instance only: a second one wakes the running instance's Settings Window instead of exiting silently.
    let single = unsafe { windows::Win32::System::Threading::CreateMutexW(None, true, windows::core::w!("FloatLyric.SingleInstance"))? };
    if unsafe { windows::Win32::Foundation::GetLastError() } == windows::Win32::Foundation::ERROR_ALREADY_EXISTS {
        bar::wake_existing_instance();
        return Ok(());
    }
    update::cleanup_old_exe();
    let (config, first_run) = ConfigFile::open(Path::new(&std::env::var("APPDATA").unwrap_or_default()).join("FloatLyric").join("config.toml"));
    let lyric_bar = LyricBar::new(&config.config)?;
    let exit = run(Smtc::new()?, lyric_bar, config, first_run);
    // Release the single-instance mutex before spawning the new executable so it doesn't exit immediately.
    unsafe {
        let _ = windows::Win32::Foundation::CloseHandle(single);
    }
    if let Exit::Restart(exe) = exit {
        let _ = std::process::Command::new(exe).spawn();
    }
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
    fn open(path: PathBuf) -> (Self, bool) {
        let mut file = Self { path, config: Config::default(), modified: None, writable: true };
        let first_run = !file.path.exists();
        if first_run {
            file.save(); // a file to edit, with every key at its default
        } else {
            file.reload();
        }
        (file, first_run)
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
/// `extractor --artist <artist> --title <title> --duration <seconds> <plain-lyrics.txt> -o <out.lrc> --model <model> --device <device>`.
/// It finds the audio itself; FloatLyric has none. Each line it prints to stdout goes to `progress` as it comes.
fn extract(
    exe: &Path,
    model: &str,
    device: ExtractorDevice,
    track: &core::Track,
    plain: &str,
    folder: &LyricsFolder,
    mut progress: impl FnMut(&str),
) -> Result<floatlyric::lrc::Lyrics, String> {
    use std::io::{BufRead, Read};
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000; // a console extractor would otherwise flash a window
    let out = folder.path(track);
    // unique per run: two extractions of the same track must not share (and delete) one input file
    static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let run_id = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = out.with_extension("txt").file_name().unwrap_or_default().to_string_lossy().into_owned();
    let input = std::env::temp_dir().join(format!("floatlyric-{}-{run_id}-{name}", std::process::id()));
    std::fs::write(&input, plain).map_err(|e| format!("{}: {e}", input.display()))?;
    std::fs::create_dir_all(&folder.0).map_err(|e| format!("{}: {e}", folder.0.display()))?;
    let run = std::process::Command::new(exe)
        .args(["--artist", &track.artist, "--title", &track.title, "--duration", &(track.duration_ms / 1000).to_string()])
        .arg(&input)
        .arg("-o")
        .arg(&out)
        .args(["--model", model, "--device", device.as_str()])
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

/// Queries `extractor --list-models` with a 10 s timeout. Returns `None` on failure, timeout,
/// or unexpected output (e.g. a third-party extractor that doesn't support `--list-models`).
fn list_extractor_models(exe: &Path) -> Option<Vec<settings::ExtractorModel>> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const TIMEOUT: Duration = Duration::from_secs(10);

    let mut child = std::process::Command::new(exe)
        .arg("--list-models")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    parse_model_list(&reader.join().ok()?)
}

fn parse_model_list(stdout: &str) -> Option<Vec<settings::ExtractorModel>> {
    let mut models = Vec::new();
    for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (name, flag) = line.split_once('\t')?;
        let name = name.trim();
        let cached = match flag.trim() {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        if name.is_empty() {
            return None;
        }
        models.push(settings::ExtractorModel { name: name.into(), cached });
    }
    (!models.is_empty()).then_some(models)
}

/// Queries `extractor --check-missing --model <model> --device <device> <plain.txt>` with a 15 s timeout.
/// Returns `None` on failure/unsupported extractor (caller proceeds without prompting), or `Some(missing)`.
fn check_missing_models(exe: &Path, model: &str, device: ExtractorDevice, plain: &str) -> Option<Vec<(String, u64)>> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const TIMEOUT: Duration = Duration::from_secs(15);

    static CHECK_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let id = CHECK_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let input = std::env::temp_dir().join(format!("floatlyric-check-{}-{id}.txt", std::process::id()));
    std::fs::write(&input, plain).ok()?;
    let result = (|| {
        let mut child = std::process::Command::new(exe)
            .args(["--check-missing", "--model", model, "--device", device.as_str()])
            .arg(&input)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .ok()?;
        let mut stdout = child.stdout.take()?;
        let reader = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        });
        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) if start.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(50)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        };
        if !status.success() {
            return None;
        }
        parse_missing_models(&reader.join().ok()?)
    })();
    let _ = std::fs::remove_file(&input);
    result
}

fn parse_missing_models(stdout: &str) -> Option<Vec<(String, u64)>> {
    let mut missing = Vec::new();
    for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (name, size) = line.split_once('\t')?;
        let name = name.trim();
        let size_mb: u64 = size.trim().parse().ok()?;
        if name.is_empty() {
            return None;
        }
        missing.push((name.into(), size_mb));
    }
    Some(missing)
}

fn format_size_mb(mb: u64) -> String {
    if mb >= 1000 { format!("{:.1} GB", mb as f64 / 1000.0) } else { format!("{mb} MB") }
}

/// The configured Lyrics Folder, or the default one.
fn lyrics_folder(config: &Config) -> LyricsFolder {
    match &config.lyrics_folder {
        Some(path) => LyricsFolder(path.clone()),
        None => LyricsFolder::default_location().expect("APPDATA is not set"),
    }
}

fn run(media: impl MediaSource, mut lyric_bar: LyricBar, mut config: ConfigFile, first_run: bool) -> Exit {
    let mut store = Arc::new(lyrics_folder(&config.config));
    let (tx, rx) = mpsc::channel();
    // Where the current lyrics came from, for the Settings Window ("Local", "LRCLIB", "NetEase").
    let (source_tx, source_rx) = mpsc::channel::<(core::Track, &'static str)>();
    let mut source: Option<(core::Track, &'static str)> = None;
    // Async `--list-models` results, cached per configured `lyric_extractor` path.
    let (models_tx, models_rx) = mpsc::channel::<(PathBuf, Option<Vec<settings::ExtractorModel>>)>();
    let mut models_cache: Option<(PathBuf, settings::ExtractorModels)> = None;
    let (update_tx, update_rx) = mpsc::channel::<UpdateMsg>();
    let mut update_status = update::Status::Idle;
    let spawn_update_check = |manual: bool, tx: &mpsc::Sender<UpdateMsg>| {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let result = update::check(env!("CARGO_PKG_VERSION"));
            let _ = tx.send(UpdateMsg::Checked { manual, result });
        });
    };
    if config.config.check_updates {
        spawn_update_check(false, &update_tx);
    }
    let refresh_models = |exe: &Path, cache: &mut Option<(PathBuf, settings::ExtractorModels)>| {
        if !cache.as_ref().is_some_and(|(p, m)| p == exe && matches!(m, settings::ExtractorModels::Ready(_))) {
            *cache = Some((exe.to_path_buf(), settings::ExtractorModels::Loading));
        }
        let (exe, tx) = (exe.to_path_buf(), models_tx.clone());
        std::thread::spawn(move || {
            let found = list_extractor_models(&exe);
            let _ = tx.send((exe, found));
        });
    };
    let mut core = Core::default();
    apply_settings(&mut core, &config.config);
    let _ = lyric_bar.register_hotkeys(&config.config.hotkeys);
    let mut shown: Option<Option<core::BarText>> = None; // None until the first display is drawn, or after a style change
    // The lyrics file opened with "edit lyrics file", reloaded whenever its modified time changes (like config.toml).
    let mut editing: Option<(core::Track, PathBuf, Option<SystemTime>)> = None;
    let modified = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let mut recording = false; // the Settings Window is recording a hotkey: ours stay unregistered
    let mut hotkey_problem: Option<(usize, HotkeyProblem)> = None;
    let mut last_tick: Option<Instant> = None;
    if first_run {
        settings::open_tab(view(&config, &store, &core, &lyric_bar, &source, &hotkey_problem, &models_cache, &update_status), settings::TAB_HELP);
    }
    loop {
        let lang = Lang::resolve(config.config.language);
        let tick = last_tick.is_none_or(|t| t.elapsed() >= Duration::from_millis(if animating(&lyric_bar, &shown) { 33 } else { 100 }));
        if tick {
            last_tick = Some(Instant::now());
        }
        let mut restyle = tick && config.changed_on_disk();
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
                    let update_ver = match &update_status {
                        update::Status::Available(r) => Some(r.version.as_str()),
                        _ => None,
                    };
                    lyric_bar.open_menu(config.config.lyric_extractor.as_ref().map(|_| core.can_generate_lyrics()), core.track().is_some(), update_ver);
                }
                Input::OpenSettings => {
                    if let Some(exe) = config.config.lyric_extractor.as_deref() {
                        refresh_models(exe, &mut models_cache);
                    }
                    settings::open(view(&config, &store, &core, &lyric_bar, &source, &hotkey_problem, &models_cache, &update_status));
                }
                Input::EditLyrics => {
                    if let Some(track) = core.track() {
                        // A new empty file is where lyrics found elsewhere get pasted; saved text becomes Plain Lyrics.
                        match store.create_if_missing(track) {
                            Ok(path) => {
                                bar::open_file(&path);
                                editing = Some((track.clone(), path.clone(), modified(&path)));
                            }
                            Err(e) => bar::report_error(&lang.f(S::CreateFailed, &[&track.title, &e])),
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
                        if store.has_lyrics() && bar::ask(&lang.f(S::AskMoveLyrics, &[&store.0.display(), &new.display()])) {
                            let m = store.move_to(&new);
                            let skipped = if m.skipped > 0 { lang.t(S::MovedSkipped) } else { "" };
                            bar::tell(&lang.f(S::Moved, &[&m.moved, &m.skipped, &skipped]));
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
                Input::Config(c) => {
                    config.config = *c;
                    config.save();
                    restyle = true;
                }
                Input::SetHotkey(i, combo) => {
                    hotkey_problem = None;
                    let mut hotkeys = config.config.hotkeys.clone();
                    *hotkeys.get_mut(i) = combo.clone();
                    if let Some(other) = config.config.hotkeys.used_by(&combo, i) {
                        hotkey_problem = Some((i, HotkeyProblem::Duplicate(combo, other)));
                    } else if lyric_bar.register_hotkeys(&hotkeys).contains(&i) {
                        hotkey_problem = Some((i, HotkeyProblem::Taken(combo)));
                        let _ = lyric_bar.register_hotkeys(&config.config.hotkeys);
                    } else {
                        config.config.hotkeys = hotkeys;
                        config.save();
                    }
                }
                Input::ResetHotkeys => {
                    hotkey_problem = None;
                    config.config.hotkeys = Default::default();
                    config.save();
                    restyle = true;
                }
                Input::RecordingHotkey(on) => {
                    recording = on;
                    if on {
                        hotkey_problem = None;
                        lyric_bar.unregister_hotkeys();
                    } else {
                        let _ = lyric_bar.register_hotkeys(&config.config.hotkeys);
                    }
                }
                Input::SaveLyrics(track, text) => {
                    let path = store.path(&track);
                    match std::fs::create_dir_all(&store.0).and_then(|()| std::fs::write(&path, &text)) {
                        Ok(()) => {
                            source = Some((track.clone(), core::LOCAL));
                            events.push(Event::LyricsResolved(track, floatlyric::lrc::Lyrics::from_lrc(&text)));
                        }
                        Err(e) => bar::report_error(&format!("{}: {e}", path.display())),
                    }
                }
                Input::Seek(ms) => media.seek(ms),
                Input::CheckUpdates => {
                    if !matches!(update_status, update::Status::Checking | update::Status::Updating(_)) {
                        update_status = update::Status::Checking;
                        spawn_update_check(true, &update_tx);
                    }
                }
                Input::InstallUpdate => {
                    if let update::Status::Available(release) = update_status.clone() {
                        match std::env::current_exe() {
                            Ok(exe) if update::is_winget_install(&exe) => {
                                if bar::ask(&lang.f(S::AskWingetUpgrade, &[&update::WINGET_ID])) {
                                    match update::launch_winget_upgrade(&exe) {
                                        Ok(()) => return Exit::Quit,
                                        Err(e) => bar::report_error(&e),
                                    }
                                }
                            }
                            Ok(exe) => {
                                update_status = update::Status::Updating(release.version.clone());
                                let tx = update_tx.clone();
                                std::thread::spawn(move || {
                                    let result = update::install_in_place(&exe, &release);
                                    let _ = tx.send(UpdateMsg::Installed { exe, release, result });
                                });
                            }
                            Err(e) => {
                                if bar::ask(&lang.f(S::UpdateInstallFailed, &[&e])) {
                                    bar::open_file(Path::new(&release.html_url));
                                }
                            }
                        }
                    }
                }
                Input::RestartApp => {
                    if let Ok(exe) = std::env::current_exe() {
                        return Exit::Restart(exe);
                    }
                }
                Input::OpenUrl(url) => bar::open_file(Path::new(&url)),
                Input::Quit => return Exit::Quit,
            }
        }
        if restyle {
            apply_settings(&mut core, &config.config);
            store = Arc::new(lyrics_folder(&config.config));
            match config.config.lyric_extractor.as_deref() {
                None => models_cache = None,
                Some(exe) if models_cache.as_ref().map(|(p, _)| p.as_path()) != Some(exe) => {
                    refresh_models(exe, &mut models_cache);
                }
                Some(_) => {}
            }
            if !recording {
                let _ = lyric_bar.register_hotkeys(&config.config.hotkeys);
            }
            if let Err(e) = lyric_bar.apply(&config.config) {
                eprintln!("Lyric Bar style not applied: {e}");
            }
            shown = None;
        }

        // The player is polled on the tick; typing or dragging in the Settings Window wakes the loop more often.
        events.extend(rx.try_iter().chain(tick.then(|| Event::NowPlaying(media.now_playing(config.config.any_player)))));
        for event in events {
            for effect in core.handle(event) {
                match effect {
                    Effect::FetchLyrics(track) => {
                        let (tx, source_tx, store) = (tx.clone(), source_tx.clone(), store.clone());
                        let active = active_sources(&config.config);
                        std::thread::spawn(move || {
                            let found = core::lookup(&track, &*store, &active);
                            if let Some((_, from)) = &found {
                                let _ = source_tx.send((track.clone(), from));
                            }
                            let _ = tx.send(Event::LyricsResolved(track, found.map(|(l, _)| l)));
                        });
                    }
                    Effect::FetchCandidates(track) => {
                        let tx = tx.clone();
                        let active = active_sources(&config.config);
                        std::thread::spawn(move || {
                            let found = core::candidates(&track, &active);
                            let _ = tx.send(Event::CandidatesResolved(track, found));
                        });
                    }
                    Effect::SaveLyrics(track, l) => {
                        store.save(&track, &l); // one small file write
                        source = Some((track, core::LOCAL));
                    }
                    Effect::RunExtractor(track, text) => {
                        let Some(exe) = config.config.lyric_extractor.clone() else { continue };
                        let model = config.config.lyric_extractor_model.clone();
                        let device = config.config.lyric_extractor_device;
                        let (tx, models_tx, store) = (tx.clone(), models_tx.clone(), store.clone());
                        std::thread::spawn(move || {
                            if let Some(missing) = check_missing_models(&exe, &model, device, &text)
                                && !missing.is_empty()
                            {
                                let total_mb: u64 = missing.iter().map(|(_, mb)| *mb).sum();
                                let list = missing
                                    .iter()
                                    .map(|(name, mb)| format!("• {name} (~{})", format_size_mb(*mb)))
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                if !bar::ask(&lang.f(S::AskDownloadModels, &[&format_size_mb(total_mb), &list])) {
                                    let _ = tx.send(Event::GenerateFailed(track));
                                    return;
                                }
                            }
                            let progress = |line: &str| drop(tx.send(Event::GenerateProgress(track.clone(), line.into())));
                            match extract(&exe, &model, device, &track, &text, &store, progress) {
                                Ok(found) => {
                                    let _ = tx.send(Event::LyricsResolved(track, Some(found)));
                                    let refreshed = list_extractor_models(&exe);
                                    let _ = models_tx.send((exe, refreshed));
                                }
                                Err(e) => {
                                    let _ = tx.send(Event::GenerateFailed(track.clone()));
                                    bar::report_error(&lang.f(S::GenerateFailed, &[&track.title, &e]));
                                }
                            }
                        });
                    }
                    Effect::Seek(ms) => media.seek(ms),
                }
            }
        }
        source = source_rx.try_iter().last().or(source);
        for (path, found) in models_rx.try_iter() {
            if config.config.lyric_extractor.as_deref() == Some(path.as_path()) {
                let state = found.map_or(settings::ExtractorModels::Unavailable, settings::ExtractorModels::Ready);
                models_cache = Some((path, state));
            }
        }
        let mut now = core.display(now_ms());
        if config.config.traditional_chinese {
            now = now.map(|t| traditional(t, core.lyrics()));
        }
        if shown.as_ref() != Some(&now) || (tick && lyric_bar.scrolling()) {
            match lyric_bar.show(now.as_ref()) {
                Ok(()) => shown = Some(now),
                Err(e) => eprintln!("Lyric Bar draw failed: {e}"), // retried next tick
            }
        }
        if tick {
            lyric_bar.track_hover(now_ms()); // after drawing, so the gear follows this tick's bar size
        }
        for msg in update_rx.try_iter() {
            match msg {
                UpdateMsg::Checked { manual, result } => match result {
                    Ok(Some(rel)) => update_status = update::Status::Available(rel),
                    Ok(None) => {
                        if manual {
                            update_status = update::Status::UpToDate;
                        }
                    }
                    Err(e) => {
                        if manual {
                            update_status = update::Status::Failed(e);
                        } else {
                            eprintln!("Update check failed: {e}");
                        }
                    }
                },
                UpdateMsg::Installed { exe, release, result } => match result {
                    Ok(()) => {
                        update_status = update::Status::Updated(release.version.clone());
                        if bar::ask(&lang.f(S::AskRestart, &[&release.version])) {
                            return Exit::Restart(exe);
                        }
                    }
                    Err(e) => {
                        update_status = update::Status::Available(release.clone());
                        if bar::ask(&lang.f(S::UpdateInstallFailed, &[&e])) {
                            bar::open_file(Path::new(&release.html_url));
                        }
                    }
                },
            }
        }
        if settings::is_open() {
            settings::update(view(&config, &store, &core, &lyric_bar, &source, &hotkey_problem, &models_cache, &update_status));
        }
        // shortcut: each frame redraws the whole bar (~5% of a core); cache the box and redraw only the marquee if that matters.
        let period = Duration::from_millis(if animating(&lyric_bar, &shown) { 33 } else { 100 });
        bar::wait(period.saturating_sub(last_tick.map_or(Duration::ZERO, |t| t.elapsed())));
    }
}

/// Online LyricSources enabled by `config`, in lookup order:
/// NetEase Word Timing (opt-in) → LRCLIB → NetEase (opt-in).
fn active_sources(config: &Config) -> Vec<&'static (dyn LyricSource + Sync)> {
    let mut out: Vec<&'static (dyn LyricSource + Sync)> = Vec::with_capacity(3);
    if config.netease_word_timing {
        out.push(&NetEaseWordTiming);
    }
    out.push(&Lrclib);
    if config.netease_lyrics {
        out.push(&NetEase);
    }
    out
}

/// The config.toml settings the core keeps.
fn apply_settings(core: &mut Core, config: &Config) {
    core.handle(Event::HideWhenPaused(config.hide_when_paused));
    core.handle(Event::WordHighlight(config.word_highlight));
    core.handle(Event::TapOptions { undo_rewinds: config.tap_undo_rewinds, from_start: config.tap_sync_from_start });
    core.handle(Event::Language(Lang::resolve(config.language)));
}

/// What the Settings Window shows.
#[allow(clippy::too_many_arguments)]
fn view(
    config: &ConfigFile,
    store: &LyricsFolder,
    core: &Core,
    bar: &LyricBar,
    source: &Option<(core::Track, &'static str)>,
    problem: &Option<(usize, HotkeyProblem)>,
    models_cache: &Option<(PathBuf, settings::ExtractorModels)>,
    update_status: &update::Status,
) -> settings::View {
    let track = core.track().cloned();
    let extractor_models = match (&config.config.lyric_extractor, models_cache) {
        (Some(exe), Some((cached_exe, state))) if exe == cached_exe => state.clone(),
        _ => settings::ExtractorModels::Loading,
    };
    settings::View {
        config: config.config.clone(),
        lyrics_folder: store.0.clone(),
        shown: core.shown(),
        locked: bar.locked(),
        start_with_windows: startup::enabled(),
        lyrics: core.lyrics().cloned(),
        source: source.as_ref().filter(|(t, _)| Some(t) == track.as_ref()).map(|(_, s)| *s),
        sung: core.sung_line(now_ms()),
        taps: core.tap_sync().map(|(taps, _)| taps.to_vec()),
        can_generate: config.config.lyric_extractor.as_ref().map(|_| core.can_generate_lyrics()),
        extractor_models,
        hotkey_problem: problem.clone(),
        update_status: update_status.clone(),
        track,
    }
}

/// ~30 fps while Track Info scrolls or a line fills word by word; otherwise idle CPU stays where it was.
fn animating(lyric_bar: &bar::LyricBar, shown: &Option<Option<core::BarText>>) -> bool {
    lyric_bar.scrolling() || matches!(shown, Some(Some(t)) if t.sung.is_some())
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
    // one-to-one per UTF-16 unit, so `sung` still points at the same characters
    core::BarText { lyric: text.lyric.map(|l| to_traditional(&l)), info: to_traditional(&text.info), ..text }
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
        let bar = |lyric: &str, info: &str| core::BarText { lyric: Some(lyric.into()), info: info.into(), sung: None };
        let chinese = Lyrics::Plain("风起时
谁在山外等".into());
        assert_eq!(traditional(bar("风起时", "尘外客 · 鸣潮"), Some(&chinese)), bar("風起時", "塵外客 · 鳴潮"));
        // a kanji-only line of a Japanese song: the kana elsewhere in the lyrics keep it as is
        let japanese = Lyrics::Synced { lines: vec![Line::new(0, "国境"), Line::new(1, "雪国であった")], offset_ms: 0 };
        assert_eq!(traditional(bar("国境", "雪国 · 歌手"), Some(&japanese)), bar("国境", "雪国 · 歌手"));
        // Word Timing's fill position still lands on the same characters after conversion
        let sung = core::BarText { sung: Some(2.5), ..bar("风起时 谁在山外等", "") };
        let shown = traditional(sung, Some(&chinese));
        assert_eq!((shown.lyric.as_deref(), shown.sung), (Some("風起時 誰在山外等"), Some(2.5)));
        assert_eq!(shown.lyric.unwrap().encode_utf16().count(), "风起时 谁在山外等".encode_utf16().count());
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
        // %* also contains --model and --device at the end.
        let (exe, folder) = stub(
            "ok",
            "@echo off\r\necho 1/2 Finding\r\nfindstr /c:\"la la\" %7 >nul || exit /b 3\r\necho %* | findstr /c:\"--model small --device cpu\" >nul || exit /b 4\r\necho 2/2 Aligning\r\n> %9 echo [00:01.00]la la\r\n",
        );
        let mut progress = vec![];
        let found = extract(&exe, "small", ExtractorDevice::Cpu, &track(), "la la", &folder, |line| progress.push(line.to_string()));
        assert_eq!(found, Ok(Lyrics::Synced { lines: vec![Line::new(1_000, "la la")], offset_ms: 0 }));
        assert_eq!(progress, ["1/2 Finding", "2/2 Aligning"], "stdout lines pass on as they come");
    }

    #[test]
    fn extractor_failure_is_an_error_not_a_panic() {
        let (exe, folder) = stub("fail", "@echo off\r\necho no audio found 1>&2\r\nexit /b 2\r\n");
        let err = extract(&exe, "large-v3", ExtractorDevice::Auto, &track(), "la la", &folder, |_| ()).unwrap_err();
        assert!(err.contains("no audio found"), "{err}");

        let (exe, folder) = stub("silent", "@echo off\r\n");
        assert!(extract(&exe, "large-v3", ExtractorDevice::Auto, &track(), "la la", &folder, |_| ()).is_err(), "exit 0 without a .lrc");

        assert!(extract(Path::new("does-not-exist.exe"), "large-v3", ExtractorDevice::Auto, &track(), "x", &folder, |_| ()).is_err());
    }

    #[test]
    fn list_extractor_models_parses_valid_output_and_degrades_on_unsupported() {
        let (exe, _) = stub("models", "@echo off\r\necho small\t0\r\necho large-v3\t1\r\n");
        assert_eq!(
            list_extractor_models(&exe),
            Some(vec![
                settings::ExtractorModel { name: "small".into(), cached: false },
                settings::ExtractorModel { name: "large-v3".into(), cached: true },
            ])
        );

        let (bad, _) = stub("models-bad", "@echo off\r\necho usage: custom-extractor\r\n");
        assert_eq!(list_extractor_models(&bad), None);

        let (fail, _) = stub("models-fail", "@echo off\r\nexit /b 1\r\n");
        assert_eq!(list_extractor_models(&fail), None);
    }

    #[test]
    fn check_missing_models_parses_missing_empty_and_unsupported() {
        let (exe, _) = stub("missing-some", "@echo off\r\necho BS-RoFormer\t640\r\necho Whisper large-v3\t3000\r\n");
        assert_eq!(
            check_missing_models(&exe, "large-v3", ExtractorDevice::Cuda, "你好"),
            Some(vec![("BS-RoFormer".into(), 640), ("Whisper large-v3".into(), 3000)])
        );

        let (cached, _) = stub("missing-none", "@echo off\r\n");
        assert_eq!(check_missing_models(&cached, "large-v3", ExtractorDevice::Auto, "hello"), Some(vec![]));

        let (unsupported, _) = stub("missing-bad", "@echo off\r\necho error: unrecognized arguments\r\nexit /b 2\r\n");
        assert_eq!(check_missing_models(&unsupported, "large-v3", ExtractorDevice::Auto, "hello"), None);

        assert_eq!(format_size_mb(640), "640 MB");
        assert_eq!(format_size_mb(3640), "3.6 GB");
    }

    #[test]
    fn active_sources_respects_netease_toggles() {
        let names = |c: &Config| active_sources(c).iter().map(|s| s.name()).collect::<Vec<_>>();
        assert_eq!(names(&Config::default()), vec!["LRCLIB"]);
        assert_eq!(names(&Config { netease_lyrics: true, ..Config::default() }), vec!["LRCLIB", "NetEase"]);
        assert_eq!(names(&Config { netease_word_timing: true, ..Config::default() }), vec!["NetEase", "LRCLIB"]);
        assert_eq!(
            names(&Config { netease_word_timing: true, netease_lyrics: true, ..Config::default() }),
            vec!["NetEase", "LRCLIB", "NetEase"]
        );
    }
}
