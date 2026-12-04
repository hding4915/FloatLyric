//! LyricSource adapter: NetEase Cloud Music's unofficial web API, searched after LRCLIB.
//! Often has Synced Lyrics for Chinese and Japanese songs that LRCLIB lacks. May stop working
//! without notice; failures just mean no candidates.

use crate::core::{Candidate, LyricSource};
use crate::lrc::{self, Lyrics};

pub struct NetEase;

#[derive(serde::Deserialize)]
struct SearchResponse {
    result: Option<SearchResult>,
}
#[derive(serde::Deserialize)]
struct SearchResult {
    #[serde(default)]
    songs: Vec<Song>,
}
#[derive(serde::Deserialize)]
struct Song {
    id: u64,
    name: String,
    duration: i64,
    #[serde(default)]
    artists: Vec<Artist>,
}
#[derive(serde::Deserialize)]
struct Artist {
    name: String,
}
#[derive(serde::Deserialize)]
struct LyricResponse {
    lrc: Option<LyricText>,
}
#[derive(serde::Deserialize)]
struct LyricText {
    lyric: Option<String>,
}

fn get<T: serde::de::DeserializeOwned>(url: &str, query: &[(&str, &str)]) -> Result<T, ureq::Error> {
    let mut req = ureq::get(url);
    for (k, v) in query {
        req = req.query(*k, *v);
    }
    req.header("User-Agent", concat!("FloatLyric/", env!("CARGO_PKG_VERSION"))).call()?.body_mut().read_json()
}

impl LyricSource for NetEase {
    fn name(&self) -> &'static str {
        "NetEase"
    }

    /// Searches by title alone: NetEase credits rarely match Spotify's ("鸣潮先约电台" for Wuthering
    /// Waves) and titles may be in simplified Chinese, so the lookup's duration check does the
    /// matching. Hits by the track's artist come first. The title-only call (`artist: None`) is
    /// skipped: it would repeat the same search, and its exact-title rule would reject "尘外客"
    /// for "塵外客".
    fn search(&self, title: &str, artist: Option<&str>) -> Vec<Candidate> {
        let Some(artist) = artist else { return Vec::new() };
        let found: Result<SearchResponse, _> =
            get("https://music.163.com/api/search/get", &[("s", title), ("type", "1"), ("limit", "5")]);
        let mut songs = found
            .inspect_err(|e| eprintln!("NetEase search failed for {title}: {e}"))
            .ok()
            .and_then(|r| r.result)
            .map(|r| r.songs)
            .unwrap_or_default();
        songs.sort_by_key(|s| !s.artists.iter().any(|a| a.name.eq_ignore_ascii_case(artist)));
        songs
            .into_iter()
            .filter_map(|s| {
                let id = s.id.to_string();
                let lyric: LyricResponse = get("https://music.163.com/api/song/lyric", &[("id", &id), ("lv", "1")])
                    .inspect_err(|e| eprintln!("NetEase lyrics failed for {}: {e}", s.name))
                    .ok()?;
                let lyrics = to_lyrics(&lyric.lrc?.lyric?)?;
                Some(Candidate { track_name: s.name, duration_ms: s.duration, lyrics })
            })
            .collect()
    }
}

/// NetEase's lyric text to Lyrics, without the credits it puts on the first lines
/// ("[00:00.000] 作词 : 栗稚子").
fn to_lyrics(text: &str) -> Option<Lyrics> {
    let lines: Vec<_> = lrc::parse(text)
        .into_iter()
        .skip_while(|l| l.text.is_empty() || l.text.contains([':', '：']))
        .collect();
    if !lines.is_empty() {
        Some(Lyrics::Synced { lines, offset_ms: 0 })
    } else if lrc::parse(text).is_empty() && !text.trim().is_empty() {
        Some(Lyrics::Plain(text.into()))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lrc::Line;

    #[test]
    fn credits_on_the_first_lines_are_dropped_and_untimed_text_is_plain() {
        let text = "[00:00.000] 出品 : 鸣潮先约电台\n[00:01.000] 作词 : 栗稚子\n[00:12.000] 母带：Someone\n\
                    [00:28.561]\n[00:33.297]垂眸见 故城尽焚\n[00:37.666]Time: now";
        assert_eq!(
            to_lyrics(text),
            Some(Lyrics::Synced {
                lines: vec![
                    Line { time_ms: 33_297, text: "垂眸见 故城尽焚".into() },
                    Line { time_ms: 37_666, text: "Time: now".into() },
                ],
                offset_ms: 0,
            })
        );
        assert_eq!(to_lyrics("first line\nsecond line"), Some(Lyrics::Plain("first line\nsecond line".into())));
        assert_eq!(to_lyrics("[00:00.000] 作词 : X"), None, "credits only");
        assert_eq!(to_lyrics(""), None);
    }
}
