//! LRC parsing: `[mm:ss.xx]text` lines into Synced Lyrics.

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub time_ms: i64,
    pub text: String,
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
