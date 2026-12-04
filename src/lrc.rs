//! LRC: `[mm:ss.xx]text` lines plus the `[offset:]` tag to and from Synced Lyrics; Plain Lyrics
//! are kept as untimed text.

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub time_ms: i64,
    pub text: String,
}

/// What a lookup finds: Synced Lyrics, or Plain Lyrics kept for later (Estimated Timing, Tap Sync).
#[derive(Debug, Clone, PartialEq)]
pub enum Lyrics {
    /// `offset_ms`: the Offset, as in LRC's `[offset:]`: positive shows every line that much sooner.
    Synced { lines: Vec<Line>, offset_ms: i64 },
    Plain(String),
}

impl Lyrics {
    /// Reads a `.lrc` file: any timed line makes it Synced; otherwise non-blank text is Plain.
    pub fn from_lrc(text: &str) -> Option<Lyrics> {
        let lines = parse(text);
        if !lines.is_empty() {
            Some(Lyrics::Synced { lines, offset_ms: parse_offset(text) })
        } else {
            (!text.trim().is_empty()).then(|| Lyrics::Plain(text.into()))
        }
    }

    pub fn to_lrc(&self) -> String {
        match self {
            Lyrics::Synced { lines, offset_ms } => {
                let offset = if *offset_ms == 0 { String::new() } else { format!("[offset:{offset_ms:+}]\n") };
                offset + &lines.iter().map(|l| format!("[{}]{}\n", format_time(l.time_ms), l.text)).collect::<String>()
            }
            Lyrics::Plain(text) => text.clone(),
        }
    }
}

/// The `[offset:±ms]` tag's value; 0 when absent or unreadable.
fn parse_offset(text: &str) -> i64 {
    text.lines()
        .find_map(|l| l.trim().strip_prefix("[offset:")?.strip_suffix(']')?.trim().parse().ok())
        .unwrap_or(0)
}

/// Milliseconds to `mm:ss.xx` (centiseconds, rounded).
pub fn format_time(ms: i64) -> String {
    let cs = (ms + 5) / 10;
    format!("{:02}:{:02}.{:02}", cs / 6_000, cs / 100 % 60, cs % 100)
}

/// Whether the Edit Lyrics tab may save `text`: `Err((line number from 1, the line))` for the first
/// line that would be misread: a time tag that doesn't parse, or in Synced Lyrics a line with no
/// time (not a `[tag:value]`), which `parse` would drop.
pub fn check(text: &str) -> Result<(), (usize, String)> {
    let synced = !parse(text).is_empty();
    for (i, line) in text.lines().enumerate() {
        let t = line.trim();
        let ok = if t.starts_with('[') && t[1..].starts_with(|c: char| c.is_ascii_digit()) {
            !parse(t).is_empty()
        } else {
            t.is_empty() || !synced || (t.starts_with('[') && t.ends_with(']') && t.contains(':'))
        };
        if !ok {
            return Err((i + 1, t.to_string()));
        }
    }
    Ok(())
}

pub fn parse(text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    for l in text.lines() {
        let mut rest = l.trim();
        let mut times = Vec::new();
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            let Some(t) = parse_time(tag) else { break };
            times.push(t);
            rest = after;
        }
        out.extend(times.into_iter().map(|time_ms| Line { time_ms, text: rest.trim().into() }));
    }
    out.sort_by_key(|l| l.time_ms); // stable: same-time lines keep file order
    out
}

/// `mm:ss.xx` (fraction optional, any number of digits) to milliseconds.
fn parse_time(tag: &str) -> Option<i64> {
    let (m, s) = tag.split_once(':')?;
    let secs: f64 = s.parse().ok()?;
    Some(m.parse::<i64>().ok()? * 60_000 + (secs * 1000.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(time_ms: i64, text: &str) -> Line {
        Line { time_ms, text: text.into() }
    }

    #[test]
    fn parses_timed_lines() {
        assert_eq!(
            parse("[00:12.34]Hello\n[01:02.5]世界"),
            vec![line(12_340, "Hello"), line(62_500, "世界")]
        );
    }

    #[test]
    fn skips_metadata_and_expands_multi_timestamp_lines_in_time_order() {
        let lrc = "[ar:Someone]\n[ti:Song]\n\n[00:01.00][00:10.00]Chorus\n[00:05.00]Verse\n[00:12.00]";
        assert_eq!(
            parse(lrc),
            vec![line(1_000, "Chorus"), line(5_000, "Verse"), line(10_000, "Chorus"), line(12_000, "")]
        );
    }
}

#[cfg(test)]
mod check_tests {
    use super::*;

    #[test]
    fn good_synced_and_plain_text_pass() {
        assert_eq!(check("[ar:Someone]
[offset:+500]

[00:01.00]Hello
[00:02.5][00:09]Chorus
[00:12.00]"), Ok(()));
        assert_eq!(check("first line
[Chorus]
second line"), Ok(()), "Plain Lyrics have no times to get wrong");
    }

    #[test]
    fn a_broken_time_or_an_untimed_line_among_timed_ones_is_pointed_out() {
        assert_eq!(check("[00:01.00]ok
[00:1x.00]typo"), Err((2, "[00:1x.00]typo".into())));
        assert_eq!(check("[00:01.00]ok

forgot the time
[00:03.00]ok"), Err((3, "forgot the time".into())), "would be dropped silently");
        assert_eq!(check("[0:61.5]fine
[00:02.00"), Err((2, "[00:02.00".into())));
    }
}

#[cfg(test)]
mod write_tests {
    use super::*;

    #[test]
    fn synced_lyrics_round_trip_through_lrc_text() {
        let synced = Lyrics::Synced { lines: vec![
            Line { time_ms: 1_230, text: "Hello".into() },
            Line { time_ms: 62_500, text: "世界".into() },
            Line { time_ms: 600_000, text: "".into() },
        ], offset_ms: 0 };
        assert_eq!(synced.to_lrc(), "[00:01.23]Hello\n[01:02.50]世界\n[10:00.00]\n");
        assert_eq!(Lyrics::from_lrc(&synced.to_lrc()), Some(synced));
    }

    #[test]
    fn plain_lyrics_round_trip_and_empty_text_is_no_lyrics() {
        let plain = Lyrics::Plain("first line\n[Chorus]\nsecond line".into());
        assert_eq!(Lyrics::from_lrc(&plain.to_lrc()), Some(plain));
        assert_eq!(Lyrics::from_lrc(" \n"), None);
    }

    #[test]
    fn offset_tag_round_trips_and_is_left_out_when_zero() {
        let hello = || vec![Line { time_ms: 1_000, text: "Hello".into() }];
        let lyrics = Lyrics::from_lrc("[ar:Someone]\n[offset:+500]\n[00:01.00]Hello\n").unwrap();
        assert_eq!(lyrics, Lyrics::Synced { lines: hello(), offset_ms: 500 });
        assert_eq!(lyrics.to_lrc(), "[offset:+500]\n[00:01.00]Hello\n");

        let late = Lyrics::Synced { lines: hello(), offset_ms: -1_500 };
        assert_eq!(Lyrics::from_lrc(&late.to_lrc()), Some(late));

        let none = Lyrics::from_lrc("[00:01.00]Hello").unwrap();
        assert_eq!(none, Lyrics::Synced { lines: hello(), offset_ms: 0 });
        assert_eq!(none.to_lrc(), "[00:01.00]Hello\n");
    }
}
