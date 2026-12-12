//! The testable core: Now Playing and lyric events in, what the Lyric Bar shows (and effects) out.
//! Pure: no OS, no network. Time is injected as `now_ms` (the Clock port), in the same
//! epoch as `NowPlaying::updated_at_ms` (Unix ms).

use crate::i18n::{Lang, S};
use crate::lrc::{Line, Lyrics};

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    /// 0: the player reports no timeline, so lyrics are never looked up or shown for it.
    pub duration_ms: i64,
}

/// One snapshot of the followed player's session, as the MediaSource reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    pub track: Track,
    /// Empty when SMTC reports none. Not part of `Track`: lyrics don't depend on it.
    pub album: String,
    pub position_ms: i64,
    /// When `position_ms` was true (SMTC LastUpdatedTime), not when we received it.
    pub updated_at_ms: i64,
    pub playing: bool,
}

/// What the Lyric Bar shows.
#[derive(Debug, Clone, PartialEq)]
pub struct BarText {
    /// `None`: no lyric line yet (or none found), only Track Info.
    pub lyric: Option<String>,
    /// Track Info: title · artist, and · album when there is one.
    pub info: String,
    /// With Word Timing: how far through `lyric` the singing is, in UTF-16 units, filled smoothly
    /// within a word; the Lyric Bar draws up to there in full colour and the rest dimmed.
    pub sung: Option<f32>,
}

impl NowPlaying {
    /// Playback position at `now_ms`, interpolated from the last report while playing.
    pub fn position_at(&self, now_ms: i64) -> i64 {
        self.position_ms + if self.playing { now_ms - self.updated_at_ms } else { 0 }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// `None`: no session followed.
    NowPlaying(Option<NowPlaying>),
    /// `None`: no lyrics found for this track.
    LyricsResolved(Track, Option<Lyrics>),
    /// The `hide_when_paused` setting from config.toml.
    HideWhenPaused(bool),
    /// The `word_highlight` setting from config.toml.
    WordHighlight(bool),
    /// The show/hide hotkey.
    ToggleShown,
    /// Enter or leave Tap Sync (hotkey or Menu). Leaving before the last line saves nothing.
    TapSync,
    /// The "next line" hotkey, pressed at Clock time `now_ms`: the marked line starts here.
    TapNext(i64),
    /// The "undo" hotkey: removes the last tap (and may rewind, see `TapOptions`).
    TapUndo,
    /// From config.toml: undo rewinds Spotify to a second before the line before the undone one;
    /// entering Tap Sync rewinds to 0:00.
    TapOptions { undo_rewinds: bool, from_start: bool },
    /// The UI language, for FloatLyric's own words on the Lyric Bar.
    Language(Lang),
    /// An Offset hotkey: change the current track's Offset by this many ms (positive: lines sooner).
    ShiftOffset(i64),
    /// The Menu's "generate lyrics for this track".
    GenerateLyrics,
    /// A progress line from the running Lyric Extractor.
    GenerateProgress(Track, String),
    /// The Lyric Extractor failed (its reason is reported separately).
    GenerateFailed(Track),
    /// The next-candidate hotkey or Menu item: the current lyrics are the wrong song.
    NextCandidate,
    /// Every LRCLIB match for the track, from `candidates`.
    CandidatesResolved(Track, Vec<Lyrics>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    FetchLyrics(Track),
    /// Run `candidates` and send `Event::CandidatesResolved`.
    FetchCandidates(Track),
    /// Write these Local Lyrics for the track (the LyricStore's `save`).
    SaveLyrics(Track, Lyrics),
    /// Run the Lyric Extractor on the track's Plain Lyrics (the text).
    RunExtractor(Track, String),
    /// Move Spotify's playback position to this many ms.
    Seek(i64),
}

/// Port: where Now Playing comes from (SMTC: Spotify's session, or with `any_player` any player's).
pub trait MediaSource {
    /// `None`: no session followed, or nothing loaded in it.
    fn now_playing(&self, any_player: bool) -> Option<NowPlaying>;
    /// Moves the playback position of the player last read (Tap Sync undo, the Timing tab). Best effort.
    fn seek(&self, position_ms: i64);
}

/// One search result from the LyricSource.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub track_name: String,
    pub duration_ms: i64,
    pub lyrics: Lyrics,
}

/// Maximum allowed difference between a candidate's duration and the playing track's duration.
pub const DURATION_TOLERANCE_MS: i64 = 2_000;

/// Port: one online lyrics source (LRCLIB, NetEase). Blocking; the shell runs it off the main loop.
pub trait LyricSource {
    /// Shown in the Edit Lyrics tab: "LRCLIB", "NetEase".
    fn name(&self) -> &'static str;
    /// `artist: None` searches by title only. `duration_ms` lets multi-step sources skip songs
    /// outside `DURATION_TOLERANCE_MS` before fetching lyrics. Results without any lyrics are left out.
    fn search(&self, title: &str, artist: Option<&str>, duration_ms: i64) -> Vec<Candidate>;
}

/// Port: Local Lyrics in the Lyrics Folder.
pub trait LyricStore {
    fn load(&self, track: &Track) -> Option<Lyrics>;
    fn save(&self, track: &Track, lyrics: &Lyrics);
}

/// The lookup order: Local Lyrics; else each source in turn (LRCLIB, then NetEase) by raw title +
/// artist, by cleaned title + artist, then by cleaned title alone (exact title match only, since SMTC
/// artist credits often differ from the source's). Duration must match within 2 s. Synced from any
/// source beats Plain, so a later source is searched only when no earlier one had Synced Lyrics.
/// What's found is cached. Also returns where it came from: `LOCAL` or the source's name.
pub fn lookup<S: LyricSource + ?Sized>(track: &Track, store: &impl LyricStore, sources: &[&S]) -> Option<(Lyrics, &'static str)> {
    if let Some(local) = store.load(track) {
        return Some((local, LOCAL));
    }
    let mut plain = None;
    for found in sources.iter().flat_map(|source| source_matches(track, *source).map(|l| (l, source.name()))) {
        match found.0 {
            Lyrics::Synced { .. } => {
                store.save(track, &found.0);
                return Some(found);
            }
            Lyrics::Plain(_) => plain = plain.or(Some(found)),
        }
    }
    if let Some((p, _)) = &plain {
        store.save(track, p);
    }
    plain
}

/// `lookup`'s source name for Local Lyrics.
pub const LOCAL: &str = "Local";

/// Every match `lookup` would accept, best first (Synced before Plain), without duplicates.
/// Runs all the searches, so only call it when the user asks for the next candidate.
pub fn candidates<S: LyricSource + ?Sized>(track: &Track, sources: &[&S]) -> Vec<Lyrics> {
    let (mut found, plain): (Vec<_>, Vec<_>) = matches(track, sources).partition(|l| matches!(l, Lyrics::Synced { .. }));
    found.extend(plain);
    let mut unique = Vec::new();
    for l in found {
        if !unique.contains(&l) {
            unique.push(l);
        }
    }
    unique
}

/// The searches of the lookup order, source by source, run lazily.
fn matches<'a, S: LyricSource + ?Sized>(track: &'a Track, sources: &'a [&'a S]) -> impl Iterator<Item = Lyrics> + 'a {
    sources.iter().flat_map(move |source| source_matches(track, *source))
}

/// One source's searches, yielding lyrics whose duration (and, for the title-only search, exact
/// title) match.
fn source_matches<'a, S: LyricSource + ?Sized>(track: &'a Track, source: &'a S) -> impl Iterator<Item = Lyrics> + 'a {
    let cleaned = clean_title(&track.title);
    let mut searches = vec![(track.title.as_str(), Some(track.artist.as_str()))];
    if cleaned != track.title {
        searches.push((cleaned, Some(&track.artist)));
    }
    searches.push((cleaned, None));
    searches.into_iter().flat_map(move |(title, artist)| {
        source
            .search(title, artist, track.duration_ms)
            .into_iter()
            .filter(move |c| (c.duration_ms - track.duration_ms).abs() <= DURATION_TOLERANCE_MS && (artist.is_some() || c.track_name == title))
            .map(|c| c.lyrics)
    })
}

