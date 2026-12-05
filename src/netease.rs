//! LyricSource adapter: NetEase Cloud Music's unofficial web API, searched after LRCLIB.
//! Often has Synced Lyrics for Chinese and Japanese songs that LRCLIB lacks. May stop working
//! without notice; failures just mean no candidates.

use crate::core::{Candidate, DURATION_TOLERANCE_MS, LyricSource};
use crate::lrc::{self, Lyrics};
use std::sync::OnceLock;
use std::time::Duration;

pub struct NetEase;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(serde::Deserialize)]
struct SearchResponse {
    code: Option<i64>,
    msg: Option<String>,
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
    code: Option<i64>,
    nolyric: Option<bool>,
    uncollected: Option<bool>,
    lrc: Option<LyricText>,
}
#[derive(serde::Deserialize)]
struct LyricText {
    lyric: Option<String>,
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| ureq::Agent::config_builder().timeout_global(Some(REQUEST_TIMEOUT)).build().into())
}

fn get<T: serde::de::DeserializeOwned>(url: &str, query: &[(&str, &str)]) -> Result<T, ureq::Error> {
    let mut req = agent().get(url);
    for (k, v) in query {
        req = req.query(*k, *v);
    }
    req.header("User-Agent", concat!("FloatLyric/", env!("CARGO_PKG_VERSION")))
        .header("Referer", "https://music.163.com/")
        .call()?
        .body_mut()
        .read_json()
}

/// Keeps only songs within `DURATION_TOLERANCE_MS` of `duration_ms`, with hits by `artist` first.
fn select_songs(mut songs: Vec<Song>, artist: &str, duration_ms: i64) -> Vec<Song> {
    songs.retain(|s| (s.duration - duration_ms).abs() <= DURATION_TOLERANCE_MS);
    songs.sort_by_key(|s| !s.artists.iter().any(|a| a.name.eq_ignore_ascii_case(artist)));
    songs
}

impl LyricSource for NetEase {
    fn name(&self) -> &'static str {
        "NetEase"
    }

    /// Searches by title alone: NetEase credits rarely match Spotify's ("鸣潮先约电台" for Wuthering
    /// Waves) and titles may be in simplified Chinese, so the duration check does the matching.
    /// Songs outside `DURATION_TOLERANCE_MS` are dropped before fetching lyrics, and hits by the
    /// track's artist come first. The title-only call (`artist: None`) is skipped: it would repeat
    /// the same search, and its exact-title rule would reject "尘外客" for "塵外客".
    fn search(&self, title: &str, artist: Option<&str>, duration_ms: i64) -> Vec<Candidate> {
        let Some(artist) = artist else { return Vec::new() };
        let found: Result<SearchResponse, _> =
            get("https://music.163.com/api/search/get", &[("s", title), ("type", "1"), ("limit", "5")]);
        let songs = match found {
            Ok(resp) if resp.code.is_none_or(|c| c == 200) => resp.result.map(|r| r.songs).unwrap_or_default(),
            Ok(resp) => {
                eprintln!(
                    "NetEase search rejected for {title}: code={} {}",
                    resp.code.unwrap_or_default(),
                    resp.msg.as_deref().unwrap_or("")
                );
                return Vec::new();
            }
            Err(e) => {
                eprintln!("NetEase search failed for {title}: {e}");
                return Vec::new();
            }
        };
        select_songs(songs, artist, duration_ms)
            .into_iter()
            .filter_map(|s| {
                let id = s.id.to_string();
                let resp: LyricResponse = get("https://music.163.com/api/song/lyric", &[("id", &id), ("lv", "1")])
                    .inspect_err(|e| eprintln!("NetEase lyrics failed for {}: {e}", s.name))
                    .ok()?;
                if let Some(code) = resp.code.filter(|&c| c != 200) {
                    eprintln!("NetEase lyrics rejected for {}: code={code}", s.name);
                    return None;
                }
                let lyrics = extract_lyrics(resp)?;
                Some(Candidate { track_name: s.name, duration_ms: s.duration, lyrics })
            })
            .collect()
    }
}

fn extract_lyrics(resp: LyricResponse) -> Option<Lyrics> {
    if resp.code.is_some_and(|c| c != 200) || resp.nolyric.unwrap_or(false) || resp.uncollected.unwrap_or(false) {
        return None;
    }
    to_lyrics(&resp.lrc?.lyric?)
}

/// Leading credit lines NetEase puts before the first sung line, e.g. "作词 : 栗稚子" or "母带：Someone".
/// Narrower than matching any colon so opening lyrics like "12:00 的鐘聲" or "Time: now" are kept.
fn is_credit_line(text: &str) -> bool {
    let Some((label, _)) = text.split_once(" : ").or_else(|| text.split_once('：')) else {
        return text.split_once(':').is_some_and(|(label, _)| {
            let label = label.trim();
            // "作词:X" without spaces; an all-ASCII label must be a known one so "Time: now" stays a lyric
            (!label.is_ascii() && is_credit_label(label))
                || matches!(
                    label.to_ascii_lowercase().as_str(),
                    "lyricist" | "lyrics" | "composer" | "arranger" | "producer" | "vocals" | "op" | "sp"
                )
        });
    };
    is_credit_label(label.trim())
}

