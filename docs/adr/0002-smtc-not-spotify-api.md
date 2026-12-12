# Read Now Playing from Windows SMTC, not the Spotify Web API

We read the current track and playback position from Windows' System Media Transport Controls (SMTC), filtered to Spotify's session. We don't call the Spotify Web API. This means no OAuth, no Spotify developer app and no network polling. The Web API also has no lyrics endpoint, so it would only have given us track info, which SMTC already provides locally.

## Consequences

Only playback on this PC is visible.

Update (any player): the Settings Window's **Any Player** toggle widens the filter to any SMTC session (the Followed Player, see GLOSSARY): Spotify still wins a tie, so Spotify users see the same track. Config files from before the toggle keep Spotify only; new installs turn it on. Other players' metadata is lightly normalised (YouTube "Artist - Title" and " - Topic"), and a player with no timeline gets Track Info only.

With Spotify, only the Spotify desktop app is visible. Phone or Spotify Connect playback on other devices is not. Lyrics come from LRCLIB, NetEase (ADR 0004) and Local Lyrics, never from Spotify's internal (ToS-restricted) lyrics endpoint.
