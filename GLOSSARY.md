# FloatLyric Glossary

## Lyric Bar
The always-on-top window that shows the current lyric line, with the Track Info line under it. The user sets its width. A lyric line wider than that wraps, up to a set number of lines (3 by default), and the height follows. The user can drag it anywhere.
_Avoid_: overlay, floating window, widget

## Track Info
The fixed line under the lyric line in the Lyric Bar: the Now Playing title, artist and album. When it doesn't fit the width it scrolls as a marquee.

## Locked / Unlocked
States of the Lyric Bar. **Locked**: clicks pass through to whatever is underneath, and the bar can't be dragged. **Unlocked**: the bar can be dragged, and its width can be changed.

## Menu
The quick FloatLyric menu that opens from the tray icon. Its last item opens the Settings Window.

## Settings Window
The FloatLyric window with tabs: General, Edit Lyrics, Timing, Tap Sync, Hotkeys and Help. It opens from the gear that appears when the cursor hovers over the Lyric Bar, or from the Menu. It has a dark and a light theme; the user picks one, or follows the Windows setting.
_Avoid_: preferences, options dialog

## Lyrics Folder
The folder holding Local Lyrics. The user can change it. When it changes, the user may move existing Local Lyrics over in one step. Files already present in the new folder are never overwritten.

## Now Playing
The track the Followed Player is currently playing on this PC (title, artist, duration, position). A track with no duration (the player reports no timeline) shows Track Info only, never lyrics.

## Followed Player
The media player whose Windows media session (SMTC) FloatLyric reads Now Playing from and seeks. By default only Spotify. With **Any Player** on (General tab): a playing player beats a paused one, then Spotify, then the one Windows itself shows as current. Seeking always moves the Followed Player.
_Avoid_: source (that's where lyrics come from), media app

## Synced Lyrics
Lyrics where every line has a start time. Can drive the Lyric Bar directly.
_Avoid_: timed lyrics, LRC (LRC is one file format, not the concept)

## Word Timing
When each word of a line of Synced Lyrics starts, and optionally when the line's singing ends. A word is the smallest unit the source times: an English word, or a single Chinese or Japanese character (no word segmentation). A word lasts until the next word starts; the last word lasts until the line's singing ends, or until the next line if that isn't known. Optional: most Synced Lyrics only time whole lines. The words move with their line when the line's time changes. Drives the word-by-word highlight in the Lyric Bar.
_Avoid_: karaoke timing, word-level LRC (enhanced LRC is one file format, not the concept)

## Offset
A per-track shift applied to every line time of that track's Synced Lyrics, used when the whole timeline is early or late.

## Plain Lyrics
Lyrics text with no timing.

## Estimated Timing
Line start times guessed by spreading Plain Lyrics evenly over the track's duration. Only a stand-in until the lyrics have been through Tap Sync.

## Tap Sync
A mode where the user presses a hotkey at the start of each line while the song plays, turning Plain Lyrics into Synced Lyrics.

## Local Lyrics
Synced Lyrics stored on this PC: ones the user imported, made with Tap Sync, or fetched before. They take priority over online lyrics.

## Lyric Extractor
An optional, separate tool that generates Synced Lyrics automatically from the audio. It runs only when explicitly invoked, because it is resource-heavy. Not part of the Lyric Bar.