fn is_credit_label(label: &str) -> bool {
    !label.is_empty()
        && label.chars().count() <= 12
        && !label.chars().any(|c| c.is_ascii_digit() || matches!(c, ',' | '，' | '.' | '。' | '!' | '！' | '?' | '？'))
}

fn is_json_metadata(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('{') && t.ends_with('}') && t.contains("\"t\"") && t.contains("\"c\"")
}

fn is_instrumental_notice(text: &str) -> bool {
    matches!(text.trim(), "纯音乐，请欣赏" | "純音樂，請欣賞")
}

/// NetEase's lyric text to Lyrics, without the credits it puts on the first lines
/// ("[00:00.000] 作词 : 栗稚子"), JSON metadata lines, or instrumental notices.
fn to_lyrics(text: &str) -> Option<Lyrics> {
    let parsed = lrc::parse(text);
    if !parsed.is_empty() {
        let lines: Vec<_> = parsed
            .into_iter()
            .skip_while(|l| l.text.is_empty() || is_credit_line(&l.text))
            .collect();
        if lines.is_empty() || (lines.len() == 1 && is_instrumental_notice(&lines[0].text)) {
            None
        } else {
            Some(Lyrics::Synced { lines, offset_ms: 0 })
        }
    } else {
        let plain: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !is_json_metadata(l))
            .collect();
        if plain.is_empty() || (plain.len() == 1 && is_instrumental_notice(plain[0])) {
            None
        } else {
            Some(Lyrics::Plain(plain.join("\n")))
        }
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

    #[test]
    fn opening_lyric_with_colon_is_kept() {
        assert_eq!(
            to_lyrics("[00:00.000] 作词:栗稚子\n[00:00.500] 编曲:X\n[00:01.000] 第一句"),
            Some(Lyrics::Synced { lines: vec![Line { time_ms: 1_000, text: "第一句".into() }], offset_ms: 0 }),
            "credits with an ASCII colon and no spaces"
        );
        let text = "[00:01.000] 12:00 的鐘聲\n[00:05.000] Time: now";
        assert_eq!(
            to_lyrics(text),
            Some(Lyrics::Synced {
                lines: vec![
                    Line { time_ms: 1_000, text: "12:00 的鐘聲".into() },
                    Line { time_ms: 5_000, text: "Time: now".into() },
                ],
                offset_ms: 0,
            })
        );
    }

    #[test]
    fn json_metadata_and_instrumental_notices_are_ignored() {
        let json_only = "{\"t\":0,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"X\"}]}\n{\"t\":1000,\"c\":[{\"tx\":\"作曲: \"},{\"tx\":\"Y\"}]}";
        assert_eq!(to_lyrics(json_only), None);
        assert_eq!(to_lyrics(&format!("{json_only}\nfirst line\nsecond line")), Some(Lyrics::Plain("first line\nsecond line".into())));
        assert_eq!(to_lyrics("[99:00.00]纯音乐，请欣赏"), None);
        assert_eq!(to_lyrics("纯音乐，请欣赏"), None);
    }

    #[test]
    fn extract_lyrics_skips_nolyric_uncollected_and_error_codes() {
        let lyric = || Some(LyricText { lyric: Some("[00:01.00]hello".into()) });
        assert!(extract_lyrics(LyricResponse { code: Some(200), nolyric: Some(true), uncollected: None, lrc: lyric() }).is_none());
        assert!(extract_lyrics(LyricResponse { code: Some(200), nolyric: None, uncollected: Some(true), lrc: lyric() }).is_none());
        assert!(extract_lyrics(LyricResponse { code: Some(-460), nolyric: None, uncollected: None, lrc: lyric() }).is_none());
        assert_eq!(
            extract_lyrics(LyricResponse { code: Some(200), nolyric: Some(false), uncollected: Some(false), lrc: lyric() }),
            Some(Lyrics::Synced { lines: vec![Line { time_ms: 1_000, text: "hello".into() }], offset_ms: 0 })
        );
    }

    #[test]
    fn select_songs_filters_by_duration_and_prioritizes_artist() {
        let song = |id, duration, artist: &str| Song {
            id,
            name: format!("Song {id}"),
            duration,
            artists: vec![Artist { name: artist.into() }],
        };
        let picked = select_songs(
            vec![
                song(1, 200_000, "Other"),
                song(2, 230_000, "Target"),
                song(3, 198_500, "target"),
                song(4, 195_000, "Other"),
            ],
            "Target",
            200_000,
        );
        let ids: Vec<u64> = picked.into_iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![3, 1]);
    }
}
