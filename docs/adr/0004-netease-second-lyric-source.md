# NetEase Cloud Music as a second online lyrics source, after LRCLIB

About 15–20% of the user's songs have no Synced Lyrics on LRCLIB, mostly Chinese and Japanese ones (#2). When LRCLIB has no Synced Lyrics for a track, FloatLyric searches NetEase Cloud Music's unofficial web API. It searches by title only and accepts a result whose duration is within 2 s of the track's. Lookup order: Local Lyrics → LRCLIB Synced → NetEase Synced → any Plain Lyrics found. Results are cached into the Lyrics Folder like LRCLIB's.

## Considered options

- **Genius**: its official API returns no lyrics, and scraping its pages is a ToS risk. Its search also returned HTTP 403 to plain requests. Rejected.
- **Kugou**: returned no candidates for the test tracks. Rejected.
- **LRCLIB only**: leaves the Chinese and Japanese gap to Tap Sync or the Lyric Extractor. Rejected because NetEase fills most of that gap at no cost to the user.

## Consequences

- The API is unofficial and undocumented. It may change or block requests without notice, and using it may break NetEase's terms. A failure only means no NetEase candidates; the Lyric Bar still works with LRCLIB and Local Lyrics.
- Matching ignores the artist, so a wrong song is more likely than with LRCLIB. "Next candidate" and Local Lyrics are the fix.
- NetEase lyrics often start with credit lines (作词 : …); the adapter drops them from the first lines.
- This narrows ADR 0002's statement that lyrics come only from LRCLIB and Local Lyrics.
