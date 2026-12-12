//! MediaSource adapter: Windows SMTC (ADR 0002). Follows Spotify's session, or with `any_player`
//! the session `choose` picks.

use crate::core::{MediaSource, NowPlaying, Track};
use std::cell::RefCell;
use std::cmp::Reverse;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

pub struct Smtc {
    manager: Manager,
    /// Last good read, returned when a read fails, so a transient error doesn't look like the player closing.
    last: RefCell<Option<NowPlaying>>,
    /// The session the last good read came from: seek moves that player, the one whose lyrics show.
    session: RefCell<Option<Session>>,
}

/// Whether an SMTC session's app id is Spotify's ("Spotify.exe", or the Microsoft Store app's).
fn is_spotify(app_id: &str) -> bool {
    app_id.contains("Spotify")
}

/// Which of `sessions` (app id, playing) to follow, as an index. Spotify only: the first Spotify
/// session. Any player: a Playing session beats a paused one; then Spotify; then the system's current
/// session (`current`, its app id); then the earliest.
fn choose(sessions: &[(String, bool)], current: Option<&str>, any_player: bool) -> Option<usize> {
    if !any_player {
        return sessions.iter().position(|(id, _)| is_spotify(id));
    }
    // min_by_key keeps the first of equal keys, so ties go to the earliest session.
    let rank = |(id, playing): &(String, bool)| Reverse((*playing, is_spotify(id), current == Some(id.as_str())));
    (0..sessions.len()).min_by_key(|&i| rank(&sessions[i]))
}

/// Title and artist from a non-Spotify player, made findable by the lyric lookup. Conservative:
/// - a YouTube auto-generated channel's " - Topic" is dropped from the artist ("Band - Topic");
/// - a music-video title "Artist - Title" is split when the reported artist is that Artist as a
///   channel name (case, spaces and a "VEVO" suffix ignored: "BandVEVO"). Any other " - " is left
///   alone: it may be part of the title ("Song - Live").
fn normalize(title: &str, artist: &str) -> (String, String) {
    let artist = artist.strip_suffix(" - Topic").unwrap_or(artist).trim();
    let key = channel_key(artist);
    if let Some((a, t)) = title.split_once(" - ").map(|(a, t)| (a.trim(), t.trim()))
        && !key.is_empty()
        && !t.is_empty()
        && channel_key(a) == key
    {
        return (t.into(), a.into());
    }
    (title.into(), artist.into())
}

/// A channel or artist name compared loosely: lowercase, no whitespace, no "VEVO" suffix.
fn channel_key(name: &str) -> String {
    let mut key: String = name.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    if key.ends_with("vevo") {
        key.truncate(key.len() - 4);
    }
    key
}

/// The track's duration, or 0 when the player reports no usable timeline (no end time, or a
/// position never updated, i.e. before 1970). With 0 the core shows only Track Info, never lyrics
/// at a position it can't know.
fn timed_duration(end_ms: i64, updated_at_ms: i64) -> i64 {
    if end_ms > 0 && updated_at_ms > 0 { end_ms } else { 0 }
}

fn app_id(s: &Session) -> windows::core::Result<String> {
    Ok(s.SourceAppUserModelId()?.to_string_lossy())
}

fn is_playing(s: &Session) -> windows::core::Result<bool> {
    Ok(s.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing)
}

/// Milliseconds as WinRT TimeSpan ticks (100 ns), as `TryChangePlaybackPositionAsync` takes them.
fn to_ticks(ms: i64) -> i64 {
    ms * 10_000
}

/// The Now Playing to report after a read: a successful read (also `None`, the player closed) replaces
/// `last`; a failed one returns `last` unchanged.
fn settle<E>(last: &mut Option<NowPlaying>, read: Result<Option<NowPlaying>, E>) -> Option<NowPlaying> {
    match read {
        Ok(np) => {
            *last = np.clone();
            np
        }
        Err(_) => last.clone(),
    }
}

impl Smtc {
    pub fn new() -> windows::core::Result<Self> {
        Ok(Self { manager: Manager::RequestAsync()?.join()?, last: RefCell::default(), session: RefCell::default() })
    }

