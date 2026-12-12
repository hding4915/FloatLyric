//! LyricSource adapter: NetEase Cloud Music's unofficial web API, searched after LRCLIB.
//! Often has Synced Lyrics for Chinese and Japanese songs that LRCLIB lacks. May stop working
//! without notice; failures just mean no candidates.

use crate::core::{Candidate, DURATION_TOLERANCE_MS, LyricSource};
use crate::lrc::{self, Line, Lyrics, Word};
use std::sync::OnceLock;
use std::time::Duration;

pub struct NetEase;
/// NetEase's word-timed lyrics (`yrc`) source, tried before LRCLIB when `netease_word_timing` is on.
pub struct NetEaseWordTiming;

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
    yrc: Option<LyricText>,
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

/// Searches by title alone: NetEase credits rarely match Spotify's ("鸣潮先约电台" for Wuthering
/// Waves) and titles may be in simplified Chinese, so the duration check does the matching.
/// Songs outside `DURATION_TOLERANCE_MS` are dropped before fetching lyrics, and hits by the
/// track's artist come first. The title-only call (`artist: None`) is skipped: it would repeat
/// the same search, and its exact-title rule would reject "尘外客" for "塵外客".
fn search_netease(title: &str, artist: Option<&str>, duration_ms: i64, fetch: impl Fn(&Song) -> Option<Lyrics>) -> Vec<Candidate> {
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
            let lyrics = fetch(&s)?;
            Some(Candidate { track_name: s.name, duration_ms: s.duration, lyrics })
        })
        .collect()
}

impl LyricSource for NetEase {
    fn name(&self) -> &'static str {
        "NetEase"
    }

    fn search(&self, title: &str, artist: Option<&str>, duration_ms: i64) -> Vec<Candidate> {
        search_netease(title, artist, duration_ms, |s| {
            let id = s.id.to_string();
            let resp: LyricResponse = get("https://music.163.com/api/song/lyric", &[("id", &id), ("lv", "1")])
                .inspect_err(|e| eprintln!("NetEase lyrics failed for {}: {e}", s.name))
                .ok()?;
            if let Some(code) = resp.code.filter(|&c| c != 200) {
                eprintln!("NetEase lyrics rejected for {}: code={code}", s.name);
                return None;
            }
            extract_lyrics(resp)
        })
    }
}

impl LyricSource for NetEaseWordTiming {
    fn name(&self) -> &'static str {
        "NetEase"
    }

    fn search(&self, title: &str, artist: Option<&str>, duration_ms: i64) -> Vec<Candidate> {
        search_netease(title, artist, duration_ms, |s| {
            let id = s.id.to_string();
            let resp: LyricResponse = get("https://music.163.com/api/song/lyric/v1", &[("id", &id), ("yv", "1")])
                .inspect_err(|e| eprintln!("NetEase word timing failed for {}: {e}", s.name))
                .ok()?;
            if let Some(code) = resp.code.filter(|&c| c != 200) {
                eprintln!("NetEase word timing rejected for {}: code={code}", s.name);
                return None;
            }
            extract_yrc(resp)
        })
    }
}

fn extract_lyrics(resp: LyricResponse) -> Option<Lyrics> {
    if resp.code.is_some_and(|c| c != 200) || resp.nolyric.unwrap_or(false) || resp.uncollected.unwrap_or(false) {
        return None;
    }
    to_lyrics(&resp.lrc?.lyric?)
}

