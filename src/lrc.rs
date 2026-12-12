//! LRC: `[mm:ss.xx]text` lines plus the `[offset:]` tag to and from Synced Lyrics; Plain Lyrics
//! are kept as untimed text. Enhanced LRC's `<mm:ss.xx>` word tags inside a line become its Word
//! Timing.

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub time_ms: i64,
    /// The line as shown, without word tags.
    pub text: String,
    /// Word Timing from enhanced LRC; empty for a plain line. The words' texts joined are `text`.
    pub words: Vec<Word>,
}

/// One timed piece of a line, from an enhanced LRC `<mm:ss.xx>` word tag.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// When the word starts, in ms after its line's `time_ms`, so whatever moves the line (a
    /// range shift, Tap Sync, the Offset) moves its words with it.
    pub delay_ms: i64,
    /// The word with the spaces after it. Empty for a tag that only marks where the word before
    /// it ends, such as the end time some files put after the last word.
    pub text: String,
}

impl Line {
    /// A line with no Word Timing.
    pub fn new(time_ms: i64, text: impl Into<String>) -> Line {
        Line {
            time_ms,
            text: text.into(),
            words: vec![],
        }
    }

    /// Which word is being sung at `position_ms` (on the line's clock, so with the Offset already
    /// added, as for lines): the last one started; `None` before the first, or with no Word Timing.
    pub fn sung_word(&self, position_ms: i64) -> Option<usize> {
        self.words
            .iter()
            .rposition(|w| self.time_ms.saturating_add(w.delay_ms) <= position_ms)
    }

    /// How far through `text` the singing is at `position_ms`, in UTF-16 units (DirectWrite's text
    /// positions). Each word fills linearly from its start to the next word's start. The last word
    /// ends at the line's end tag, else at `next_line_ms`, else at once. `None` with no Word Timing.
    pub fn sung_progress(&self, position_ms: i64, next_line_ms: Option<i64>) -> Option<f32> {
        let Some(i) = self.sung_word(position_ms) else {
            return (!self.words.is_empty()).then_some(0.0);
        };
        let units = |s: &str| s.encode_utf16().count() as f32;
        let before: f32 = self.words[..i].iter().map(|w| units(&w.text)).sum();
        let start = self.time_ms.saturating_add(self.words[i].delay_ms);
        let end = self.words.get(i + 1).map(|w| self.time_ms.saturating_add(w.delay_ms)).or(next_line_ms);
        let done = match end {
            Some(end) if end > start => ((position_ms - start) as f32 / (end - start) as f32).min(1.0),
            _ => 1.0,
        };
        // The spaces after a word fill with the next word's start, so a word's fill ends on its last glyph.
        Some(before + done * units(self.words[i].text.trim_end()))
    }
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
                offset + &lines.iter().map(|l| format!("[{}]{}\n", format_time(l.time_ms), body(l))).collect::<String>()
            }
            Lyrics::Plain(text) => text.clone(),
        }
    }
}

/// What follows a line's time tag in LRC: its text, or with Word Timing each word after its tag.
fn body(line: &Line) -> String {
    if line.words.is_empty() {
        return line.text.clone();
    }
    let tag = |w: &Word| {
        format!(
            "<{}>{}",
            format_time(line.time_ms.saturating_add(w.delay_ms)),
            w.text
        )
    };
    line.words.iter().map(tag).collect()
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
        let rest = rest.trim();
        let Some(words) = parse_words(rest).filter(|_| !times.is_empty()) else {
            out.extend(times.into_iter().map(|time_ms| Line::new(time_ms, rest)));
            continue;
        };
        // Word tags hold times on the song's clock, written for one of the line's times: the last
        // one at or before the first word (else the first). A repeat gets the same delays.
        let first_word = words.iter().find_map(|(t, _)| *t);
        let base = times
            .iter()
            .copied()
            .filter(|&t| first_word.is_some_and(|w| t <= w))
            .max();
        let base = base.unwrap_or(times[0]);
        let words: Vec<Word> = words
            .into_iter()
            .map(|(t, text)| Word {
                delay_ms: t.map_or(0, |t| t.saturating_sub(base)),
                text,
            })
            .collect();
        let text: String = words.iter().map(|w| w.text.as_str()).collect();
        let words = if text.is_empty() { vec![] } else { words }; // only tags: a blank line
        out.extend(times.into_iter().map(|time_ms| Line {
            time_ms,
            text: text.clone(),
            words: words.clone(),
        }));
    }
    out.sort_by_key(|l| l.time_ms); // stable: same-time lines keep file order
    out
}