    fn read(&self, any_player: bool) -> windows::core::Result<Option<(Session, NowPlaying)>> {
        let sessions: Vec<Session> = self.manager.GetSessions()?.into_iter().collect();
        // Playing status only matters when choosing among any players. An error (a session closing)
        // fails the read, so the last good one is kept for this tick.
        let info = sessions.iter().map(|s| Ok((app_id(s)?, any_player && is_playing(s)?))).collect::<windows::core::Result<Vec<_>>>()?;
        // No current session comes back as an error (a null session), not a failed read.
        let current = any_player.then(|| self.manager.GetCurrentSession().and_then(|s| app_id(&s)).ok()).flatten();
        let Some(i) = choose(&info, current.as_deref(), any_player) else {
            return Ok(None);
        };
        let (s, id) = (&sessions[i], &info[i].0);
        let props = s.TryGetMediaPropertiesAsync()?.join()?;
        let (title, artist) = (props.Title()?.to_string_lossy(), props.Artist()?.to_string_lossy());
        if title.is_empty() {
            return Ok(None);
        }
        let (title, artist) = if is_spotify(id) { (title, artist) } else { normalize(&title, &artist) };
        let timeline = s.GetTimelineProperties()?;
        // LastUpdatedTime, not receipt time: measured p95 drift < 1 ms vs 0.24 s (#2).
        let updated_at_ms = timeline.LastUpdatedTime()?.unix_millis();
        let now_playing = NowPlaying {
            track: Track { title, artist, duration_ms: timed_duration(timeline.EndTime()?.whole_millis(), updated_at_ms) },
            album: props.AlbumTitle()?.to_string_lossy(),
            position_ms: timeline.Position()?.whole_millis(),
            updated_at_ms,
            playing: is_playing(s)?,
        };
        Ok(Some((s.clone(), now_playing)))
    }
}

impl MediaSource for Smtc {
    fn seek(&self, position_ms: i64) {
        let sought = match &*self.session.borrow() {
            Some(s) => s.TryChangePlaybackPositionAsync(to_ticks(position_ms)).and_then(|op| op.join()),
            None => Ok(false),
        };
        if !matches!(sought, Ok(true)) {
            eprintln!("The player didn't seek to {position_ms} ms: {sought:?}");
        }
    }

