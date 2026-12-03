//! The testable core: Now Playing and lyric events in, what the Lyric Bar shows (and effects) out.
//! Pure: no OS, no network. Time is injected as `now_ms` (the Clock port), in the same
//! epoch as `NowPlaying::updated_at_ms` (Unix ms).

use crate::lrc::Line;

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub duration_ms: i64,
}

/// One snapshot of Spotify's session, as the MediaSource reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    pub track: Track,
    pub position_ms: i64,
    /// When `position_ms` was true (SMTC LastUpdatedTime), not when we received it.
    pub updated_at_ms: i64,
    pub playing: bool,
}

impl NowPlaying {
    /// Playback position at `now_ms`, interpolated from the last report while playing.
    pub fn position_at(&self, now_ms: i64) -> i64 {
        self.position_ms + if self.playing { now_ms - self.updated_at_ms } else { 0 }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// `None`: no Spotify session.
    NowPlaying(Option<NowPlaying>),
    /// `None`: no Synced Lyrics found for this track.
    LyricsResolved(Track, Option<Vec<Line>>),
    /// The `hide_when_paused` setting from config.toml.
    HideWhenPaused(bool),
    /// The show/hide hotkey.
    ToggleShown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    FetchLyrics(Track),
}

/// Port: where Now Playing comes from (SMTC, filtered to Spotify).
pub trait MediaSource {
    /// `None`: no Spotify session, or nothing loaded in it.
    fn now_playing(&self) -> Option<NowPlaying>;
}

/// Port: where Synced Lyrics come from (LRCLIB). Blocking; the shell runs it off the main loop.
pub trait LyricSource {
    fn fetch(&self, track: &Track) -> Option<Vec<Line>>;
}

#[derive(Default)]
pub struct Core {
    now_playing: Option<NowPlaying>,
    /// Synced Lyrics of the current track; `None` while looking up or when none were found.
    lyrics: Option<Vec<Line>>,
    hide_when_paused: bool,
    /// Hidden by the user with the show/hide hotkey.
    user_hidden: bool,
}

impl Core {
    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::NowPlaying(np) => {
                let changed = np.as_ref().map(|n| &n.track) != self.now_playing.as_ref().map(|n| &n.track);
                self.now_playing = np;
                if changed {
                    self.lyrics = None;
                }
                match &self.now_playing {
                    Some(n) if changed => vec![Effect::FetchLyrics(n.track.clone())],
                    _ => vec![],
                }
            }
            Event::LyricsResolved(track, lyrics) => {
                if self.now_playing.as_ref().is_some_and(|n| n.track == track) {
                    self.lyrics = lyrics;
                }
                vec![]
            }
            Event::HideWhenPaused(on) => {
                self.hide_when_paused = on;
                vec![]
            }
            Event::ToggleShown => {
                self.user_hidden = !self.user_hidden;
                vec![]
            }
        }
    }

    /// What the Lyric Bar shows at `now_ms`; `None` means hidden.
    pub fn display(&self, now_ms: i64) -> Option<String> {
        let n = self.now_playing.as_ref().filter(|n| !self.user_hidden && (n.playing || !self.hide_when_paused))?;
        let position = n.position_at(now_ms);
        let line = self.lyrics.as_ref().and_then(|ls| ls.iter().rev().find(|l| l.time_ms <= position));
        Some(match line {
            Some(l) => l.text.clone(),
            None => format!("{} – {}", n.track.title, n.track.artist),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str) -> Track {
        Track { title: title.into(), artist: "Artist".into(), duration_ms: 200_000 }
    }

    /// Spotify playing `title`, at `position_ms` as of `at_ms`.
    fn playing(title: &str, position_ms: i64, at_ms: i64) -> Event {
        Event::NowPlaying(Some(NowPlaying { track: track(title), position_ms, updated_at_ms: at_ms, playing: true }))
    }

    fn lyrics(title: &str) -> Event {
        Event::LyricsResolved(
            track(title),
            Some(vec![
                Line { time_ms: 1_000, text: format!("{title} one") },
                Line { time_ms: 5_000, text: format!("{title} two") },
                Line { time_ms: 9_000, text: format!("{title} three") },
            ]),
        )
    }

    #[test]
    fn new_track_fetches_lyrics_and_shows_title_artist_meanwhile_and_when_none_found() {
        let mut core = Core::default();
        assert_eq!(core.handle(playing("Song", 0, 0)), vec![Effect::FetchLyrics(track("Song"))]);
        assert_eq!(core.display(3_000).as_deref(), Some("Song – Artist"));

        // A later report for the same track doesn't fetch again.
        assert_eq!(core.handle(playing("Song", 4_000, 4_000)), vec![]);

        core.handle(Event::LyricsResolved(track("Song"), None));
        assert_eq!(core.display(6_000).as_deref(), Some("Song – Artist"));
    }

    #[test]
    fn shows_the_line_being_sung_as_time_passes_between_reports() {
        let mut core = Core::default();
        // Report at wall time 100_000: position 0.
        core.handle(playing("Song", 0, 100_000));
        core.handle(lyrics("Song"));
        assert_eq!(core.display(100_500).as_deref(), Some("Song – Artist")); // before the first line
        assert_eq!(core.display(101_000).as_deref(), Some("Song one"));
        assert_eq!(core.display(105_200).as_deref(), Some("Song two"));
        assert_eq!(core.display(130_000).as_deref(), Some("Song three"));
    }

    #[test]
    fn follows_seek() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song"));
        core.handle(playing("Song", 9_500, 2_000)); // seek forward
        assert_eq!(core.display(2_100).as_deref(), Some("Song three"));
        core.handle(playing("Song", 1_200, 3_000)); // seek back
        assert_eq!(core.display(3_100).as_deref(), Some("Song one"));
    }

    #[test]
    fn paused_keeps_the_current_line_without_advancing() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song"));
        let paused = NowPlaying { track: track("Song"), position_ms: 4_000, updated_at_ms: 4_000, playing: false };
        core.handle(Event::NowPlaying(Some(paused)));
        assert_eq!(core.display(60_000).as_deref(), Some("Song one"));
        core.handle(playing("Song", 4_000, 70_000)); // resume
        assert_eq!(core.display(71_000).as_deref(), Some("Song two"));
    }

    #[test]
    fn hide_when_paused_hides_while_paused_and_shows_again_on_resume() {
        let mut core = Core::default();
        core.handle(Event::HideWhenPaused(true));
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song"));
        assert_eq!(core.display(2_000).as_deref(), Some("Song one"));
        let paused = NowPlaying { track: track("Song"), position_ms: 4_000, updated_at_ms: 4_000, playing: false };
        core.handle(Event::NowPlaying(Some(paused)));
        assert_eq!(core.display(5_000), None);
        core.handle(Event::HideWhenPaused(false)); // turned off in config.toml while paused
        assert_eq!(core.display(5_000).as_deref(), Some("Song one"));
        core.handle(Event::HideWhenPaused(true));
        core.handle(playing("Song", 4_000, 6_000)); // resume
        assert_eq!(core.display(7_000).as_deref(), Some("Song two"));
    }

    #[test]
    fn toggle_shown_hides_and_shows_whatever_is_playing() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(Event::ToggleShown);
        assert_eq!(core.display(1_000), None);
        core.handle(playing("Other", 0, 2_000)); // stays hidden across track changes
        assert_eq!(core.display(2_000), None);
        core.handle(Event::ToggleShown);
        assert_eq!(core.display(2_000).as_deref(), Some("Other – Artist"));
    }

    #[test]
    fn track_change_drops_old_lyrics_and_ignores_a_late_lookup_for_the_old_track() {
        let mut core = Core::default();
        core.handle(playing("A", 0, 0));
        core.handle(lyrics("A"));
        assert_eq!(core.handle(playing("B", 0, 10_000)), vec![Effect::FetchLyrics(track("B"))]);
        assert_eq!(core.display(12_000).as_deref(), Some("B – Artist"));

        core.handle(lyrics("A")); // stale result from an earlier lookup
        assert_eq!(core.display(12_000).as_deref(), Some("B – Artist"));

        core.handle(lyrics("B"));
        assert_eq!(core.display(12_000).as_deref(), Some("B one"));
    }

    #[test]
    fn hidden_when_spotify_session_goes_away() {
        let mut core = Core::default();
        core.handle(playing("Song", 0, 0));
        core.handle(lyrics("Song"));
        core.handle(Event::NowPlaying(None));
        assert_eq!(core.display(2_000), None);
    }

    #[test]
    fn hidden_without_a_spotify_session() {
        let mut core = Core::default();
        core.handle(Event::NowPlaying(None));
        assert_eq!(core.display(0), None);
    }
}
