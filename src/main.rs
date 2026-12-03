//! FloatLyric: feeds Spotify's Now Playing and lyrics through the core and draws the Lyric Bar.

use floatlyric::core::{self, Core, Effect, Event, LyricSource, LyricStore, MediaSource};
use floatlyric::bar::{self, LyricBar};
use floatlyric::{folder::LyricsFolder, lrc::Lyrics, lrclib::Lrclib, smtc::Smtc};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The Clock: Unix ms, the same epoch the SMTC adapter uses for `updated_at_ms`.
fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

fn main() -> windows::core::Result<()> {
    let folder = LyricsFolder::default_location().expect("APPDATA is not set");
    run(Smtc::new()?, Arc::new((folder, Lrclib)), LyricBar::new()?);
    Ok(())
}

fn run<S, L>(media: impl MediaSource, lyrics: Arc<(S, L)>, lyric_bar: LyricBar)
where
    S: LyricStore + Send + Sync + 'static,
    L: LyricSource + Send + Sync + 'static,
{
    let (tx, rx) = mpsc::channel();
    let mut core = Core::default();
    let mut shown: Option<Option<String>> = None; // None until the first display is drawn
    loop {
        bar::pump_messages();
        let events: Vec<Event> = rx.try_iter().chain([Event::NowPlaying(media.now_playing())]).collect();
        for event in events {
            for Effect::FetchLyrics(track) in core.handle(event) {
                let (tx, lyrics) = (tx.clone(), lyrics.clone());
                std::thread::spawn(move || {
                    // Plain Lyrics stay cached for later tickets; the bar only uses Synced Lyrics for now.
                    let found = match core::lookup(&track, &lyrics.0, &lyrics.1) {
                        Some(Lyrics::Synced(lines)) => Some(lines),
                        _ => None,
                    };
                    let _ = tx.send(Event::LyricsResolved(track, found));
                });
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