/// The title without version decorations: everything from the first " - " ("- Remastered 2011",
/// "- Live"), then trailing "(...)" / "[...]" groups ("(feat. X)"). Never returns an empty title.
pub fn clean_title(title: &str) -> &str {
    let mut t = title.split(" - ").next().unwrap_or(title).trim_end();
    while let Some(open) = t.strip_suffix(')').and_then(|r| r.rfind('(')).or_else(|| t.strip_suffix(']').and_then(|r| r.rfind('['))) {
        let shorter = t[..open].trim_end();
        if shorter.is_empty() {
            break;
        }
        t = shorter;
    }
    t
}

/// `lines` with `range` (indexes, in time order) moved by `delta_ms`, stopped at the neighbouring
/// lines (and 0:00) so the order never changes. Overhanging word/end tags at the boundary are
/// clamped to the next line's start so they never overlap into it.
pub fn shift_range(lines: &[Line], range: std::ops::RangeInclusive<usize>, delta_ms: i64) -> Vec<Line> {
    let (first, last) = (*range.start(), *range.end());
    let lower = if first == 0 { 0 } else { lines[first - 1].time_ms };
    let upper = lines.get(last + 1).map_or(i64::MAX, |l| l.time_ms);
    let delta = delta_ms.clamp(lower - lines[first].time_ms, upper - lines[last].time_ms);
    let mut out = lines.to_vec();
    out[range].iter_mut().for_each(|l| l.time_ms += delta);
    if first > 0 {
        let next_start = out[first].time_ms;
        clamp_words_to(&mut out[first - 1], next_start);
    }
    if let Some(next_start) = out.get(last + 1).map(|l| l.time_ms) {
        clamp_words_to(&mut out[last], next_start);
    }
    out
}

fn clamp_words_to(line: &mut Line, limit_ms: i64) {
    let max_delay = (limit_ms - line.time_ms).max(0);
    for w in &mut line.words {
        w.delay_ms = w.delay_ms.min(max_delay);
    }
}

/// Estimated Timing: non-blank lines of Plain Lyrics spread evenly over the track's duration.
fn estimated_timing(text: &str, duration_ms: i64) -> Vec<Line> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let n = lines.len() as i64;
    lines.into_iter().zip(0..).map(|(l, i)| Line::new(i * duration_ms / n, l)).collect()
}

#[derive(Default)]
pub struct Core {
    now_playing: Option<NowPlaying>,
    /// Lines of the current track (Synced, or Plain Lyrics with Estimated Timing); `None` while looking up or when none were found.
    lyrics: Option<Vec<Line>>,
    /// The Offset of the current track's Synced Lyrics; `None` unless they are Synced.
    offset_ms: Option<i64>,
    /// The lyrics `lyrics` came from.
    current: Option<Lyrics>,
    /// Next-candidate cycle for the current track: `Some(empty)` while the search runs.
    candidates: Option<Vec<Lyrics>>,
    hide_when_paused: bool,
    /// When true, suppress word-by-word fill on the Lyric Bar even when a line has Word Timing.
    hide_word_highlight: bool,
    /// Hidden by the user with the show/hide hotkey.
    user_hidden: bool,
    /// In Tap Sync: the start times tapped so far, one per line from the first.
    taps: Option<Vec<i64>>,
    /// The track the Lyric Extractor is running for, and its latest progress line.
    generating: Option<(Track, Option<String>)>,
    undo_rewinds: bool,
    tap_from_start: bool,
    lang: Option<Lang>,
}