/// Splits a line's text at its `<mm:ss.xx>` word tags into (song time, text) pieces; text before
/// the first tag gets no time (it starts with the line). The outer pieces come trimmed, so the
/// texts joined are the line's text without tags. `None`, so the line stays plain text as before
/// Word Timing existed, when there is no word tag, or one is broken (a `<` and a digit with no
/// time after them) or goes back in time.
fn parse_words(text: &str) -> Option<Vec<(Option<i64>, String)>> {
    let mut words = vec![(None, String::new())];
    let (mut rest, mut last) = (text, i64::MIN);
    while let Some(i) = rest.find('<') {
        let (before, tag) = (&rest[..i], &rest[i + 1..]);
        words.last_mut()?.1.push_str(before);
        if !tag.starts_with(|c: char| c.is_ascii_digit()) {
            words.last_mut()?.1.push('<'); // just a `<` in the lyrics
            rest = tag;
            continue;
        }
        let (time, after) = tag.split_once('>')?;
        last = parse_time(time).filter(|&t| t >= last)?;
        words.push((Some(last), String::new()));
        rest = after;
    }
    words.last_mut()?.1.push_str(rest);
    if words.len() == 1 {
        return None;
    }
    if words[0].1.is_empty() {
        words.remove(0);
    }
    for (_, w) in words.iter_mut() {
        w.drain(..w.len() - w.trim_start().len());
        if !w.is_empty() {
            break;
        }
    }
    for (_, w) in words.iter_mut().rev() {
        w.truncate(w.trim_end().len());
        if !w.is_empty() {
            break;
        }
    }
    Some(words)
}

