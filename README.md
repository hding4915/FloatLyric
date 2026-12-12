# FloatLyric

English | [繁體中文](README.zh-TW.md)

A lightweight, native Windows floating lyrics bar for Spotify and other media players — built with Rust, Win32, and Direct2D/DirectWrite.

- **Tiny & fast**: ~3.5 MB single executable, ~30 MB RAM idle, ~0% CPU during normal lyric playback.
- **Zero player setup**: Reads track info, playback position, and seeks directly via Windows SMTC — no Spotify API keys or browser extensions required. Follows Spotify first; with **Any player** on, also Apple Music, Windows Media Player, browsers (YouTube) and other players that show in Windows media controls.
- **Multi-source lyrics**: Local `.lrc` folder → optional **Word Timing from NetEase** (opt-in, off by default) → [LRCLIB](https://lrclib.net/) → optional NetEase Cloud Music fallback (opt-in, off by default), with automatic local caching.
- **Built-in Settings Window**: Dark/light themes (or follow Windows), English / Traditional Chinese UI, built-in Help tab, and GitHub Releases update checker.

## Screenshots

| Locked (Dark) | Locked (Bright) | Unlocked (Move & Resize) |
| :---: | :---: | :---: |
| ![Lyric Bar locked on dark background](docs/screenshots/locked_dark_background.png) | ![Lyric Bar locked on bright background](docs/screenshots/locked_bright_background.png) | ![Lyric Bar unlocked with drag handles](docs/screenshots/unlock.png) |

![FloatLyric Settings Window](docs/screenshots/setting_ui.png)

## Features

- **Floating Lyric Bar**: Always-on-top translucent overlay; drag to reposition, drag side handles to resize width, scroll wheel to change font size when unlocked, and click-through when locked.
- **Simplified → Traditional Chinese**: Optionally display Simplified Chinese lyrics and track info in Traditional Chinese without modifying the underlying `.lrc` files (automatically skipped for Japanese tracks containing kana).
- **Edit Lyrics**: Edit `.lrc` timestamps and text directly inside the Settings Window with a live `♪` indicator for the currently sung line, candidate switching, and web search.
- **Timing Adjustment**: Shift whole-track offset or a selected range of lines (clamped so lines never cross neighbours), and double-click any line to seek the player directly to that line.
- **Tap Sync**: Tap along to time plain lyrics manually, with optional rewind-on-undo and start-from-beginning.
- **Global Hotkeys**: Record custom global shortcuts with duplicate and system-conflict detection.
- **Optional AI Lyric Extractor**: Force-align plain lyrics against official YouTube audio using **BS-RoFormer** vocal separation (CUDA; `htdemucs` on CPU) + **HuBERT / Wav2Vec2** CTC alignment (with `faster-whisper` consensus for Chinese/Japanese), reaching **94%** (15-song Dev) / **93.5%** (8-song Holdout) lines within ≤ 0.5 s across 23 EN/ZH/JA benchmark tracks.

## Installation

### Download (Windows 10 / 11)

1. Download `floatlyric.exe` from [GitHub Releases](../../releases).
2. Run `floatlyric.exe` — no installer or runtime needed.
3. Play a song in Spotify Desktop (or, with **Any player** on in Settings → General, any other player); the Lyric Bar appears automatically. A player that reports no timeline shows Track Info only.

> **Note**: Because the release binary is not code-signed, Windows SmartScreen may show a warning on first launch. Click **More info → Run anyway** to proceed, or build from source below.

### Build from source

Requires Windows 10/11 with the [Rust toolchain](https://rustup.rs/) (`x86_64-pc-windows-msvc`) and Visual Studio C++ Build Tools:

```powershell
cargo build --release
.\target\release\floatlyric.exe
```

## Default Global Hotkeys

All hotkeys can be recorded, changed, or cleared in **Settings → Hotkeys** (or `config.toml`):

| Action | Default Hotkey |
| --- | --- |
| Show / Hide Lyric Bar | `Ctrl+Alt+H` |
| Lock / Unlock Lyric Bar | `Ctrl+Alt+L` |
| Lyrics Earlier (`+0.5 s` offset) | `Ctrl+Alt+Z` |
| Lyrics Later (`-0.5 s` offset) | `Ctrl+Alt+X` |
| Next Lyrics Candidate | `Ctrl+Alt+N` |
| Enter / Leave Tap Sync | `Ctrl+Alt+T` |
| Tap Sync: Next Line | `Ctrl+Alt+J` |
| Tap Sync: Undo | `Ctrl+Alt+U` |

## Configuration & Local Lyrics

- **Config file**: `%APPDATA%\FloatLyric\config.toml` (auto-reloaded on save; can also be opened from **Settings → General**)
- **Local lyrics folder**: `%APPDATA%\FloatLyric\lyrics` by default (changeable in **Settings → General**)

Click the gear icon on the Lyric Bar (visible on hover) or right-click the system tray icon → **Settings…** to configure everything visually.

## Optional: Lyric Extractor (AI Timestamp Generation)

Lyric Extractor is **completely optional**. `floatlyric.exe` does not bundle Python or any AI models. If you leave the Lyric Extractor path unset, FloatLyric works purely with local `.lrc` files, LRCLIB, NetEase, and manual Tap Sync.

To enable AI timestamp generation for plain lyrics:

1. Install [uv](https://docs.astral.sh/uv/) (manages Python 3.12 and dependencies automatically).
2. Sync the extractor environment once:
   ```powershell
   cd extractor
   uv sync
   ```
3. In FloatLyric, open **Settings → General → Lyric Extractor** and select `extractor\extractor.cmd`.
4. Choose your preferred Whisper model (dynamically discovered from `faster-whisper`) and compute device (`Auto` / `CUDA` / `CPU`).

> Models are lazy-downloaded per language to your local Hugging Face / PyTorch cache on the **first run** of "Generate lyrics": **BS-RoFormer** (~0.64 GB) + **HuBERT-large** (`en`, ~1.26 GB) + **Wav2Vec2** (`zh` / `ja`, ~1.27 GB each) — **~4.45 GB** total if all 3 languages are used (**~1.9 GB** for English + BS-RoFormer alone), plus the selected Whisper model for `zh`/`ja`/fallback languages.

## Troubleshooting

### The Lyric Bar turns lighter and blurry over white backgrounds

This comes from Windows' **MPO (Multiplane Overlay)**, not from FloatLyric. When MPO kicks in, the display driver blends the translucent bar differently, and the box washes out.

**Fix**: in **Settings → General → Appearance**, raise **Background opacity** (e.g. `0.8`–`0.9+`, such as `0.96`, or set `background_opacity = 0.96` in `config.toml`). A nearly opaque box leaves nothing to wash out.

Disabling MPO system-wide is not recommended: it changes how Windows composites every app. Restarting `dwm.exe` to apply it can also break the monitor driver until the next reboot, which resets colour profiles and DDC/CI tools such as ASUS DisplayWidget Center.

## Architecture

Design decisions are documented as ADRs under [`docs/adr/`](docs/adr/):

- [ADR 0001](docs/adr/0001-rust-win32-not-tauri.md) — Rust + Win32 instead of Tauri
- [ADR 0002](docs/adr/0002-smtc-not-spotify-api.md) — Windows SMTC instead of Spotify Web API
- [ADR 0003](docs/adr/0003-extractor-forced-alignment.md) — Forced alignment for Lyric Extractor
- [ADR 0004](docs/adr/0004-netease-second-lyric-source.md) — NetEase as a second online lyrics source
- [ADR 0005](docs/adr/0005-settings-window-drawn-with-direct2d.md) — Settings Window drawn with Direct2D
- [ADR 0006](docs/adr/0006-extractor-bs-roformer-and-ctc-alignment.md) — Lyric Extractor: BS-RoFormer vocal separation and HuBERT/Wav2Vec2 CTC alignment

## License

[MIT](LICENSE)
