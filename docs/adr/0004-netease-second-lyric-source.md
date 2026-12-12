# NetEase Cloud Music as a second online lyrics source, after LRCLIB

About 15–20% of the user's songs have no Synced Lyrics on LRCLIB, mostly Chinese and Japanese ones (#2). When LRCLIB has no Synced Lyrics for a track, FloatLyric can search NetEase Cloud Music's unofficial web API. It searches by title only and accepts a result whose duration is within 2 s of the track's. Lookup order: Local Lyrics → LRCLIB Synced → NetEase Synced (when enabled) → any Plain Lyrics found. Results are cached into the Lyrics Folder like LRCLIB's.

**Update (v0.2.0)**: Because the NetEase endpoint is unofficial and undocumented, `netease_lyrics` defaults to `false` (opt-in) for new installations. Users can enable it in **Settings → General** (or `config.toml`) after seeing the unofficial-source notice; existing `config.toml` files that already saved `netease_lyrics = true` keep their setting.

**Update (Word Timing)**: A second, separate opt-in toggle (**Word Timing from NetEase**, `netease_word_timing`, off by default) fetches NetEase's word-timed lyrics (`yrc`, via `/api/song/lyric/v1?yv=1`) and caches them as enhanced LRC with a trailing end tag per line. With it on, NetEase is searched even when LRCLIB has Synced Lyrics, and a NetEase result with Word Timing within 2 s of the track's duration beats LRCLIB's line-only one. It does not need `netease_lyrics` to be on. Local Lyrics still win and are never replaced automatically, because a cached download can't be told apart from lyrics the user made or adjusted; "Next candidate" is how to switch. It is tried for every language. Spot check (2026-12-12): coverage is uneven: 4 of 5 English songs and 1 of 4 Chinese ones (孤勇者, timed per character) had `yrc`, the Japanese ones tried had none; the Lyric Extractor covers what NetEase lacks. `yrc` credit lines (JSON metadata and leading credit lines) are dropped with the same rules as `lrc`, and missing spaces between adjacent Latin-script word pieces (`La`, `vie`, `en`) are restored without splitting contractions (`it`, `’`, `s`).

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