    fn now_playing(&self, any_player: bool) -> Option<NowPlaying> {
        let read = self.read(any_player).inspect_err(|e| eprintln!("SMTC read failed: {e}"));
        let read = read.map(|r| {
            let (session, np) = r.unzip();
            *self.session.borrow_mut() = session;
            np
        });
        settle(&mut self.last.borrow_mut(), read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Foundation::{DateTime, TimeSpan};

    fn now_playing(title: &str) -> NowPlaying {
        NowPlaying {
            track: Track { title: title.into(), artist: "Band".into(), duration_ms: 200_000 },
            album: String::new(),
            position_ms: 1_000,
            updated_at_ms: 1_700_000_000_000,
            playing: true,
        }
    }

    const SPOTIFY: &str = "Spotify.exe";
    const STORE_SPOTIFY: &str = "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify";
    const MUSIC: &str = "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic";
    const CHROME: &str = "Chrome";

    /// Sessions as `choose` gets them; `true`: Playing.
    fn sessions(list: &[(&str, bool)]) -> Vec<(String, bool)> {
        list.iter().map(|(id, playing)| (id.to_string(), *playing)).collect()
    }

    fn any(list: &[(&str, bool)], current: Option<&str>) -> Option<usize> {
        choose(&sessions(list), current, true)
    }

    #[test]
    fn spotify_app_ids_are_recognised() {
        assert!(is_spotify("Spotify.exe"));
        assert!(is_spotify("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(!is_spotify("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"));
        assert!(!is_spotify("chrome.exe"));
        assert!(!is_spotify(""));
    }

    #[test]
    fn spotify_only_follows_the_first_spotify_session_playing_or_not() {
        let list = sessions(&[(CHROME, true), (SPOTIFY, false), (STORE_SPOTIFY, true)]);
        assert_eq!(choose(&list, Some(CHROME), false), Some(1));
    }

    #[test]
    fn spotify_only_ignores_other_players() {
        assert_eq!(choose(&sessions(&[(CHROME, true), (MUSIC, true)]), Some(CHROME), false), None);
        assert_eq!(choose(&[], None, false), None);
    }

    #[test]
    fn any_player_with_no_sessions_is_none() {
        assert_eq!(any(&[], None), None);
        assert_eq!(any(&[], Some(CHROME)), None, "a current session that isn't listed");
    }

    #[test]
    fn any_player_prefers_spotify_when_both_play_or_both_are_paused() {
        assert_eq!(any(&[(CHROME, true), (SPOTIFY, true)], Some(CHROME)), Some(1));
        assert_eq!(any(&[(CHROME, false), (SPOTIFY, false)], Some(CHROME)), Some(1));
    }

    #[test]
    fn any_player_prefers_a_playing_session_over_paused_spotify() {
        assert_eq!(any(&[(SPOTIFY, false), (CHROME, true)], None), Some(1));
    }

    #[test]
    fn any_player_without_spotify_follows_the_current_session() {
        assert_eq!(any(&[(CHROME, false), (MUSIC, false)], Some(MUSIC)), Some(1));
        assert_eq!(any(&[(CHROME, true), (MUSIC, true)], Some(MUSIC)), Some(1));
    }

    #[test]
    fn any_player_prefers_playing_over_the_paused_current_session() {
        assert_eq!(any(&[(MUSIC, false), (CHROME, true)], Some(MUSIC)), Some(1));
    }

    #[test]
    fn any_player_ties_go_to_the_earliest_session() {
        assert_eq!(any(&[(CHROME, true), (MUSIC, true)], None), Some(0));
        assert_eq!(any(&[(CHROME, false), (MUSIC, false)], Some("gone.exe")), Some(0));
        assert_eq!(any(&[(SPOTIFY, true), (STORE_SPOTIFY, true)], None), Some(0));
    }

    #[test]
    fn any_player_with_a_single_session_follows_it() {
        assert_eq!(any(&[(MUSIC, false)], None), Some(0));
    }

    fn pair(title: &str, artist: &str) -> (String, String) {
        (title.into(), artist.into())
    }

    #[test]
    fn topic_channel_suffix_is_dropped() {
        assert_eq!(normalize("Never Gonna Give You Up", "Rick Astley - Topic"), pair("Never Gonna Give You Up", "Rick Astley"));
    }

    #[test]
    fn music_video_title_is_split_when_the_channel_is_the_artist() {
        let want = pair("Never Gonna Give You Up (Official Music Video)", "Rick Astley");
        assert_eq!(normalize("Rick Astley - Never Gonna Give You Up (Official Music Video)", "Rick Astley"), want);
        assert_eq!(normalize("Rick Astley - Never Gonna Give You Up (Official Music Video)", "RickAstleyVEVO"), want);
        assert_eq!(normalize("Rick Astley - Never Gonna Give You Up (Official Music Video)", "rick astley - Topic"), want);
        assert_eq!(normalize("YOASOBI - アイドル", "YOASOBI"), pair("アイドル", "YOASOBI"));
    }

    #[test]
    fn only_the_first_dash_splits() {
        assert_eq!(normalize("Band - Song - Live", "Band"), pair("Song - Live", "Band"));
    }

    #[test]
    fn dash_titles_from_another_artist_or_channel_are_left_alone() {
        assert_eq!(normalize("Song - Live", "Band"), pair("Song - Live", "Band"), "a version, not an artist");
        assert_eq!(normalize("Rick Astley - Never Gonna Give You Up", "Some Label"), pair("Rick Astley - Never Gonna Give You Up", "Some Label"));
        assert_eq!(normalize("Song - Live", ""), pair("Song - Live", ""), "no artist to confirm the split");
    }

    #[test]
    fn plain_metadata_is_unchanged() {
        assert_eq!(normalize("Hello", "Adele"), pair("Hello", "Adele"));
        assert_eq!(normalize("Hello", ""), pair("Hello", ""));
        assert_eq!(normalize("Topic", "Band"), pair("Topic", "Band"));
        assert_eq!(normalize("Band - ", "Band"), pair("Band - ", "Band"), "nothing after the dash");
        assert_eq!(normalize("VEVO - Song", ""), pair("VEVO - Song", ""), "an empty key confirms nothing");
        assert_eq!(normalize("Hyphen-ated - Title", "Other"), pair("Hyphen-ated - Title", "Other"));
    }

    #[test]
    fn channel_names_compare_loosely() {
        assert_eq!(channel_key("Rick Astley"), "rickastley");
        assert_eq!(channel_key("RickAstleyVEVO"), "rickastley");
        assert_eq!(channel_key("VEVO"), "");
    }

    #[test]
    fn no_usable_timeline_reports_no_duration() {
        assert_eq!(timed_duration(200_000, 1_700_000_000_000), 200_000);
        assert_eq!(timed_duration(0, 1_700_000_000_000), 0, "no end time");
        assert_eq!(timed_duration(200_000, DateTime::default().unix_millis()), 0, "never updated");
        assert_eq!(timed_duration(-1, 1_700_000_000_000), 0);
    }

    #[test]
    fn seek_position_is_in_100_ns_ticks() {
        assert_eq!(to_ticks(0), 0);
        assert_eq!(to_ticks(1), 10_000);
        assert_eq!(to_ticks(90_000), 900_000_000);
        for ms in [0, 1, 1_234, 3_600_000] {
            assert_eq!(TimeSpan::from_ticks(to_ticks(ms)).whole_millis(), ms, "round trip of {ms} ms");
        }
    }

    #[test]
    fn successful_read_replaces_the_last_one() {
        let mut last = Some(now_playing("Old"));
        assert_eq!(settle::<()>(&mut last, Ok(Some(now_playing("New")))), Some(now_playing("New")));
        assert_eq!(last, Some(now_playing("New")));
    }

    #[test]
    fn player_closing_clears_the_last_read() {
        let mut last = Some(now_playing("Old"));
        assert_eq!(settle::<()>(&mut last, Ok(None)), None);
        assert_eq!(last, None);
    }

    #[test]
    fn failed_read_keeps_reporting_the_last_good_one() {
        let mut last = Some(now_playing("Old"));
        assert_eq!(settle(&mut last, Err("transient")), Some(now_playing("Old")));
        assert_eq!(last, Some(now_playing("Old")));

        let mut none = None;
        assert_eq!(settle(&mut none, Err("before any good read")), None);
    }
}