impl Core {
    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::NowPlaying(np) => {
                let changed = np.as_ref().map(|n| &n.track) != self.now_playing.as_ref().map(|n| &n.track);
                self.now_playing = np;
                if changed {
                    self.set_lyrics(None);
                    self.candidates = None;
                    self.taps = None;
                }
                match &self.now_playing {
                    // No duration, no timeline: lyrics would show at a position the player never reports.
                    Some(n) if changed && n.track.duration_ms > 0 => vec![Effect::FetchLyrics(n.track.clone())],
                    _ => vec![],
                }
            }
            Event::LyricsResolved(track, lyrics) => {
                // The extractor's result is Synced; a lookup's Plain Lyrics for the same track (replayed meanwhile) are not it.
                if matches!(lyrics, Some(Lyrics::Synced { .. })) && self.generating.as_ref().is_some_and(|(t, _)| t == &track) {
                    self.generating = None;
                }
                if self.playing(&track) {
                    self.set_lyrics(lyrics);
                }
                vec![]
            }
            Event::NextCandidate => match (&self.now_playing, &self.candidates) {
                (Some(n), None) => {
                    self.candidates = Some(vec![]);
                    vec![Effect::FetchCandidates(n.track.clone())]
                }
                (Some(_), Some(_)) => self.next_candidate(),
                (None, _) => vec![],
            },
            Event::CandidatesResolved(track, mut found) => {
                if !self.playing(&track) {
                    return vec![];
                }
                // The user's own (imported or tap-synced) lyrics stay in the cycle, so wrapping round restores them.
                if let Some(c) = self.current.as_ref().filter(|c| !found.contains(c)) {
                    found.insert(0, c.clone());
                }
                self.candidates = (!found.is_empty()).then_some(found);
                self.next_candidate()
            }
            Event::HideWhenPaused(on) => {
                self.hide_when_paused = on;
                vec![]
            }
            Event::WordHighlight(on) => {
                self.hide_word_highlight = !on;
                vec![]
            }
            Event::ToggleShown => {
                self.user_hidden = !self.user_hidden;
                vec![]
            }
            Event::TapSync => {
                self.taps = match self.taps {
                    None if self.lyrics.as_ref().is_some_and(|l| !l.is_empty()) => Some(vec![]),
                    _ => None,
                };
                if self.taps.is_some() && self.tap_from_start { vec![Effect::Seek(0)] } else { vec![] }
            }
            Event::TapNext(now_ms) => {
                let (Some(taps), Some(n), Some(lines)) = (&mut self.taps, &self.now_playing, &mut self.lyrics) else { return vec![] };
                taps.push(n.position_at(now_ms));
                if taps.len() < lines.len() {
                    return vec![];
                }
                for (line, &time_ms) in lines.iter_mut().zip(taps.iter()) {
                    line.time_ms = time_ms;
                }
                let saved = Lyrics::Synced { lines: lines.clone(), offset_ms: 0 }; // taps are real playback times
                let track = n.track.clone();
                self.taps = None;
                self.set_lyrics(Some(saved.clone())); // now Synced: no longer Plain
                vec![Effect::SaveLyrics(track, saved)]
            }
            Event::TapUndo => {
                let (Some(taps), Some(lines)) = (&mut self.taps, &self.lyrics) else { return vec![] };
                if taps.pop().is_none() || !self.undo_rewinds {
                    return vec![];
                }
                // taps.last() is now the line before the undone one; none: the undone one was the first
                let start = taps.last().copied().unwrap_or(lines[0].time_ms);
                vec![Effect::Seek((start - 1_000).max(0))]
            }
            Event::TapOptions { undo_rewinds, from_start } => {
                (self.undo_rewinds, self.tap_from_start) = (undo_rewinds, from_start);
                vec![]
            }
            Event::Language(lang) => {
                self.lang = Some(lang);
                vec![]
            }
            // Only Synced Lyrics: saving Estimated Timing as Synced Lyrics would make the guess permanent.
            Event::ShiftOffset(delta_ms) => {
                let (Some(n), Some(Lyrics::Synced { lines, offset_ms })) = (&self.now_playing, &self.current) else { return vec![] };
                let shifted = Lyrics::Synced { lines: lines.clone(), offset_ms: offset_ms + delta_ms };
                let track = n.track.clone();
                self.set_lyrics(Some(shifted.clone()));
                vec![Effect::SaveLyrics(track, shifted)]
            }
            Event::GenerateLyrics => match (&self.now_playing, self.current.as_ref().and_then(input_for_extractor), &self.generating) {
                (Some(n), Some(text), None) => {
                    self.generating = Some((n.track.clone(), None));
                    vec![Effect::RunExtractor(n.track.clone(), text)]
                }
                _ => vec![],
            },
            Event::GenerateProgress(track, line) => {
                if let Some((t, progress)) = &mut self.generating
                    && *t == track
                {
                    *progress = Some(line);
                }
                vec![]
            }
            Event::GenerateFailed(track) => {
                if self.generating.as_ref().is_some_and(|(t, _)| t == &track) {
                    self.generating = None;
                }
                vec![]
            }
        }
    }

    /// The track the followed player is playing.
    pub fn track(&self) -> Option<&Track> {
        self.now_playing.as_ref().map(|n| &n.track)
    }

    /// The current track's lyrics, as found (Offset included).
    pub fn lyrics(&self) -> Option<&Lyrics> {
        self.current.as_ref()
    }

    /// Whether "Generate timing" is enabled: the track has non-empty lyrics (Plain or Synced) and no run is going.
    pub fn can_generate_lyrics(&self) -> bool {
        self.generating.is_none() && self.current.as_ref().and_then(input_for_extractor).is_some()
    }

    fn playing(&self, track: &Track) -> bool {
        self.now_playing.as_ref().is_some_and(|n| &n.track == track)
    }

    fn set_lyrics(&mut self, lyrics: Option<Lyrics>) {
        let duration_ms = self.now_playing.as_ref().map_or(0, |n| n.track.duration_ms);
        (self.lyrics, self.offset_ms) = match lyrics.clone() {
            Some(Lyrics::Synced { lines, offset_ms }) => (Some(lines), Some(offset_ms)),
            Some(Lyrics::Plain(text)) => (Some(estimated_timing(&text, duration_ms)), None),
            None => (None, None),
        };
        self.current = lyrics;
        self.taps = None; // taps index the old lines; new lyrics end Tap Sync
    }

    /// Shows and saves the candidate after the current lyrics, wrapping round; nothing if there's no other.
    fn next_candidate(&mut self) -> Vec<Effect> {
        let (Some(n), Some(list)) = (&self.now_playing, &self.candidates) else { return vec![] };
        let at = list.iter().position(|l| Some(l) == self.current.as_ref());
        let Some(next) = list.get(at.map_or(0, |i| (i + 1) % list.len())).filter(|l| Some(*l) != self.current.as_ref()).cloned() else {
            return vec![];
        };
        let track = n.track.clone();
        self.set_lyrics(Some(next.clone()));
        vec![Effect::SaveLyrics(track, next)]
    }

    /// What the Lyric Bar shows at `now_ms`; `None` means hidden.
    pub fn display(&self, now_ms: i64) -> Option<BarText> {
        let n = self.now_playing.as_ref().filter(|n| !self.user_hidden && (n.playing || !self.hide_when_paused))?;
        let info = match &self.generating {
            Some((t, progress)) if *t == n.track => {
                let lang = self.lang.unwrap_or(Lang::En);
                match progress {
                    Some(line) => lang.f(S::GeneratingProgress, &[line]),
                    None => lang.t(S::Generating).into(),
                }
            }
            _ if n.album.is_empty() => format!("{} · {}", n.track.title, n.track.artist),
            _ => format!("{} · {} · {}", n.track.title, n.track.artist, n.album),
        };
        let (lyric, sung) = if let (Some(taps), Some(lines)) = (&self.taps, &self.lyrics) {
            (Some(format!("▶ {}", lines[taps.len()].text)), None)
        } else if let Some(i) = self.sung_line(now_ms) {
            let lines = self.lyrics.as_ref().unwrap();
            let position = n.position_at(now_ms) + self.offset_ms.unwrap_or(0);
            let sung = (!self.hide_word_highlight)
                .then(|| lines[i].sung_progress(position, lines.get(i + 1).map(|l| l.time_ms)))
                .flatten();
            (Some(lines[i].text.clone()), sung)
        } else {
            (None, None)
        };
        Some(BarText { lyric, info, sung })
    }

    /// Index of the line being sung at `now_ms` (Offset applied), in the current lines.
    pub fn sung_line(&self, now_ms: i64) -> Option<usize> {
        let position = self.now_playing.as_ref()?.position_at(now_ms) + self.offset_ms.unwrap_or(0);
        self.lyrics.as_ref()?.iter().rposition(|l| l.time_ms <= position)
    }

    /// In Tap Sync: the times tapped so far, and the lines being tapped.
    pub fn tap_sync(&self) -> Option<(&[i64], &[Line])> {
        Some((self.taps.as_deref()?, self.lyrics.as_deref()?))
    }

    /// False while hidden with the show/hide hotkey.
    pub fn shown(&self) -> bool {
        !self.user_hidden
    }
}

