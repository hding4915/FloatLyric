//! MediaSource adapter: Windows SMTC, filtered to Spotify's session (ADR 0002).

use crate::core::{MediaSource, NowPlaying, Track};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

pub struct Smtc {
    manager: Manager,
}

impl Smtc {
    pub fn new() -> windows::core::Result<Self> {
        Ok(Self { manager: Manager::RequestAsync()?.join()? })
    }

    fn read(&self) -> windows::core::Result<Option<NowPlaying>> {
        for s in self.manager.GetSessions()? {
            if !s.SourceAppUserModelId()?.to_string_lossy().contains("Spotify") {
                continue;
            }
            let props = s.TryGetMediaPropertiesAsync()?.join()?;
            let title = props.Title()?.to_string_lossy();
            if title.is_empty() {
                return Ok(None);
            }
            let timeline = s.GetTimelineProperties()?;
            return Ok(Some(NowPlaying {
                track: Track {
                    title,
                    artist: props.Artist()?.to_string_lossy(),
                    duration_ms: timeline.EndTime()?.whole_millis(),
                },
                position_ms: timeline.Position()?.whole_millis(),
                // LastUpdatedTime, not receipt time: measured p95 drift < 1 ms vs 0.24 s (#2).
                updated_at_ms: timeline.LastUpdatedTime()?.unix_millis(),
                playing: s.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing,
            }));
        }
        Ok(None)
    }
}

impl MediaSource for Smtc {
    fn now_playing(&self) -> Option<NowPlaying> {
        self.read().inspect_err(|e| eprintln!("SMTC read failed: {e}")).ok().flatten()
    }
}
