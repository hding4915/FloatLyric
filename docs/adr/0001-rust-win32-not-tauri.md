# Rust with raw Win32 + DirectWrite, not Tauri or a GPU UI toolkit

The Lyric Bar only ever draws one line of text, and the goal is a small executable and minimal idle resources. We use Rust with the `windows` crate, which draws a layered Win32 window and renders text with DirectWrite. Our targets are an executable under 3 MB and under 20 MB of RAM. DirectWrite also gives us system CJK font fallback without bundling fonts. This ties FloatLyric to Windows.

## Considered Options

- **Tauri**: quickest to build, but the WebView2 process alone costs an estimated 50–100 MB of RAM for one line of text.
- **egui/eframe**: needs a GPU context and an estimated 30–60 MB of RAM. CJK fonts must be bundled, which makes the executable larger, or loaded from the system at runtime.
- **C#/WPF**: depends on the .NET runtime and uses more memory.
