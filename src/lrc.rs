//! LRC: `[mm:ss.xx]text` lines to and from Synced Lyrics; Plain Lyrics are kept as untimed text.

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub time_ms: i64,
    pub text: String,
}

/// What a lookup finds: Synced Lyrics, or Plain Lyrics kept for later (Estimated Timing, Tap Sync).
#[derive(Debug, Clone, PartialEq)]
pub enum Lyrics {
    Synced(Vec<Line>),
    Plain(String),
}

impl Lyrics {
    /// Reads a `.lrc` file: any timed line makes it Synced; otherwise non-blank text is Plain.
    pub fn from_lrc(text: &str) -> Option<Lyrics> {
        let lines = parse(text);
        if !lines.is_empty() {
            Some(Lyrics::Synced(lines))
        } else {
            (!text.trim().is_empty()).then(|| Lyrics::Plain(text.into()))
        }
    }

    pub fn to_lrc(&self) -> String {
        match self {
            Lyrics::Synced(lines) => lines.iter().map(|l| format!("[{}]{}
", format_time(l.time_ms), l.text)).collect(),
            Lyrics::Plain(text) => text.clone(),
        }
    }
}

/// Milliseconds to `mm:ss.xx` (centiseconds, rounded).
fn format_time(ms: i64) -> String {
    let cs = (ms + 5) / 10;
    format!("{:02}:{:02}.{:02}", cs / 6_000, cs / 100 % 60, cs % 100)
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
mod write_tests {
    use super::*;

    #[test]
    fn synced_lyrics_round_trip_through_lrc_text() {
        let synced = Lyrics::Synced(vec![
            Line { time_ms: 1_230, text: "Hello".into() },
            Line { time_ms: 62_500, text: "世界".into() },
            Line { time_ms: 600_000, text: "".into() },
        ]);
        assert_eq!(synced.to_lrc(), "[00:01.23]Hello\n[01:02.50]世界\n[10:00.00]\n");
        assert_eq!(Lyrics::from_lrc(&synced.to_lrc()), Some(synced));
    }

    #[test]
    fn plain_lyrics_round_trip_and_empty_text_is_no_lyrics() {
        let plain = Lyrics::Plain("first line\n[Chorus]\nsecond line".into());
        assert_eq!(Lyrics::from_lrc(&plain.to_lrc()), Some(plain));
        assert_eq!(Lyrics::from_lrc(" \n"), None);
    }
}
