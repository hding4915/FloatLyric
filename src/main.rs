//! Tracer bullet: prints what the Lyric Bar would show, each time it changes.

use floatlyric::core::{Core, Effect, Event, LyricSource, MediaSource};
use floatlyric::{lrclib::Lrclib, smtc::Smtc};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The Clock: Unix ms, the same epoch the SMTC adapter uses for `updated_at_ms`.
fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

fn main() -> windows::core::Result<()> {
    run(Smtc::new()?, Arc::new(Lrclib));
    Ok(())
}

fn run(media: impl MediaSource, lyrics: Arc<impl LyricSource + Send + Sync + 'static>) {
    let (tx, rx) = mpsc::channel();
    let mut core = Core::default();
    let mut shown: Option<Option<String>> = None; // None until the first display is printed
    loop {
        let events: Vec<Event> = rx.try_iter().chain([Event::NowPlaying(media.now_playing())]).collect();
        for event in events {
            for Effect::FetchLyrics(track) in core.handle(event) {
                let (tx, lyrics) = (tx.clone(), lyrics.clone());
                std::thread::spawn(move || {
                    let found = lyrics.fetch(&track);
                    let _ = tx.send(Event::LyricsResolved(track, found));
                });
            }
        }
        let now = core.display(now_ms());
        if shown.as_ref() != Some(&now) {
            println!("{}", now.as_deref().unwrap_or("(hidden)"));
            shown = Some(now);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