/// Input to feed the Lyric Extractor: Plain Lyrics as-is, or line-timed LRC (with `offset_ms` applied
/// and blank interludes dropped) so the extractor keeps existing line starts as anchors while adding Word Timing.
fn input_for_extractor(lyrics: &Lyrics) -> Option<String> {
    match lyrics {
        Lyrics::Plain(text) => (!text.trim().is_empty()).then(|| text.clone()),
        Lyrics::Synced { lines, offset_ms } => {
            let mut out = Vec::new();
            for line in lines {
                let text = line.text.trim();
                if text.is_empty() {
                    continue;
                }
                let cs = ((line.time_ms - offset_ms).max(0) + 5) / 10;
                out.push(format!("[{:02}:{:02}.{:02}]{text}", cs / 6000, (cs % 6000) / 100, cs % 100));
            }
            (!out.is_empty()).then(|| out.join("\n"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lyric the bar shows, or `[Track Info]` when it shows only Track Info; `None` when hidden.
    fn shown(core: &Core, now_ms: i64) -> Option<String> {
        core.display(now_ms).map(|d| d.lyric.unwrap_or(format!("[{}]", d.info)))
    }

    fn track(title: &str) -> Track {
        Track { title: title.into(), artist: "Artist".into(), duration_ms: 200_000 }
    }

    /// Spotify playing `title`, at `position_ms` as of `at_ms`.
    fn playing(title: &str, position_ms: i64, at_ms: i64) -> Event {
        Event::NowPlaying(Some(NowPlaying { album: String::new(), track: track(title), position_ms, updated_at_ms: at_ms, playing: true }))
    }

    fn lyrics(title: &str) -> Event {
        Event::LyricsResolved(
            track(title),
            Some(synced(title, 0)),
        )
    }

    fn synced(title: &str, offset_ms: i64) -> Lyrics {
        Lyrics::Synced {
            lines: vec![
                Line::new(1_000, format!("{title} one")),
                Line::new(5_000, format!("{title} two")),
                Line::new(9_000, format!("{title} three")),
            ],
            offset_ms,
        }
    }

    #[test]
    fn offset_hotkeys_shift_which_line_shows_and_save_the_offset_with_the_lyrics() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song"));
        assert_eq!(shown(&core, 4_700).as_deref(), Some("Song one"));

        assert_eq!(core.handle(Event::ShiftOffset(500)), vec![Effect::SaveLyrics(track("Song"), synced("Song", 500))]);
        assert_eq!(shown(&core, 4_700).as_deref(), Some("Song two"), "positive Offset: lines come sooner");

        core.handle(Event::ShiftOffset(-500));
        assert_eq!(core.handle(Event::ShiftOffset(-500)), vec![Effect::SaveLyrics(track("Song"), synced("Song", -500))]);
        assert_eq!(shown(&core, 5_200).as_deref(), Some("Song one"), "negative Offset: lines come later");
    }

    #[test]
    fn offset_saved_in_local_lyrics_applies_when_the_track_plays_again() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(Event::LyricsResolved(track("Song"), Some(synced("Song", 1_000))));
        assert_eq!(shown(&core, 4_000).as_deref(), Some("Song two"));
    }

    #[test]
    fn offset_hotkeys_do_nothing_without_synced_lyrics() {
        let mut core = Core::default();
        assert_eq!(core.handle(Event::ShiftOffset(500)), vec![]);
        core.handle(playing("Song", 0, 0));
        assert_eq!(core.handle(Event::ShiftOffset(500)), vec![], "still looking up");
        core.handle(Event::LyricsResolved(track("Song"), Some(Lyrics::Plain("words".into()))));
        assert_eq!(core.handle(Event::ShiftOffset(500)), vec![], "Plain Lyrics with Estimated Timing");
        assert_eq!(shown(&core, 0).as_deref(), Some("words"));
    }

    #[test]
    fn track_info_is_title_artist_and_album_when_reported() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song"));
        assert_eq!(core.display(1_000), Some(BarText { lyric: Some("Song one".into()), info: "Song · Artist".into(), sung: None }));
        core.handle(Event::NowPlaying(Some(NowPlaying { album: "Album".into(), track: track("Song"), position_ms: 0, updated_at_ms: 0, playing: true })));
        assert_eq!(core.display(1_000).unwrap().info, "Song · Artist · Album");
    }

    #[test]
    fn new_track_fetches_lyrics_and_shows_title_artist_meanwhile_and_when_none_found() {
        let mut core = Core::default();
        assert_eq!(core.handle(playing("Song", 0, 0)), vec![Effect::FetchLyrics(track("Song"))]);
        assert_eq!(shown(&core, 3_000).as_deref(), Some("[Song · Artist]"));

        // A later report for the same track doesn't fetch again.
        assert_eq!(core.handle(playing("Song", 4_000, 4_000)), vec![]);

        core.handle(Event::LyricsResolved(track("Song"), None));
        assert_eq!(shown(&core, 6_000).as_deref(), Some("[Song · Artist]"));
    }

    #[test]
    fn shows_the_line_being_sung_as_time_passes_between_reports() {
        let mut core = Core::default();
        // Report at wall time 100_000: position 0.
        core.handle(playing("Song", 0, 100_000));
        core.handle(lyrics("Song"));
        assert_eq!(shown(&core, 100_500).as_deref(), Some("[Song · Artist]")); // before the first line
        assert_eq!(shown(&core, 101_000).as_deref(), Some("Song one"));
        assert_eq!(shown(&core, 105_200).as_deref(), Some("Song two"));
        assert_eq!(shown(&core, 130_000).as_deref(), Some("Song three"));
    }

    #[test]
    fn follows_seek() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song"));
        core.handle(playing("Song", 9_500, 2_000)); // seek forward
        assert_eq!(shown(&core, 2_100).as_deref(), Some("Song three"));
        core.handle(playing("Song", 1_200, 3_000)); // seek back
        assert_eq!(shown(&core, 3_100).as_deref(), Some("Song one"));
    }

    /// How far the bar fills the lyric at `now_ms`, as (lyric, sung).
    fn sung(core: &Core, now_ms: i64) -> (Option<String>, Option<f32>) {
        core.display(now_ms).map_or((None, None), |d| (d.lyric, d.sung))
    }

    #[test]
    fn word_timing_fills_the_line_as_it_is_sung_and_follows_the_offset_and_pausing() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        let lrc = "[00:01.00]<00:01.00>ab <00:02.00>cd
[00:05.00]plain line
";
        core.handle(Event::LyricsResolved(track("Song"), Lyrics::from_lrc(lrc)));
        assert_eq!(sung(&core, 1_500), (Some("ab cd".into()), Some(1.0)), "halfway through ab");
        assert_eq!(sung(&core, 3_500), (Some("ab cd".into()), Some(4.0)), "cd lasts until the next line: halfway");
        assert_eq!(sung(&core, 6_000), (Some("plain line".into()), None), "a line without Word Timing");

        core.handle(Event::ShiftOffset(500)); // shows everything 0.5 s sooner
        assert_eq!(sung(&core, 1_000).1, Some(1.0));

        let paused = NowPlaying { album: String::new(), track: track("Song"), position_ms: 1_000, updated_at_ms: 1_000, playing: false };
        core.handle(Event::NowPlaying(Some(paused)));
        assert_eq!(sung(&core, 60_000).1, Some(1.0), "paused: the fill stays put");
    }

    #[test]
    fn tap_sync_shows_no_word_fill() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(Event::LyricsResolved(track("Song"), Lyrics::from_lrc("[00:01.00]<00:01.00>ab <00:02.00>cd
")));
        core.handle(Event::TapSync);
        assert_eq!(sung(&core, 1_500), (Some("▶ ab cd".into()), None));
    }

    #[test]
    fn word_highlight_off_suppresses_word_fill_without_losing_word_timing() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(Event::LyricsResolved(track("Song"), Lyrics::from_lrc("[00:01.00]<00:01.00>ab <00:02.00>cd\n")));
        core.handle(Event::WordHighlight(false));
        assert_eq!(sung(&core, 1_500), (Some("ab cd".into()), None));
        core.handle(Event::WordHighlight(true));
        assert_eq!(sung(&core, 1_500), (Some("ab cd".into()), Some(1.0)));
    }

    #[test]
    fn paused_keeps_the_current_line_without_advancing() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song"));
        let paused = NowPlaying { album: String::new(), track: track("Song"), position_ms: 4_000, updated_at_ms: 4_000, playing: false };
        core.handle(Event::NowPlaying(Some(paused)));
        assert_eq!(shown(&core, 60_000).as_deref(), Some("Song one"));
        core.handle(playing("Song", 4_000, 70_000)); // resume
        assert_eq!(shown(&core, 71_000).as_deref(), Some("Song two"));
    }

    #[test]
    fn hide_when_paused_hides_while_paused_and_shows_again_on_resume() {
        let mut core = Core::default();
        core.handle(Event::HideWhenPaused(true));
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song"));
        assert_eq!(shown(&core, 2_000).as_deref(), Some("Song one"));
        let paused = NowPlaying { album: String::new(), track: track("Song"), position_ms: 4_000, updated_at_ms: 4_000, playing: false };
        core.handle(Event::NowPlaying(Some(paused)));
        assert_eq!(shown(&core, 5_000), None);
        core.handle(Event::HideWhenPaused(false)); // turned off in config.toml while paused
        assert_eq!(shown(&core, 5_000).as_deref(), Some("Song one"));
        core.handle(Event::HideWhenPaused(true));
        core.handle(playing("Song", 4_000, 6_000)); // resume
        assert_eq!(shown(&core, 7_000).as_deref(), Some("Song two"));
    }

    #[test]
    fn toggle_shown_hides_and_shows_whatever_is_playing() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(Event::ToggleShown);
        assert_eq!(shown(&core, 1_000), None);
        core.handle(playing("Other", 0, 2_000)); // stays hidden across track changes
        assert_eq!(shown(&core, 2_000), None);
        core.handle(Event::ToggleShown);
        assert_eq!(shown(&core, 2_000).as_deref(), Some("[Other · Artist]"));
    }

    #[test]
    fn track_change_drops_old_lyrics_and_ignores_a_late_lookup_for_the_old_track() {
        let mut core = Core::default();
        core.handle(playing("A", 0, 0));
        core.handle(lyrics("A"));
        assert_eq!(core.handle(playing("B", 0, 10_000)), vec![Effect::FetchLyrics(track("B"))]);
        assert_eq!(shown(&core, 12_000).as_deref(), Some("[B · Artist]"));

        core.handle(lyrics("A")); // stale result from an earlier lookup
        assert_eq!(shown(&core, 12_000).as_deref(), Some("[B · Artist]"));

        core.handle(lyrics("B"));
        assert_eq!(shown(&core, 12_000).as_deref(), Some("B one"));
    }

    fn plain(title: &str, text: &str) -> Event {
        Event::LyricsResolved(track(title), Some(Lyrics::Plain(text.into())))
    }

    #[test]
    fn plain_lyrics_are_spread_evenly_over_the_track_skipping_blank_lines() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        // 200 s track, 4 non-blank lines: each gets 50 s.
        core.handle(plain("Song", "one

two
  
three
four
"));
        assert_eq!(shown(&core, 0).as_deref(), Some("one"));
        assert_eq!(shown(&core, 49_999).as_deref(), Some("one"));
        assert_eq!(shown(&core, 50_000).as_deref(), Some("two"));
        assert_eq!(shown(&core, 120_000).as_deref(), Some("three"));
        assert_eq!(shown(&core, 199_000).as_deref(), Some("four"));
    }

    #[test]
    fn a_single_plain_line_shows_for_the_whole_track() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(plain("Song", "  only line  "));
        assert_eq!(shown(&core, 0).as_deref(), Some("only line"));
        assert_eq!(shown(&core, 199_000).as_deref(), Some("only line"));
    }

    fn one_line(text: &str) -> Lyrics {
        Lyrics::Synced { lines: vec![Line::new(0, text)], offset_ms: 0 }
    }

    #[test]
    fn next_candidate_cycles_through_lrclib_matches_saving_each_and_wraps_to_the_original() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(Event::LyricsResolved(track("Song"), Some(one_line("first match"))));
        assert_eq!(core.handle(Event::NextCandidate), vec![Effect::FetchCandidates(track("Song"))]);
        assert_eq!(core.handle(Event::NextCandidate), vec![], "no second search while one is running");

        // The current lyrics are among the matches; cycling starts after them.
        let found = vec![one_line("first match"), one_line("second match"), Lyrics::Plain("third match".into())];
        assert_eq!(
            core.handle(Event::CandidatesResolved(track("Song"), found)),
            vec![Effect::SaveLyrics(track("Song"), one_line("second match"))]
        );
        assert_eq!(shown(&core, 1_000).as_deref(), Some("second match"));
        assert_eq!(core.handle(Event::NextCandidate), vec![Effect::SaveLyrics(track("Song"), Lyrics::Plain("third match".into()))]);
        assert_eq!(shown(&core, 1_000).as_deref(), Some("third match"));
        assert_eq!(core.handle(Event::NextCandidate), vec![Effect::SaveLyrics(track("Song"), one_line("first match"))]);
        assert_eq!(shown(&core, 1_000).as_deref(), Some("first match"));
    }

    #[test]
    fn next_candidate_on_local_lyrics_keeps_them_in_the_cycle() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(Event::LyricsResolved(track("Song"), Some(one_line("tap-synced by me"))));
        core.handle(Event::NextCandidate);
        core.handle(Event::CandidatesResolved(track("Song"), vec![one_line("online")]));
        assert_eq!(shown(&core, 1_000).as_deref(), Some("online"));
        // Wrapping round restores (and re-saves) the user's own lyrics.
        assert_eq!(core.handle(Event::NextCandidate), vec![Effect::SaveLyrics(track("Song"), one_line("tap-synced by me"))]);
        assert_eq!(shown(&core, 1_000).as_deref(), Some("tap-synced by me"));
    }

    #[test]
    fn next_candidate_with_nothing_else_found_changes_nothing() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(Event::LyricsResolved(track("Song"), Some(one_line("only one"))));
        core.handle(Event::NextCandidate);
        assert_eq!(core.handle(Event::CandidatesResolved(track("Song"), vec![one_line("only one")])), vec![]);
        assert_eq!(core.handle(Event::NextCandidate), vec![]);
        assert_eq!(shown(&core, 1_000).as_deref(), Some("only one"));
    }

    #[test]
    fn next_candidate_works_when_the_lookup_found_nothing() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(Event::LyricsResolved(track("Song"), None));
        core.handle(Event::NextCandidate);
        assert_eq!(core.handle(Event::CandidatesResolved(track("Song"), vec![one_line("a")])), vec![Effect::SaveLyrics(track("Song"), one_line("a"))]);
        assert_eq!(shown(&core, 1_000).as_deref(), Some("a"));
    }

    #[test]
    fn next_candidate_is_dropped_on_track_change() {
        let mut core = Core::default();
        assert_eq!(core.handle(Event::NextCandidate), vec![], "nothing playing");
        core.handle(playing("A", 0, 0));
        core.handle(Event::LyricsResolved(track("A"), Some(one_line("a1"))));
        core.handle(Event::NextCandidate);
        core.handle(playing("B", 0, 1_000));
        core.handle(Event::LyricsResolved(track("B"), Some(one_line("b1"))));
        assert_eq!(core.handle(Event::CandidatesResolved(track("A"), vec![one_line("a2")])), vec![], "stale search for A");
        assert_eq!(shown(&core, 1_000).as_deref(), Some("b1"));
        assert_eq!(core.handle(Event::NextCandidate), vec![Effect::FetchCandidates(track("B"))]);
    }

    #[test]
    fn tap_sync_shows_the_next_line_to_tap_with_a_marker() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(plain("Song", "one\ntwo\nthree"));
        core.handle(Event::TapSync);
        assert_eq!(shown(&core, 0).as_deref(), Some("▶ one"));
        assert_eq!(shown(&core, 150_000).as_deref(), Some("▶ one"), "waits for a tap, not the clock");
        assert_eq!(core.display(0).unwrap().info, "Song · Artist", "Track Info stays during Tap Sync");
        for t in [1_000, 2_000, 3_000] {
            core.handle(Event::TapNext(t));
        }
        assert!(matches!(core.lyrics(), Some(Lyrics::Synced { .. })), "Tap Sync made them Synced Lyrics");
    }

    #[test]
    fn next_line_moves_the_marker_on_and_undo_takes_the_last_tap_back() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(plain("Song", "one\ntwo\nthree"));
        core.handle(Event::TapSync);
        assert_eq!(core.handle(Event::TapNext(1_000)), vec![]);
        assert_eq!(shown(&core, 1_000).as_deref(), Some("▶ two"));
        core.handle(Event::TapUndo);
        assert_eq!(shown(&core, 1_000).as_deref(), Some("▶ one"));
        core.handle(Event::TapUndo); // nothing left to undo
        assert_eq!(shown(&core, 1_000).as_deref(), Some("▶ one"));
    }

    #[test]
    fn tapping_the_last_line_saves_synced_lyrics_and_shows_them() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 100_000));
        core.handle(lyrics("Song")); // already timed: Tap Sync redoes it
        core.handle(Event::TapSync);
        assert_eq!(core.handle(Event::TapNext(102_000)), vec![]);
        assert_eq!(core.handle(Event::TapNext(104_000)), vec![]);
        let retimed = vec![
            Line::new(2_000, "Song one"),
            Line::new(4_000, "Song two"),
            Line::new(6_000, "Song three"),
        ];
        assert_eq!(core.handle(Event::TapNext(106_000)), vec![Effect::SaveLyrics(track("Song"), Lyrics::Synced { lines: retimed, offset_ms: 0 })]);
        assert_eq!(shown(&core, 103_000).as_deref(), Some("Song one"), "back to normal, on the new timing");
        assert_eq!(shown(&core, 106_500).as_deref(), Some("Song three"));
    }

    #[test]
    fn tapped_timing_replaces_an_old_offset() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(Event::LyricsResolved(track("Song"), Some(Lyrics::Synced { lines: vec![Line::new(0, "only")], offset_ms: 3_000 })));
        core.handle(Event::TapSync);
        let saved = core.handle(Event::TapNext(2_000));
        assert_eq!(saved, vec![Effect::SaveLyrics(track("Song"), Lyrics::Synced { lines: vec![Line::new(2_000, "only")], offset_ms: 0 })]);
        assert_eq!(shown(&core, 1_500).as_deref(), Some("[Song · Artist]"), "the old Offset no longer applies");
        assert_eq!(shown(&core, 2_000).as_deref(), Some("only"));
    }

    #[test]
    fn leaving_tap_sync_midway_saves_nothing_and_keeps_the_old_timing() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song"));
        core.handle(Event::TapSync);
        core.handle(Event::TapNext(3_000));
        assert_eq!(core.handle(Event::TapSync), vec![]);
        assert_eq!(shown(&core, 5_500).as_deref(), Some("Song two"));
        assert_eq!(core.handle(Event::TapNext(6_000)), vec![], "taps outside Tap Sync do nothing");

        core.handle(Event::TapSync);
        core.handle(Event::TapNext(7_000));
        core.handle(playing("Other", 0, 8_000)); // a track change leaves Tap Sync too
        core.handle(lyrics("Other"));
        assert_eq!(shown(&core, 9_500).as_deref(), Some("Other one"));
    }

    #[test]
    fn new_lyrics_during_tap_sync_leave_it_instead_of_panicking() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song"));
        core.handle(Event::TapSync);
        core.handle(Event::TapNext(1_000));
        core.handle(plain("Song", "only")); // e.g. a Lyric Extractor or next-candidate result with fewer lines
        assert_eq!(shown(&core, 2_000).as_deref(), Some("only"));
        assert_eq!(core.handle(Event::TapNext(3_000)), vec![], "Tap Sync was left");
    }

    #[test]
    fn undo_rewinds_spotify_to_a_second_before_the_line_before_the_undone_one() {
        let mut core = Core::default();
        core.handle(Event::TapOptions { undo_rewinds: true, from_start: false });
        core.handle(playing("Song", 0, 0));
        core.handle(plain("Song", "one
two
three
four"));
        core.handle(Event::TapSync);
        for t in [2_000, 6_000, 10_000] {
            core.handle(Event::TapNext(t));
        }
        assert_eq!(core.handle(Event::TapUndo), vec![Effect::Seek(5_000)], "two was tapped at 6.0 s");
        assert_eq!(shown(&core, 0).as_deref(), Some("▶ three"), "the display steps back one line");
        assert_eq!(core.tap_sync().map(|(taps, _)| taps.to_vec()), Some(vec![2_000, 6_000]));
    }

    #[test]
    fn undoing_the_first_tap_rewinds_to_a_second_before_the_first_line_or_0() {
        let mut core = Core::default();
        core.handle(Event::TapOptions { undo_rewinds: true, from_start: false });
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song")); // first line at 1.0 s
        core.handle(Event::TapSync);
        core.handle(Event::TapNext(1_500));
        assert_eq!(core.handle(Event::TapUndo), vec![Effect::Seek(0)]);
        let late = vec![Line::new(4_000, "late"), Line::new(9_000, "later")];
        core.handle(Event::LyricsResolved(track("Song"), Some(Lyrics::Synced { lines: late, offset_ms: 0 })));
        core.handle(Event::TapSync);
        core.handle(Event::TapNext(4_200));
        assert_eq!(core.handle(Event::TapUndo), vec![Effect::Seek(3_000)]);
        assert_eq!(core.handle(Event::TapUndo), vec![], "nothing left to undo: no seek");
    }

    #[test]
    fn no_seek_when_the_options_are_off_and_entering_can_rewind_to_the_start() {
        let mut core = Core::default();
        core.handle(playing("Song", 50_000, 0));
        core.handle(lyrics("Song"));
        assert_eq!(core.handle(Event::TapSync), vec![]);
        core.handle(Event::TapNext(1_000));
        assert_eq!(core.handle(Event::TapUndo), vec![]);
        core.handle(Event::TapSync); // leave
        core.handle(Event::TapOptions { undo_rewinds: false, from_start: true });
        assert_eq!(core.handle(Event::TapSync), vec![Effect::Seek(0)]);
        assert_eq!(core.handle(Event::TapSync), vec![], "leaving doesn't seek");
    }

    #[test]
    fn tap_sync_needs_lyrics() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(Event::TapSync); // still looking up
        assert_eq!(shown(&core, 0).as_deref(), Some("[Song · Artist]"));
    }

    #[test]
    fn generate_lyrics_runs_on_plain_or_synced_lyrics_and_its_result_replaces_them() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        assert!(!core.can_generate_lyrics(), "still looking up");
        assert_eq!(core.handle(Event::GenerateLyrics), vec![]);

        // Works on existing Synced Lyrics (e.g. line-timed LRCLIB) by passing anchored line times (with offset applied).
        let with_interlude = Lyrics::Synced {
            lines: vec![Line::new(1_500, "Song one"), Line::new(3_000, ""), Line::new(5_500, "Song two")],
            offset_ms: 500,
        };
        core.handle(Event::LyricsResolved(track("Song"), Some(with_interlude)));
        assert!(core.can_generate_lyrics(), "can re-align existing Synced Lyrics");
        assert_eq!(
            core.handle(Event::GenerateLyrics),
            vec![Effect::RunExtractor(track("Song"), "[00:01.00]Song one\n[00:05.00]Song two".into())]
        );
        assert!(!core.can_generate_lyrics(), "blocked while generating");

        // The extractor's .lrc arrives like any other lookup result and clears the running state.
        core.handle(lyrics("Song"));
        assert_eq!(shown(&core, 5_000).as_deref(), Some("Song two"));
        assert!(core.can_generate_lyrics(), "re-enabled once generation finishes");

        core.handle(plain("Song", "one\ntwo"));
        assert!(core.can_generate_lyrics());
        assert_eq!(core.handle(Event::GenerateLyrics), vec![Effect::RunExtractor(track("Song"), "one\ntwo".into())]);
        core.handle(lyrics("Song"));

        core.handle(plain("Song", "one"));
        core.handle(playing("Other", 0, 0));
        assert!(!core.can_generate_lyrics(), "Plain Lyrics belong to the previous track");
    }

    #[test]
    fn while_generating_track_info_shows_progress_until_the_result_or_a_failure() {
        let info = |core: &Core| core.display(0).map(|d| d.info);
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(plain("Song", "one\ntwo"));
        core.handle(Event::GenerateLyrics);
        assert_eq!(info(&core).as_deref(), Some("Generating lyrics…"));
        assert!(!core.can_generate_lyrics(), "one run at a time");
        assert_eq!(core.handle(Event::GenerateLyrics), vec![]);

        core.handle(Event::GenerateProgress(track("Song"), "2/3 Separating vocals".into()));
        assert_eq!(info(&core).as_deref(), Some("Generating lyrics · 2/3 Separating vocals"));
        core.handle(playing("Other", 0, 0));
        assert_eq!(info(&core).as_deref(), Some("Other · Artist"), "progress belongs to its own track");
        core.handle(playing("Song", 0, 0));
        core.handle(plain("Song", "one\ntwo"));
        assert!(!core.can_generate_lyrics(), "still running");

        core.handle(lyrics("Song"));
        assert_eq!(info(&core).as_deref(), Some("Song · Artist"));

        core.handle(plain("Song", "one\ntwo"));
        core.handle(Event::GenerateLyrics);
        core.handle(Event::GenerateFailed(track("Song")));
        assert_eq!(info(&core).as_deref(), Some("Song · Artist"));
        assert!(core.can_generate_lyrics(), "can retry after a failure");
    }

    #[test]
    fn hidden_when_spotify_session_goes_away() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song"));
        core.handle(Event::NowPlaying(None));
        assert_eq!(shown(&core, 2_000), None);
    }

    #[test]
    fn a_track_without_a_timeline_shows_only_track_info_and_looks_up_nothing() {
        let mut core = Core::default();
        let untimed = Track { duration_ms: 0, ..track("Video") };
        let np = NowPlaying { album: String::new(), track: untimed.clone(), position_ms: 0, updated_at_ms: 0, playing: true };
        assert_eq!(core.handle(Event::NowPlaying(Some(np.clone()))), vec![]);
        assert_eq!(shown(&core, 60_000).as_deref(), Some("[Video · Artist]"));
        assert_eq!(core.handle(Event::NowPlaying(Some(np))), vec![], "nor on the next read");

        let timed = NowPlaying { album: String::new(), track: track("Video"), position_ms: 0, updated_at_ms: 0, playing: true };
        assert_eq!(core.handle(Event::NowPlaying(Some(timed))), vec![Effect::FetchLyrics(track("Video"))], "once a duration arrives");
    }

    #[test]
    fn hidden_without_a_spotify_session() {
        let mut core = Core::default();
        core.handle(Event::NowPlaying(None));
        assert_eq!(shown(&core, 0), None);
    }
}

