//! LyricSource adapter: LRCLIB search.

use crate::core::{Candidate, LyricSource};
use crate::lrc::{self, Lyrics};

pub struct Lrclib;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hit {
    track_name: String,
    duration: Option<f64>,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

impl LyricSource for Lrclib {
    fn name(&self) -> &'static str {
        "LRCLIB"
    }

    fn search(&self, title: &str, artist: Option<&str>, _duration_ms: i64) -> Vec<Candidate> {
        let mut req = ureq::get("https://lrclib.net/api/search").query("track_name", title);
        if let Some(artist) = artist {
            req = req.query("artist_name", artist);
        }
        let hits: Vec<Hit> = req
            .header("User-Agent", concat!("FloatLyric/", env!("CARGO_PKG_VERSION")))
            .call()
            .and_then(|mut r| r.body_mut().read_json())
            .inspect_err(|e| eprintln!("LRCLIB search failed for {title}: {e}"))
            .unwrap_or_default();
        hits.into_iter()
            .filter_map(|h| {
                let lyrics = match (h.synced_lyrics.map(|s| lrc::parse(&s)), h.plain_lyrics) {
                    (Some(lines), _) if !lines.is_empty() => Lyrics::Synced { lines, offset_ms: 0 },
                    (_, Some(text)) if !text.trim().is_empty() => Lyrics::Plain(text),
                    _ => return None,
                };
                Some(Candidate { track_name: h.track_name, duration_ms: (h.duration? * 1000.0).round() as i64, lyrics })
            })
            .collect()
    }
}
