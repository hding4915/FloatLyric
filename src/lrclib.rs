//! LyricSource adapter: LRCLIB search by raw title + artist, duration within ±2 s.

use crate::core::{LyricSource, Track};
use crate::lrc::{self, Line};

pub struct Lrclib;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hit {
    duration: Option<f64>,
    synced_lyrics: Option<String>,
}

impl LyricSource for Lrclib {
    fn fetch(&self, track: &Track) -> Option<Vec<Line>> {
        let hits: Vec<Hit> = ureq::get("https://lrclib.net/api/search")
            .query("track_name", &track.title)
            .query("artist_name", &track.artist)
            .header("User-Agent", concat!("FloatLyric/", env!("CARGO_PKG_VERSION")))
            .call()
            .and_then(|mut r| r.body_mut().read_json())
            .inspect_err(|e| eprintln!("LRCLIB lookup failed for {}: {e}", track.title))
            .ok()?;
        let secs = track.duration_ms as f64 / 1000.0;
        hits.into_iter()
            .filter(|h| h.duration.is_some_and(|d| (d - secs).abs() <= 2.0))
            .find_map(|h| h.synced_lyrics)
            .map(|s| lrc::parse(&s))
    }
}