#[cfg(test)]
mod lookup_tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    fn track(title: &str) -> Track {
        Track { title: title.into(), artist: "Artist".into(), duration_ms: 200_000 }
    }

    fn synced(text: &str) -> Lyrics {
        Lyrics::Synced { lines: vec![Line::new(1_000, text)], offset_ms: 0 }
    }

    #[derive(Default)]
    struct FakeStore(RefCell<HashMap<String, Lyrics>>);
    impl LyricStore for FakeStore {
        fn load(&self, track: &Track) -> Option<Lyrics> {
            self.0.borrow().get(&track.title).cloned()
        }
        fn save(&self, track: &Track, lyrics: &Lyrics) {
            self.0.borrow_mut().insert(track.title.clone(), lyrics.clone());
        }
    }

    /// A search: (title, artist).
    type Query = (&'static str, Option<&'static str>);

    /// Answers searches from a fixed list of query → candidates, and records every search.
    #[derive(Default)]
    struct FakeLrclib {
        answers: Vec<(Query, Vec<Candidate>)>,
        searches: RefCell<Vec<(String, Option<String>)>>,
    }
    impl LyricSource for FakeLrclib {
        fn name(&self) -> &'static str {
            "Fake"
        }
        fn search(&self, title: &str, artist: Option<&str>, _duration_ms: i64) -> Vec<Candidate> {
            self.searches.borrow_mut().push((title.into(), artist.map(Into::into)));
            self.answers.iter().filter(|((t, a), _)| *t == title && *a == artist).flat_map(|(_, c)| c.clone()).collect()
        }
    }

    fn candidate(name: &str, duration_ms: i64, lyrics: Lyrics) -> Candidate {
        Candidate { track_name: name.into(), duration_ms, lyrics }
    }

    #[test]
    fn local_lyrics_win_over_lrclib() {
        let store = FakeStore::default();
        store.save(&track("Song"), &synced("dropped by the user"));
        let lrclib = FakeLrclib {
            answers: vec![(("Song", Some("Artist")), vec![candidate("Song", 200_000, synced("online"))])],
            ..Default::default()
        };
        assert_eq!(lookup(&track("Song"), &store, &[&lrclib]).map(|f| f.0), Some(synced("dropped by the user")));
        assert!(lrclib.searches.borrow().is_empty());
    }

    #[test]
    fn found_lyrics_are_cached_so_replaying_needs_no_network() {
        let store = FakeStore::default();
        let lrclib = FakeLrclib {
            answers: vec![(("Song", Some("Artist")), vec![candidate("Song", 201_500, synced("online"))])],
            ..Default::default()
        };
        assert_eq!(lookup(&track("Song"), &store, &[&lrclib]), Some((synced("online"), "Fake")));
        assert_eq!(lookup(&track("Song"), &store, &[&lrclib]), Some((synced("online"), LOCAL)));
        assert_eq!(lrclib.searches.borrow().len(), 1);
    }

    #[test]
    fn duration_must_match_within_two_seconds() {
        let lrclib = FakeLrclib {
            answers: vec![(("Song", Some("Artist")), vec![
                candidate("Song", 230_000, synced("other version")),
                candidate("Song", 198_000, synced("this version")),
            ])],
            ..Default::default()
        };
        assert_eq!(lookup(&track("Song"), &FakeStore::default(), &[&lrclib]).map(|f| f.0), Some(synced("this version")));
    }

    #[test]
    fn retries_with_the_cleaned_title_when_the_raw_title_misses() {
        let lrclib = FakeLrclib {
            answers: vec![(("Song", Some("Artist")), vec![candidate("Song", 200_000, synced("cleaned hit"))])],
            ..Default::default()
        };
        let t = track("Song (feat. Someone) - Remastered 2011");
        assert_eq!(lookup(&t, &FakeStore::default(), &[&lrclib]).map(|f| f.0), Some(synced("cleaned hit")));
        assert_eq!(
            lrclib.searches.borrow()[..2],
            [("Song (feat. Someone) - Remastered 2011".into(), Some("Artist".into())), ("Song".into(), Some("Artist".into()))]
        );
    }

    #[test]
    fn falls_back_to_title_only_search_but_only_for_an_exact_title_match() {
        let lrclib = FakeLrclib {
            answers: vec![(("Song", None), vec![
                candidate("Song (Chinese version)", 200_000, synced("wrong song")),
                candidate("Song", 200_500, synced("same title, other artist credit")),
            ])],
            ..Default::default()
        };
        assert_eq!(lookup(&track("Song - Live"), &FakeStore::default(), &[&lrclib]).map(|f| f.0), Some(synced("same title, other artist credit")));

        let only_similar = FakeLrclib {
            answers: vec![(("Song", None), vec![candidate("Song (Chinese version)", 200_000, synced("wrong song"))])],
            ..Default::default()
        };
        assert_eq!(lookup(&track("Song"), &FakeStore::default(), &[&only_similar]).map(|f| f.0), None);
    }

    #[test]
    fn synced_lyrics_from_a_later_search_beat_plain_lyrics_from_an_earlier_one() {
        let store = FakeStore::default();
        let plain_only = FakeLrclib {
            answers: vec![(("Song", Some("Artist")), vec![candidate("Song", 200_000, Lyrics::Plain("words".into()))])],
            ..Default::default()
        };
        assert_eq!(lookup(&track("Song"), &store, &[&plain_only]).map(|f| f.0), Some(Lyrics::Plain("words".into())));
        assert_eq!(store.load(&track("Song")), Some(Lyrics::Plain("words".into())), "Plain Lyrics are cached too");

        let synced_later = FakeLrclib {
            answers: vec![
                (("Song", Some("Artist")), vec![candidate("Song", 200_000, Lyrics::Plain("words".into()))]),
                (("Song", None), vec![candidate("Song", 200_000, synced("timed"))]),
            ],
            ..Default::default()
        };
        assert_eq!(lookup(&track("Song"), &FakeStore::default(), &[&synced_later]).map(|f| f.0), Some(synced("timed")));
    }

    #[test]
    fn candidates_are_every_match_synced_first_without_duplicates_and_save_nothing() {
        let lrclib = FakeLrclib {
            answers: vec![
                (("Song", Some("Artist")), vec![
                    candidate("Song", 200_000, Lyrics::Plain("words".into())),
                    candidate("Song", 200_000, synced("one")),
                    candidate("Song", 260_000, synced("other version")),
                ]),
                (("Song", None), vec![candidate("Song", 200_000, synced("one")), candidate("Song", 199_000, synced("two"))]),
            ],
            ..Default::default()
        };
        assert_eq!(candidates(&track("Song"), &[&lrclib]), vec![synced("one"), synced("two"), Lyrics::Plain("words".into())]);
    }

    #[test]
    fn a_later_source_is_searched_only_when_earlier_ones_have_no_synced_lyrics() {
        let answer = |lyrics| FakeLrclib {
            answers: vec![(("Song", Some("Artist")), vec![candidate("Song", 200_000, lyrics)])],
            ..Default::default()
        };
        let (lrclib, netease) = (answer(synced("lrclib")), answer(synced("netease")));
        assert_eq!(lookup(&track("Song"), &FakeStore::default(), &[&lrclib, &netease]).map(|f| f.0), Some(synced("lrclib")));
        assert!(netease.searches.borrow().is_empty());

        let (lrclib, netease) = (answer(Lyrics::Plain("words".into())), answer(synced("netease")));
        assert_eq!(lookup(&track("Song"), &FakeStore::default(), &[&lrclib, &netease]).map(|f| f.0), Some(synced("netease")));

        let (none, netease) = (FakeLrclib::default(), answer(Lyrics::Plain("netease words".into())));
        assert_eq!(lookup(&track("Song"), &FakeStore::default(), &[&none, &netease]).map(|f| f.0), Some(Lyrics::Plain("netease words".into())));
    }

    fn synced_words(text: &str) -> Lyrics {
        Lyrics::Synced {
            lines: vec![Line {
                time_ms: 1_000,
                text: text.into(),
                words: vec![
                    crate::lrc::Word { delay_ms: 0, text: text.into() },
                    crate::lrc::Word { delay_ms: 500, text: String::new() },
                ],
            }],
            offset_ms: 0,
        }
    }

    #[test]
    fn word_timing_source_beats_lrclib_when_enabled_and_local_lyrics_still_win() {
        let answer = |lyrics| FakeLrclib {
            answers: vec![(("Song", Some("Artist")), vec![candidate("Song", 200_000, lyrics)])],
            ..Default::default()
        };
        let yrc = synced_words("netease yrc");
        let lrclib_synced = synced("lrclib synced");
        let netease_synced = synced("netease synced");
        let plain = Lyrics::Plain("plain".into());

        // Toggle on: NetEase Word Timing beats LRCLIB Synced, and caches the result.
        let store = FakeStore::default();
        let (ne_yrc, lrclib, ne_lrc) = (answer(yrc.clone()), answer(lrclib_synced.clone()), answer(netease_synced.clone()));
        assert_eq!(lookup(&track("Song"), &store, &[&ne_yrc, &lrclib, &ne_lrc]).map(|f| f.0), Some(yrc.clone()));
        assert!(lrclib.searches.borrow().is_empty(), "LRCLIB skipped once Word Timing matched");
        assert_eq!(store.load(&track("Song")), Some(yrc.clone()));

        // Local Lyrics still win over NetEase Word Timing without hitting any online source.
        let local = FakeStore::default();
        local.save(&track("Song"), &synced("local"));
        let ne_yrc = answer(yrc.clone());
        assert_eq!(lookup(&track("Song"), &local, &[&ne_yrc, &lrclib]).map(|f| f.0), Some(synced("local")));
        assert!(ne_yrc.searches.borrow().is_empty());

        // When NetEase has no Word Timing, falls through to LRCLIB Synced.
        let (no_yrc, lrclib) = (FakeLrclib::default(), answer(lrclib_synced.clone()));
        assert_eq!(lookup(&track("Song"), &FakeStore::default(), &[&no_yrc, &lrclib]).map(|f| f.0), Some(lrclib_synced.clone()));

        // "Next candidate" follows the same order: NetEase Word Timing → LRCLIB Synced → NetEase Synced → Plain.
        let lrclib_both = FakeLrclib {
            answers: vec![(("Song", Some("Artist")), vec![
                candidate("Song", 200_000, plain.clone()),
                candidate("Song", 200_000, lrclib_synced.clone()),
            ])],
            ..Default::default()
        };
        let (ne_yrc, ne_lrc) = (answer(yrc.clone()), answer(netease_synced.clone()));
        assert_eq!(
            candidates(&track("Song"), &[&ne_yrc, &lrclib_both, &ne_lrc]),
            vec![yrc, lrclib_synced, netease_synced, plain]
        );
    }

    #[test]
    fn nothing_found_caches_nothing() {
        let store = FakeStore::default();
        assert_eq!(lookup(&track("Song"), &store, &[&FakeLrclib::default()]).map(|f| f.0), None);
        assert_eq!(store.load(&track("Song")), None);
    }

    fn at(times: &[i64]) -> Vec<Line> {
        times.iter().map(|&t| Line::new(t, format!("{t}"))).collect()
    }

    fn times(lines: &[Line]) -> Vec<i64> {
        lines.iter().map(|l| l.time_ms).collect()
    }

    #[test]
    fn shifting_a_range_moves_only_those_lines() {
        let lines = at(&[1_000, 5_000, 9_000, 13_000]);
        assert_eq!(times(&shift_range(&lines, 1..=2, 1_200)), [1_000, 6_200, 10_200, 13_000]);
        assert_eq!(times(&shift_range(&lines, 1..=2, -500)), [1_000, 4_500, 8_500, 13_000]);
        assert_eq!(shift_range(&lines, 1..=2, 100)[1].text, "5000", "text stays with its line");
    }

    #[test]
    fn a_shift_that_would_pass_a_neighbour_stops_at_it() {
        let lines = at(&[1_000, 5_000, 9_000, 13_000]);
        assert_eq!(times(&shift_range(&lines, 1..=2, 10_000)), [1_000, 9_000, 13_000, 13_000]);
        assert_eq!(times(&shift_range(&lines, 1..=2, -10_000)), [1_000, 1_000, 5_000, 13_000]);
        assert_eq!(times(&shift_range(&lines, 0..=0, -5_000)), [0, 5_000, 9_000, 13_000], "never before 0:00");
        assert_eq!(times(&shift_range(&lines, 3..=3, 60_000)), [1_000, 5_000, 9_000, 73_000], "the last line has no neighbour after it");
    }

    #[test]
    fn shift_range_clamps_overhanging_word_ends_at_boundaries() {
        use crate::lrc::Word;
        let line = |time_ms, end_delay| Line {
            time_ms,
            text: "ab".into(),
            words: vec![Word { delay_ms: 0, text: "a".into() }, Word { delay_ms: 1_000, text: "b".into() }, Word { delay_ms: end_delay, text: String::new() }],
        };
        let lines = vec![line(10_000, 3_000), line(13_500, 2_500), line(17_000, 2_000)];
        // Pull line 1 earlier by 1.0s (to 12.5s): line 0's end (was 13.0s) clamps to 12.5s (delay 2500).
        let earlier = shift_range(&lines, 1..=1, -1_000);
        assert_eq!(earlier[0].words.last().unwrap().delay_ms, 2_500);
        assert_eq!(earlier[1].time_ms, 12_500);
        assert_eq!(earlier[1].words.last().unwrap().delay_ms, 2_500, "moved line keeps its own duration");
        // Push line 1 later by 2.0s (to 15.5s): line 1's end (would be 18.0s) clamps to line 2's 17.0s (delay 1500).
        let later = shift_range(&lines, 1..=1, 2_000);
        assert_eq!(later[1].time_ms, 15_500);
        assert_eq!(later[1].words.last().unwrap().delay_ms, 1_500);
    }

    #[test]
    fn cleaned_title_drops_version_suffixes_and_trailing_brackets() {
        assert_eq!(clean_title("Song - Remastered 2011"), "Song");
        assert_eq!(clean_title("Song (feat. X)"), "Song");
        assert_eq!(clean_title("Song [Live] (feat. X) - Radio Edit"), "Song");
        assert_eq!(clean_title("(I Can't Get No) Satisfaction"), "(I Can't Get No) Satisfaction");
        assert_eq!(clean_title("(Untitled)"), "(Untitled)");
    }
}
