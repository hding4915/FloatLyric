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

/// The search's query parameters, in order: the title, then the artist when there is one.
fn search_query<'a>(title: &'a str, artist: Option<&'a str>) -> Vec<(&'static str, &'a str)> {
    let mut query = vec![("track_name", title)];
    query.extend(artist.map(|a| ("artist_name", a)));
    query
}

/// One hit as a Candidate: Synced Lyrics when its LRC has a timed line, else its Plain Lyrics.
/// `None` when it has neither, or no duration (seconds) to match the track against.
fn to_candidate(h: Hit) -> Option<Candidate> {
    let lyrics = match (h.synced_lyrics.map(|s| lrc::parse(&s)), h.plain_lyrics) {
        (Some(lines), _) if !lines.is_empty() => Lyrics::Synced { lines, offset_ms: 0 },
        (_, Some(text)) if !text.trim().is_empty() => Lyrics::Plain(text),
        _ => return None,
    };
    Some(Candidate { track_name: h.track_name, duration_ms: (h.duration? * 1000.0).round() as i64, lyrics })
}

impl LyricSource for Lrclib {
    fn name(&self) -> &'static str {
        "LRCLIB"
    }

    fn search(&self, title: &str, artist: Option<&str>, _duration_ms: i64) -> Vec<Candidate> {
        let mut req = ureq::get("https://lrclib.net/api/search");
        for (key, value) in search_query(title, artist) {
            req = req.query(key, value);
        }
        let hits: Vec<Hit> = req
            .header("User-Agent", concat!("FloatLyric/", env!("CARGO_PKG_VERSION")))
            .call()
            .and_then(|mut r| r.body_mut().read_json())
            .inspect_err(|e| eprintln!("LRCLIB search failed for {title}: {e}"))
            .unwrap_or_default();
        hits.into_iter().filter_map(to_candidate).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lrc::Line;

    fn hit(duration: Option<f64>, synced: Option<&str>, plain: Option<&str>) -> Hit {
        Hit {
            track_name: "Song".into(),
            duration,
            synced_lyrics: synced.map(Into::into),
            plain_lyrics: plain.map(Into::into),
        }
    }

    #[test]
    fn query_has_the_artist_only_when_given() {
        assert_eq!(search_query("Song", Some("Band")), vec![("track_name", "Song"), ("artist_name", "Band")]);
        assert_eq!(search_query("Song", None), vec![("track_name", "Song")]);
    }

    #[test]
    fn reads_lrclib_search_json() {
        // Shape of https://lrclib.net/api/search: camelCase keys, nulls, and fields we ignore.
        let json = r#"[
            {"id": 1, "trackName": "Song", "artistName": "Band", "albumName": "Album", "duration": 215.0,
             "instrumental": false, "plainLyrics": "Hello\nWorld", "syncedLyrics": "[00:12.34]Hello\n[00:15.00]World"},
            {"id": 2, "trackName": "Song (Live)", "artistName": "Band", "albumName": null, "duration": 230.0,
             "instrumental": false, "plainLyrics": "Hello", "syncedLyrics": null},
            {"id": 3, "trackName": "Song (Instrumental)", "artistName": "Band", "albumName": null, "duration": 215.0,
             "instrumental": true, "plainLyrics": null, "syncedLyrics": null}
        ]"#;
        let hits: Vec<Hit> = serde_json::from_str(json).unwrap();
        assert_eq!(
            hits.into_iter().filter_map(to_candidate).collect::<Vec<_>>(),
            vec![
                Candidate {
                    track_name: "Song".into(),
                    duration_ms: 215_000,
                    lyrics: Lyrics::Synced {
                        lines: vec![
                            Line { time_ms: 12_340, text: "Hello".into() },
                            Line { time_ms: 15_000, text: "World".into() },
                        ],
                        offset_ms: 0,
                    },
                },
                Candidate { track_name: "Song (Live)".into(), duration_ms: 230_000, lyrics: Lyrics::Plain("Hello".into()) },
            ],
            "the instrumental hit has no lyrics and is left out"
        );
    }

    #[test]
    fn synced_lyrics_win_over_plain_lyrics() {
        let c = to_candidate(hit(Some(200.0), Some("[00:01.00]Hi"), Some("Hi"))).unwrap();
        assert_eq!(c.lyrics, Lyrics::Synced { lines: vec![Line { time_ms: 1_000, text: "Hi".into() }], offset_ms: 0 });
    }

    #[test]
    fn synced_field_without_timed_lines_falls_back_to_plain_lyrics() {
        for synced in ["", "[ar:Band]\n[ti:Song]", "untimed text"] {
            let c = to_candidate(hit(Some(200.0), Some(synced), Some("Hi\nthere"))).unwrap();
            assert_eq!(c.lyrics, Lyrics::Plain("Hi\nthere".into()), "synced: {synced:?}");
        }
    }

    #[test]
    fn hit_without_usable_lyrics_is_dropped() {
        assert_eq!(to_candidate(hit(Some(200.0), None, None)), None);
        assert_eq!(to_candidate(hit(Some(200.0), None, Some(" \n\t"))), None, "blank Plain Lyrics");
        assert_eq!(to_candidate(hit(Some(200.0), Some("[ti:Song]"), Some(""))), None, "no timed line, no text");
    }

    #[test]
    fn hit_without_duration_is_dropped() {
        assert_eq!(to_candidate(hit(None, Some("[00:01.00]Hi"), Some("Hi"))), None);
    }

    #[test]
    fn duration_seconds_round_to_the_nearest_ms() {
        let ms = |secs| to_candidate(hit(Some(secs), None, Some("Hi"))).unwrap().duration_ms;
        assert_eq!(ms(180.0), 180_000);
        assert_eq!(ms(215.4996), 215_500);
        assert_eq!(ms(215.0004), 215_000);
    }
}
