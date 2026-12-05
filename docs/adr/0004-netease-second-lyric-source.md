# NetEase Cloud Music as a second online lyrics source, after LRCLIB

About 15–20% of the user's songs have no Synced Lyrics on LRCLIB, mostly Chinese and Japanese ones (#2). When LRCLIB has no Synced Lyrics for a track, FloatLyric can search NetEase Cloud Music's unofficial web API. It searches by title only and accepts a result whose duration is within 2 s of the track's. Lookup order: Local Lyrics → LRCLIB Synced → NetEase Synced (when enabled) → any Plain Lyrics found. Results are cached into the Lyrics Folder like LRCLIB's.

**Update (v0.2.0)**: Because the NetEase endpoint is unofficial and undocumented, `netease_lyrics` defaults to `false` (opt-in) for new installations. Users can enable it in **Settings → General** (or `config.toml`) after seeing the unofficial-source notice; existing `config.toml` files that already saved `netease_lyrics = true` keep their setting.

## Considered options

- **Genius**: its official API returns no lyrics, and scraping its pages is a ToS risk. Its search also returned HTTP 403 to plain requests. Rejected.
- **Kugou**: returned no candidates for the test tracks. Rejected.
- **LRCLIB only**: leaves the Chinese and Japanese gap to Tap Sync or the Lyric Extractor. Rejected because NetEase fills most of that gap at no cost to the user.
- **NetEase enabled by default**: earlier default, revised in v0.2.0 so FloatLyric does not call an unofficial third-party API without the user opting in.

## Consequences

- The API is unofficial and undocumented. It may change or block requests without notice, and using it may break NetEase's terms. A failure only means no NetEase candidates; the Lyric Bar still works with LRCLIB and Local Lyrics.
- New users who want NetEase fallback for Chinese/Japanese tracks need to flip one toggle in Settings → General.
- Matching ignores the artist, so a wrong song is more likely than with LRCLIB. "Next candidate" and Local Lyrics are the fix.
- NetEase lyrics often start with credit lines (作词 : …); the adapter drops them from the first lines.
- This narrows ADR 0002's statement that lyrics come only from LRCLIB and Local Lyrics.
