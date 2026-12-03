//! FloatLyric: feeds Spotify's Now Playing and lyrics through the core and draws the Lyric Bar.

use floatlyric::core::{Core, Effect, Event, LyricSource, MediaSource};
use floatlyric::bar::{self, LyricBar};
use floatlyric::{lrclib::Lrclib, smtc::Smtc};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The Clock: Unix ms, the same epoch the SMTC adapter uses for `updated_at_ms`.
fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

fn main() -> windows::core::Result<()> {
    run(Smtc::new()?, Arc::new(Lrclib), LyricBar::new()?);
    Ok(())
}

fn run(media: impl MediaSource, lyrics: Arc<impl LyricSource + Send + Sync + 'static>, lyric_bar: LyricBar) {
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
                    let found = lyrics.fetch(&track);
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