/// `mm:ss.xx` (fraction optional, any number of digits) to milliseconds.
fn parse_time(tag: &str) -> Option<i64> {
    let (m, s) = tag.split_once(':')?;
    let secs: f64 = s.parse().ok()?;
    m.parse::<i64>()
        .ok()?
        .checked_mul(60_000)?
        .checked_add((secs * 1000.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(time_ms: i64, text: &str) -> Line {
        Line::new(time_ms, text)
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
            Line::new(1_230, "Hello"),
            Line::new(62_500, "世界"),
            Line::new(600_000, ""),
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
        let hello = || vec![Line::new(1_000, "Hello")];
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

#[cfg(test)]
mod word_tests {
    use super::*;

    fn word(delay_ms: i64, text: &str) -> Word {
        Word {
            delay_ms,
            text: text.into(),
        }
    }

    fn timed(time_ms: i64, words: Vec<Word>) -> Line {
        Line {
            time_ms,
            text: words.iter().map(|w| w.text.as_str()).collect(),
            words,
        }
    }

    #[test]
    fn plain_lines_and_lyrics_with_angle_brackets_are_read_as_before() {
        let lrc = "[ar:Someone]\n[00:01.00]I <3 you\n[00:02.00]<Intro> a < b > c\n[00:03.00]a<b\n[00:04.00]x <-1:00> y\n";
        assert_eq!(
            parse(lrc),
            vec![
                Line::new(1_000, "I <3 you"),
                Line::new(2_000, "<Intro> a < b > c"),
                Line::new(3_000, "a<b"),
                Line::new(4_000, "x <-1:00> y"),
            ]
        );
        let plain = "[offset:+250]\n[00:01.00]I <3 you\n[00:02.50]世界\n[10:00.00]\n";
        assert_eq!(
            Lyrics::from_lrc(plain).unwrap().to_lrc(),
            plain,
            "written back byte for byte"
        );
    }

    #[test]
    fn sung_progress_fills_each_word_from_its_start_to_the_next() {
        // "Hello big world": Hello at 10.0 s, big at 10.5 s, world at 11.2 s, singing ends at 12.0 s
        let line = timed(10_000, vec![word(0, "Hello "), word(500, "big "), word(1_200, "world"), word(2_000, "")]);
        let at = |ms| line.sung_progress(ms, Some(20_000));
        assert_eq!(at(9_000), Some(0.0), "before the first word: all dimmed");
        assert_eq!(at(10_000), Some(0.0));
        assert_eq!(at(10_250), Some(2.5), "halfway through Hello's 5 letters");
        assert_eq!(at(10_500), Some(6.0), "Hello and its space done, big starting");
        assert_eq!(at(11_600), Some(12.5), "halfway through world");
        assert_eq!(at(12_000), Some(15.0), "the end tag: the whole line");
        assert_eq!(at(15_000), Some(15.0), "stays full through the break");
        assert_eq!(Line::new(0, "plain").sung_progress(500, Some(1_000)), None);
    }

    #[test]
    fn without_an_end_tag_the_last_word_lasts_until_the_next_line() {
        let line = timed(0, vec![word(0, "a "), word(1_000, "long")]);
        assert_eq!(line.sung_progress(3_000, Some(5_000)), Some(4.0), "long: 2 of its 4 s");
        assert_eq!(line.sung_progress(3_000, None), Some(6.0), "the last line, no end known: filled at once");
    }

    #[test]
    fn sung_progress_counts_utf16_units_per_cjk_character() {
        let line = timed(0, vec![word(0, "風"), word(400, "起"), word(800, "時"), word(1_200, "")]);
        assert_eq!(line.sung_progress(600, None), Some(1.5));
        let emoji = timed(0, vec![word(0, "🎵"), word(1_000, "x")]);
        assert_eq!(emoji.sung_progress(1_000, None), Some(3.0), "an emoji is two UTF-16 units");
    }

    #[test]
    fn word_tags_become_word_timing_and_leave_the_text() {
        let lines = parse("[00:12.00]<00:12.00>Hello <00:12.50>big <00:13.20>world");
        let words = vec![word(0, "Hello "), word(500, "big "), word(1_200, "world")];
        assert_eq!(lines, vec![timed(12_000, words)]);
        assert_eq!(lines[0].text, "Hello big world");
    }

    #[test]
    fn a_trailing_tag_is_where_the_last_word_ends() {
        let lines = parse("[00:12.00]<00:12.00>Hello <00:12.50>world <00:14.00>");
        assert_eq!(
            lines,
            vec![timed(
                12_000,
                vec![word(0, "Hello "), word(500, "world"), word(2_000, "")]
            )]
        );
        assert_eq!(lines[0].text, "Hello world");
    }

    #[test]
    fn millisecond_fractions_and_text_before_the_first_tag() {
        assert_eq!(
            parse("[00:01.234]<00:01.234>a <00:01.567>b"),
            vec![timed(1_234, vec![word(0, "a "), word(333, "b")])]
        );
        assert_eq!(
            parse("[01:05.00]Oh <01:05.40>yeah"),
            vec![timed(65_000, vec![word(0, "Oh "), word(400, "yeah")])],
            "untagged words start with the line"
        );
        assert_eq!(
            parse("[00:01.00]  <00:01.10>  Hello <00:01.60>world  "),
            vec![timed(1_000, vec![word(100, "Hello "), word(600, "world")])],
            "outer spaces are trimmed like a plain line's"
        );
    }

    #[test]
    fn a_line_with_several_times_repeats_its_words_at_each() {
        let words = || vec![word(0, "La "), word(500, "la")];
        let expected = vec![timed(1_000, words()), timed(21_000, words())];
        assert_eq!(
            parse("[00:01.00][00:21.00]<00:01.00>La <00:01.50>la"),
            expected
        );
        assert_eq!(
            parse("[00:01.00][00:21.00]<00:21.00>La <00:21.50>la"),
            expected,
            "tags written for the repeat"
        );
    }

    #[test]
    fn cjk_words_without_spaces() {
        let lines = parse(
            "[00:01.00]<00:01.00>夜<00:01.30>に<00:01.60>駆<00:01.90>け<00:02.20>る<00:02.80>",
        );
        let words = vec![
            word(0, "夜"),
            word(300, "に"),
            word(600, "駆"),
            word(900, "け"),
            word(1_200, "る"),
            word(1_800, ""),
        ];
        assert_eq!(lines, vec![timed(1_000, words)]);
        assert_eq!(lines[0].text, "夜に駆ける");
        assert_eq!(
            parse("[00:05.00]<00:05.00>我<00:05.20>愛　<00:05.40>你")[0].text,
            "我愛　你"
        );
    }

    #[test]
    fn a_file_can_mix_plain_and_enhanced_lines() {
        let lrc = "[ti:Song]\n\n[00:09.00]<00:09.00>Second <00:09.50>line\n[00:01.00]First line\n[00:20.00]\n";
        assert_eq!(
            parse(lrc),
            vec![
                Line::new(1_000, "First line"),
                timed(9_000, vec![word(0, "Second "), word(500, "line")]),
                Line::new(20_000, ""),
            ]
        );
    }

    #[test]
    fn the_offset_moves_words_like_lines() {
        let lyrics =
            Lyrics::from_lrc("[offset:+500]\n[00:10.00]<00:10.00>a <00:11.00>b <00:12.00>\n")
                .unwrap();
        let Lyrics::Synced { lines, offset_ms } = lyrics else {
            panic!("synced")
        };
        assert_eq!(offset_ms, 500);
        // As for lines: the playback position plus the Offset, on the file's clock.
        let sung = |playback_ms: i64| lines[0].sung_word(playback_ms + offset_ms);
        assert_eq!(sung(9_400), None, "before the line");
        assert_eq!(sung(9_500), Some(0), "the first word 500 ms sooner");
        assert_eq!(sung(10_499), Some(0));
        assert_eq!(sung(10_500), Some(1));
        assert_eq!(sung(11_500), Some(2), "the end tag: the last word is over");
        assert_eq!(Line::new(0, "plain").sung_word(5_000), None);

        let late = |playback_ms: i64| lines[0].sung_word(playback_ms - 1_500);
        assert_eq!(
            (late(11_499), late(11_500), late(12_500)),
            (None, Some(0), Some(1)),
            "a negative Offset"
        );
    }

    #[test]
    fn moving_a_line_moves_its_words() {
        let mut lines = parse("[00:10.00]<00:10.00>a <00:10.50>b");
        lines[0].time_ms += 2_000; // as a range shift or Tap Sync does
        let moved = Lyrics::Synced {
            lines,
            offset_ms: 0,
        };
        assert_eq!(moved.to_lrc(), "[00:12.00]<00:12.00>a <00:12.50>b\n");
    }

    #[test]
    fn broken_word_tags_leave_the_line_plain() {
        for text in [
            "<00:01.00>Hello <00:1x.00>world",
            "<00:01.00>Hello <00:01.50world",
            "<00:01.00>Hello <00:02>world <00:05",
            "<00:02.00>back <00:01.00>in time",
            "<00:01.00>no <12>colon",
            "<00:01.00>huge <99999999999999999999:00>minutes",
            "<00:01.00>overflow <999999999999999:00>minutes",
            "<00:01.00>a <3 b",
            "<1:",
            "<",
        ] {
            assert_eq!(
                parse(&format!("[00:01.00]{text}")),
                vec![Line::new(1_000, text)],
                "{text}"
            );
        }
        assert_eq!(
            parse("<00:01.00>no line time"),
            vec![],
            "dropped, as a line with no time was before"
        );
    }

    #[test]
    fn empty_words() {
        assert_eq!(
            parse("[00:01.00]<00:01.00>Hello <00:01.50><00:02.00>world"),
            vec![timed(
                1_000,
                vec![word(0, "Hello "), word(500, ""), word(1_000, "world")]
            )],
            "a pause between two words"
        );
        assert_eq!(
            parse("[00:01.00]<00:01.00> <00:01.50>world"),
            vec![timed(1_000, vec![word(0, ""), word(500, "world")])]
        );
        assert_eq!(
            parse("[00:12.00]<00:12.00><00:13.00>"),
            vec![Line::new(12_000, "")],
            "only tags: a blank line"
        );
        assert_eq!(parse("[00:12.00]<00:12.00>  "), vec![Line::new(12_000, "")]);
    }

    #[test]
    fn word_timing_round_trips_through_lrc_text() {
        let lrc = "[offset:-200]\n[00:01.00]Plain\n[00:12.00]<00:12.00>Hello <00:12.50>world <00:14.00>\n[00:20.00]<00:20.00>夜<00:20.30>に\n";
        let lyrics = Lyrics::from_lrc(lrc).unwrap();
        assert_eq!(
            lyrics.to_lrc(),
            lrc.replace("world <", "world<"),
            "the space before the end tag is trimmed"
        );
        assert_eq!(Lyrics::from_lrc(&lyrics.to_lrc()), Some(lyrics));
        assert_eq!(
            Lyrics::from_lrc("[00:05.00]Oh <00:05.40>yeah")
                .unwrap()
                .to_lrc(),
            "[00:05.00]<00:05.00>Oh <00:05.40>yeah\n",
            "untagged text gets the line's time"
        );
    }

    #[test]
    fn check_accepts_enhanced_lines() {
        assert_eq!(
            check("[00:01.00]<00:01.00>Hello <00:01.50>world <00:02.00>\n[00:03.00]plain"),
            Ok(())
        );
    }

    #[test]
    fn extractor_word_timing_output_round_trips_into_word_timing() {
        // Mirrors extractor.lyrics.format_lrc output: English words, CJK single chars,
        // trailing end tag per trusted line, plain line when untrusted, and >3 s gap clear.
        let lrc = "\
[00:12.00]<00:12.00>Hello <00:12.50>big <00:13.20>world<00:14.00>
[00:15.00]Untrusted line
[00:20.00]<00:20.00>夜<00:20.30>に<00:20.60>駆<00:20.90>け<00:21.20>る<00:21.80>
[00:21.80]
";
        let lyrics = Lyrics::from_lrc(lrc).unwrap();
        let Lyrics::Synced { ref lines, offset_ms } = lyrics else {
            panic!("synced")
        };
        assert_eq!(offset_ms, 0);
        assert_eq!(
            lines,
            &vec![
                timed(
                    12_000,
                    vec![
                        word(0, "Hello "),
                        word(500, "big "),
                        word(1_200, "world"),
                        word(2_000, ""),
                    ]
                ),
                Line::new(15_000, "Untrusted line"),
                timed(
                    20_000,
                    vec![
                        word(0, "夜"),
                        word(300, "に"),
                        word(600, "駆"),
                        word(900, "け"),
                        word(1_200, "る"),
                        word(1_800, ""),
                    ]
                ),
                Line::new(21_800, ""),
            ]
        );
        assert_eq!(lines[0].sung_progress(13_600, Some(15_000)), Some(12.5));
        assert_eq!(lines[1].sung_progress(16_000, Some(20_000)), None);
        assert_eq!(lines[2].sung_progress(21_500, Some(21_800)), Some(4.5));
        assert_eq!(lyrics.to_lrc(), lrc);
    }
}
