# A Settings Window drawn with Direct2D, with native edit boxes for typing

The spec left out a settings window: everything lived in `config.toml` and the Menu. Editing lyrics, shifting a range of lines, rebinding hotkeys and Tap Sync with on-screen feedback need a real window, so FloatLyric gets a Settings Window with tabs (see GLOSSARY). The gear opens it; the tray Menu keeps quick items plus "Settings…".

The window is a plain Win32 window drawn with Direct2D and DirectWrite, like the Lyric Bar. It has a dark theme (matching the Lyric Bar) and a light one (Windows 11 Settings look), chosen by the user or following Windows. Text entry (the lyrics editor, number boxes) uses native EDIT controls recoloured to the theme, so IME input for Chinese and Japanese, selection, clipboard and undo come for free. Every change saves to `config.toml` at once, so the file stays the single source of truth and hot reload keeps working.

## Considered options

- **Native common controls only** (tab control, checkboxes, list view, hotkey control): least code and smallest exe, but light-only and dated; dark mode for common controls is undocumented. Rejected by the user in favour of the two themes.
- **WebView2 or WinUI 3**: easiest to make pretty, but against ADR 0001 (runtime dependency, memory, exe size). Rejected.

## Consequences

Toggles, sliders, buttons, the tab list and the line list are drawn and hit-tested by hand, which is the bulk of the work. Keyboard focus and screen-reader support for those drawn controls must be added on purpose; they are not free as with native controls. The exe will grow; the < 3 MB target is re-measured after the window lands.
