//! MediaSource adapter: Windows SMTC, filtered to Spotify's session (ADR 0002).

use crate::core::{MediaSource, NowPlaying, Track};
use std::cell::RefCell;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

pub struct Smtc {
    manager: Manager,
    /// Last good read, returned when a read fails, so a transient error doesn't look like Spotify closing.
    last: RefCell<Option<NowPlaying>>,
}

/// Whether an SMTC session's app id is Spotify's ("Spotify.exe", or the Microsoft Store app's).
fn is_spotify(app_id: &str) -> bool {
    app_id.contains("Spotify")
}

/// The first of `sessions` whose `app_id` is Spotify's. Sessions after it aren't asked for their id.
fn find_spotify<S>(
    sessions: impl IntoIterator<Item = S>,
    app_id: impl Fn(&S) -> windows::core::Result<String>,
) -> windows::core::Result<Option<S>> {
    for s in sessions {
        if is_spotify(&app_id(&s)?) {
            return Ok(Some(s));
        }
    }
    Ok(None)
}

fn app_id(s: &Session) -> windows::core::Result<String> {
    Ok(s.SourceAppUserModelId()?.to_string_lossy())
}

/// Milliseconds as WinRT TimeSpan ticks (100 ns), as `TryChangePlaybackPositionAsync` takes them.
fn to_ticks(ms: i64) -> i64 {
    ms * 10_000
}

/// The Now Playing to report after a read: a successful read (also `None`, Spotify closed) replaces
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
        Ok(Self { manager: Manager::RequestAsync()?.join()?, last: RefCell::default() })
    }

    fn read(&self) -> windows::core::Result<Option<NowPlaying>> {
        let Some(s) = find_spotify(self.manager.GetSessions()?, app_id)? else {
            return Ok(None);
        };
        let props = s.TryGetMediaPropertiesAsync()?.join()?;
        let title = props.Title()?.to_string_lossy();
        if title.is_empty() {
            return Ok(None);
        }
        let timeline = s.GetTimelineProperties()?;
        Ok(Some(NowPlaying {
            track: Track {
                title,
                artist: props.Artist()?.to_string_lossy(),
                duration_ms: timeline.EndTime()?.whole_millis(),
            },
            album: props.AlbumTitle()?.to_string_lossy(),
            position_ms: timeline.Position()?.whole_millis(),
            // LastUpdatedTime, not receipt time: measured p95 drift < 1 ms vs 0.24 s (#2).
            updated_at_ms: timeline.LastUpdatedTime()?.unix_millis(),
            playing: s.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing,
        }))
    }
}

impl MediaSource for Smtc {
    fn seek(&self, position_ms: i64) {
        let sought = (|| -> windows::core::Result<bool> {
            match find_spotify(self.manager.GetSessions()?, app_id)? {
                Some(s) => s.TryChangePlaybackPositionAsync(to_ticks(position_ms))?.join(),
                None => Ok(false),
            }
        })();
        if !matches!(sought, Ok(true)) {
            eprintln!("Spotify didn't seek to {position_ms} ms: {sought:?}");
        }
    }

    fn now_playing(&self) -> Option<NowPlaying> {
        let read = self.read().inspect_err(|e| eprintln!("SMTC read failed: {e}"));
        settle(&mut self.last.borrow_mut(), read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Foundation::TimeSpan;
    use windows::core::{Error, HRESULT};

    fn now_playing(title: &str) -> NowPlaying {
        NowPlaying {
            track: Track { title: title.into(), artist: "Band".into(), duration_ms: 200_000 },
            album: String::new(),
            position_ms: 1_000,
            updated_at_ms: 1_700_000_000_000,
            playing: true,
        }
    }

    fn ok_id(id: &&str) -> windows::core::Result<String> {
        Ok(id.to_string())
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
    fn finds_the_first_spotify_session() {
        let sessions = ["chrome.exe", "Spotify.exe", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"];
        assert_eq!(find_spotify(sessions, ok_id).unwrap(), Some("Spotify.exe"));
    }

    #[test]
    fn no_spotify_session_is_none() {
        assert_eq!(find_spotify(["chrome.exe", "vlc.exe"], ok_id).unwrap(), None);
        assert_eq!(find_spotify(Vec::<&str>::new(), ok_id).unwrap(), None);
    }

    #[test]
    fn sessions_after_spotify_are_not_asked_for_their_id() {
        let asked = RefCell::new(Vec::new());
        let found = find_spotify(["chrome.exe", "Spotify.exe", "vlc.exe"], |id| {
            asked.borrow_mut().push(*id);
            Ok(id.to_string())
        });
        assert_eq!(found.unwrap(), Some("Spotify.exe"));
        assert_eq!(asked.into_inner(), ["chrome.exe", "Spotify.exe"]);
    }

    #[test]
    fn app_id_error_before_spotify_is_returned() {
        let found = find_spotify(["broken", "Spotify.exe"], |id| {
            if *id == "broken" { Err(Error::new(HRESULT(-1), "gone")) } else { Ok(id.to_string()) }
        });
        assert!(found.is_err());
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
    fn spotify_closing_clears_the_last_read() {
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
