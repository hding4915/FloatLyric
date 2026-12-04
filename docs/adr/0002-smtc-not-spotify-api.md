# Read Now Playing from Windows SMTC, not the Spotify Web API

We read the current track and playback position from Windows' System Media Transport Controls (SMTC), filtered to Spotify's session. We don't call the Spotify Web API. This means no OAuth, no Spotify developer app and no network polling. The Web API also has no lyrics endpoint, so it would only have given us track info, which SMTC already provides locally.

## Consequences

Only playback in the Spotify desktop app on this PC is visible. Phone or Spotify Connect playback on other devices is not. Lyrics come from LRCLIB, NetEase (ADR 0004) and Local Lyrics, never from Spotify's internal (ToS-restricted) lyrics endpoint.