fn extract_yrc(resp: LyricResponse) -> Option<Lyrics> {
    if resp.code.is_some_and(|c| c != 200) || resp.nolyric.unwrap_or(false) || resp.uncollected.unwrap_or(false) {
        return None;
    }
    to_word_lyrics(&resp.yrc?.lyric?)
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

/// NetEase's `yrc` word-timed lyric text to Synced Lyrics with Word Timing and each line's
/// singing end. Drops JSON metadata lines, leading credit lines, and instrumental notices.
pub fn to_word_lyrics(text: &str) -> Option<Lyrics> {
    let mut parsed: Vec<Line> = text.lines().filter_map(parse_yrc_line).collect();
    parsed.sort_by_key(|l| l.time_ms);
    let lines: Vec<_> = parsed
        .into_iter()
        .skip_while(|l| l.text.is_empty() || is_credit_line(&l.text))
        .collect();
    if lines.is_empty() || (lines.len() == 1 && is_instrumental_notice(&lines[0].text)) {
        None
    } else {
        Some(Lyrics::Synced { lines, offset_ms: 0 })
    }
}

/// Parses one `yrc` line: `[startMs,durationMs](wordStartMs,wordDurMs,0)text...`.
fn parse_yrc_line(line: &str) -> Option<Line> {
    let rest = line.trim();
    if rest.is_empty() || is_json_metadata(rest) {
        return None;
    }
    let (header, mut rest) = rest.strip_prefix('[')?.split_once(']')?;
    let (start_s, dur_s) = header.split_once(',')?;
    let start_ms: i64 = start_s.parse().ok().filter(|&n| n >= 0)?;
    let duration_ms: i64 = dur_s.parse().ok().filter(|&n| n >= 0)?;

    let mut words: Vec<Word> = Vec::new();
    let mut last_delay = 0i64;
    while let Some(i) = rest.find('(') {
        let (before, after_paren) = (&rest[..i], &rest[i + 1..]);
        if let Some(last) = words.last_mut() {
            last.text.push_str(before);
        }
        if let Some((w_start, after_tag)) = parse_yrc_word_tag(after_paren) {
            let delay_ms = (w_start - start_ms).max(last_delay);
            last_delay = delay_ms;
            words.push(Word { delay_ms, text: String::new() });
            rest = after_tag;
        } else {
            if let Some(last) = words.last_mut() {
                last.text.push('(');
            }
            rest = after_paren;
        }
    }
    if let Some(last) = words.last_mut() {
        last.text.push_str(rest);
    }
    for w in &mut words {
        w.text.drain(..w.text.len() - w.text.trim_start().len());
        if !w.text.is_empty() {
            break;
        }
    }
    for w in words.iter_mut().rev() {
        w.text.truncate(w.text.trim_end().len());
        if !w.text.is_empty() {
            break;
        }
    }
    if words.iter().all(|w| w.text.is_empty()) {
        return None;
    }
    // Restore spaces between adjacent Latin-script word pieces that arrived without spaces
    // (e.g. "La"/"vie"/"en"/"rose"), while keeping contractions like "it"/"’"/"s" joined.
    for i in 0..words.len() {
        let needs_space = !words[i].text.is_empty()
            && words[i].text.chars().last().is_some_and(is_latin_word_char)
            && words[i + 1..]
                .iter()
                .find(|w| !w.text.is_empty())
                .is_some_and(|next| next.text.chars().next().is_some_and(is_latin_word_char));
        if needs_space {
            words[i].text.push(' ');
        }
    }
    words.push(Word { delay_ms: duration_ms.max(last_delay), text: String::new() });
    let text: String = words.iter().map(|w| w.text.as_str()).collect();
    Some(Line { time_ms: start_ms, text, words })
}

/// Parses `startMs,durMs,0)` immediately after `(`, returning `(start_ms, rest)`.
fn parse_yrc_word_tag(s: &str) -> Option<(i64, &str)> {
    let (inside, rest) = s.split_once(')')?;
    let mut nums = inside.split(',');
    let start: i64 = nums.next()?.parse().ok().filter(|&n| n >= 0)?;
    let _dur: i64 = nums.next()?.parse().ok().filter(|&n| n >= 0)?;
    let _flag: i64 = nums.next()?.parse().ok()?;
    nums.next().is_none().then_some((start, rest))
}

fn is_latin_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || (c.is_alphabetic() && matches!(c, '\u{00C0}'..='\u{024F}' | '\u{1E00}'..='\u{1EFF}'))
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
                    Line::new(33_297, "垂眸见 故城尽焚"),
                    Line::new(37_666, "Time: now"),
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
            Some(Lyrics::Synced { lines: vec![Line::new(1_000, "第一句")], offset_ms: 0 }),
            "credits with an ASCII colon and no spaces"
        );
        let text = "[00:01.000] 12:00 的鐘聲\n[00:05.000] Time: now";
        assert_eq!(
            to_lyrics(text),
            Some(Lyrics::Synced {
                lines: vec![
                    Line::new(1_000, "12:00 的鐘聲"),
                    Line::new(5_000, "Time: now"),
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
        let yrc = || Some(LyricText { lyric: Some("[1000,500](1000,500,0)hello".into()) });
        assert!(extract_lyrics(LyricResponse { code: Some(200), nolyric: Some(true), uncollected: None, lrc: lyric(), yrc: None }).is_none());
        assert!(extract_lyrics(LyricResponse { code: Some(200), nolyric: None, uncollected: Some(true), lrc: lyric(), yrc: None }).is_none());
        assert!(extract_lyrics(LyricResponse { code: Some(-460), nolyric: None, uncollected: None, lrc: lyric(), yrc: None }).is_none());
        assert_eq!(
            extract_lyrics(LyricResponse { code: Some(200), nolyric: Some(false), uncollected: Some(false), lrc: lyric(), yrc: None }),
            Some(Lyrics::Synced { lines: vec![Line::new(1_000, "hello")], offset_ms: 0 })
        );
        assert!(extract_yrc(LyricResponse { code: Some(200), nolyric: Some(true), uncollected: None, lrc: None, yrc: yrc() }).is_none());
        assert!(extract_yrc(LyricResponse { code: Some(-460), nolyric: None, uncollected: None, lrc: None, yrc: yrc() }).is_none());
        assert!(extract_yrc(LyricResponse { code: Some(200), nolyric: None, uncollected: None, lrc: lyric(), yrc: None }).is_none());
        assert!(extract_yrc(LyricResponse { code: Some(200), nolyric: Some(false), uncollected: Some(false), lrc: None, yrc: yrc() }).is_some());
    }

    #[test]
    fn yrc_vanilla_twilight_sample_parses_words_singing_end_and_round_trips() {
        let sample = "\
{\"t\":0,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"Young\"}]}
{\"t\":210,\"c\":[{\"tx\":\"作曲: \"},{\"tx\":\"Young\"}]}
[420,2550](420,270,0)The (690,510,0)stars (1200,330,0)lean (1530,420,0)down (1950,60,0)to (2010,510,0)kiss (2520,450,0)you
[3210,2640](3210,180,0)And (3390,270,0)I (3660,450,0)lie (4110,810,0)awake (4920,90,0)and (5010,420,0)miss (5430,420,0)you";
        let lyrics = to_word_lyrics(sample).expect("parsed");
        let Lyrics::Synced { lines, offset_ms } = &lyrics else { panic!("synced") };
        assert_eq!(*offset_ms, 0);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, 420);
        assert_eq!(lines[0].text, "The stars lean down to kiss you");
        assert_eq!(
            lines[0].words,
            vec![
                Word { delay_ms: 0, text: "The ".into() },
                Word { delay_ms: 270, text: "stars ".into() },
                Word { delay_ms: 780, text: "lean ".into() },
                Word { delay_ms: 1_110, text: "down ".into() },
                Word { delay_ms: 1_530, text: "to ".into() },
                Word { delay_ms: 1_590, text: "kiss ".into() },
                Word { delay_ms: 2_100, text: "you".into() },
                Word { delay_ms: 2_550, text: String::new() },
            ]
        );
        // Caches as enhanced LRC with a trailing end tag per line.
        assert_eq!(
            lyrics.to_lrc(),
            "[00:00.42]<00:00.42>The <00:00.69>stars <00:01.20>lean <00:01.53>down <00:01.95>to <00:02.01>kiss <00:02.52>you<00:02.97>\n\
             [00:03.21]<00:03.21>And <00:03.39>I <00:03.66>lie <00:04.11>awake <00:04.92>and <00:05.01>miss <00:05.43>you<00:05.85>\n"
        );
        assert_eq!(Lyrics::from_lrc(&lyrics.to_lrc()), Some(lyrics));
    }

    #[test]
    fn yrc_la_vie_en_rose_sample_restores_latin_spaces_and_keeps_contractions_joined() {
        let sample = "\
{\"t\":-1000,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"Louiguy\"},{\"tx\":\"/\"},{\"tx\":\"Édith Piaf\"}]}
{\"t\":-500,\"c\":[{\"tx\":\"作曲: \"},{\"tx\":\"Louiguy\"},{\"tx\":\"/\"},{\"tx\":\"Édith Piaf\"}]}
[0,13195](0,455,0)La(910,455,0)vie(1820,455,0)en(2730,455,0)rose(3640,455,0)（(4095,455,0)玫(4550,455,0)瑰(5005,455,0)人(5460,455,0)生(6825,455,0)-(7735,455,0)Edith(8645,455,0)Piaf
[13671,2810](13671,240,0)Des (13911,300,0)yeux (14211,250,0)qui (14461,280,0)font (14741,340,0)baiser (15081,280,0)les (15361,1120,0)miens ";
        let Lyrics::Synced { lines, .. } = to_word_lyrics(sample).expect("parsed") else { panic!("synced") };
        assert_eq!(lines[0].text, "La vie en rose（玫瑰人生-Edith Piaf");
        assert_eq!(lines[0].words[0], Word { delay_ms: 0, text: "La ".into() });
        assert_eq!(lines[0].words[3], Word { delay_ms: 2_730, text: "rose".into() });
        assert_eq!(lines[0].words.last(), Some(&Word { delay_ms: 13_195, text: String::new() }));
        assert_eq!(lines[1].text, "Des yeux qui font baiser les miens", "trailing space trimmed");
        assert_eq!(lines[1].words.last(), Some(&Word { delay_ms: 2_810, text: String::new() }));

        // Pieces of one word like `it` `’` `s` or `don` `'` `t` must not be split apart.
        let contraction = "[1000,1500](1000,200,0)it(1200,50,0)’(1250,250,0)s(1500,300,0)don(1800,50,0)'(1850,200,0)t";
        let Lyrics::Synced { lines, .. } = to_word_lyrics(contraction).expect("parsed") else { panic!("synced") };
        assert_eq!(lines[0].text, "it’s don't");
    }

    #[test]
    fn yrc_gu_yong_zhe_sample_drops_json_and_copyright_credits() {
        let sample = "\
{\"t\":0,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"唐恬\"}]}
{\"t\":0,\"c\":[{\"tx\":\"作曲: \"},{\"tx\":\"钱雷\"}]}
[1,4890](1,270,0)词(270,270,0)版(540,270,0)权(810,270,0)管(1080,270,0)理(1350,270,0)方(1620,270,0)：(1890,270,0)北(2160,270,0)京(2430,270,0)梦(2700,270,0)织(2970,270,0)音(3240,270,0)传(3510,270,0)媒(3780,270,0)有(4050,270,0)限(4320,280,0)公(4600,290,0)司
[11140,3260](11140,270,0)录(11410,270,0)音(11680,270,0)作(11950,270,0)品(12220,270,0)及(12490,270,0)MV(12760,270,0)版(13030,270,0)权(13300,270,0)：(13570,270,0)EAS (13840,270,0)MUSIC (14110,290,0)LTD
[19560,2750](19560,270,0)出(19830,270,0)品(20100,270,0)监(20370,270,0)制(20640,270,0)：(20910,270,0)霍(21180,270,0)锦 (21450,270,0)卢(21720,270,0)泓(21990,320,0)宇
[22310,4300](22310,2880,0)都 (25190,310,0)是(25500,290,0)勇(25790,230,0)敢(26020,590,0)的";
        let Lyrics::Synced { lines, .. } = to_word_lyrics(sample).expect("parsed") else { panic!("synced") };
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].time_ms, 22_310);
        assert_eq!(lines[0].text, "都 是勇敢的");
        assert_eq!(
            lines[0].words,
            vec![
                Word { delay_ms: 0, text: "都 ".into() },
                Word { delay_ms: 2_880, text: "是".into() },
                Word { delay_ms: 3_190, text: "勇".into() },
                Word { delay_ms: 3_480, text: "敢".into() },
                Word { delay_ms: 3_710, text: "的".into() },
                Word { delay_ms: 4_300, text: String::new() },
            ]
        );
        assert_eq!(to_word_lyrics("[99000,1000](99000,1000,0)纯音乐，请欣赏"), None);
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
