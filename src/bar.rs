//! The Lyric Bar: a one-line, always-on-top, layered Win32 window. Text is drawn with
//! Direct2D + DirectWrite into a per-pixel-alpha bitmap (ADR 0001); DirectWrite's system
//! font fallback covers CJK, so no fonts are bundled. Manual QA only (spec #1, Testing Decisions).
//!
//! Locked: clicks pass through. Unlocked: drag to move, mouse wheel to resize.
//! The Menu opens from the tray icon, or from a gear window that shows while the cursor is over
//! the bar; the cursor is polled, so this works while Locked too.

use crate::config::{self, Config, Hotkeys, Position};
use std::cell::{Cell, RefCell};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONINFORMATION, MB_ICONWARNING, MB_ICONQUESTION, MB_OK, MB_TOPMOST, MB_YESNO, MESSAGEBOX_RESULT, MESSAGEBOX_STYLE, MessageBoxW};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
    ANTIALIASED_QUALITY, BeginPaint, CLIP_DEFAULT_PRECIS, CreateDIBSection, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, PtInRect, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, ShellExecuteW, Shell_NotifyIconW};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, HTCAPTION, SetWindowLongPtrW,
    WM_EXITSIZEMOVE, WM_HOTKEY, WM_MOUSEWHEEL, WM_NCHITTEST, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, RegisterClassW,
    SPI_GETWORKAREA, SW_HIDE, SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ShowWindow,
    SystemParametersInfoW, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, AppendMenuW, CreatePopupMenu, DestroyMenu, GetClientRect,
    GetCursorPos, HWND_TOPMOST, IDC_HAND, IDI_APPLICATION, IsWindowVisible, LoadCursorW, LoadIconW, MA_NOACTIVATE,
    MF_CHECKED, MF_ENABLED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, PostMessageW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SetForegroundWindow, SetWindowPos, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_NULL, WM_PAINT, WM_RBUTTONUP, CS_HREDRAW, CS_VREDRAW,
};
use windows::core::{PCWSTR, Result, w};
use windows_numerics::Vector2;

const PAD_X: f32 = 16.0;
const PAD_Y: f32 = 6.0;
const CORNER: f32 = 8.0;
const BOTTOM_GAP: f32 = 48.0; // above the taskbar

pub struct LyricBar {
    hwnd: HWND,
    dwrite: IDWriteFactory,
    format: IDWriteTextFormat,
    target: ID2D1DCRenderTarget,
    rgb: [f32; 3],
    background_opacity: f32,
    position: Option<Position>,
    locked: bool,
    gear: HWND,
    hover: Hover,
}

/// What the user did to the Lyric Bar, collected by `pump_messages`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    ShowHideHotkey,
    LockUnlockHotkey,
    /// Enter or leave Tap Sync (also the Menu item).
    TapSyncHotkey,
    TapNextHotkey,
    TapUndoHotkey,
    /// An Offset hotkey: the Offset change in ms.
    OffsetHotkey(i64),
    NextCandidateHotkey,
    /// Dropped after a drag; the bar's new top centre.
    Moved(Position),
    /// Mouse-wheel notches over the Unlocked bar; positive is away from the user.
    Wheel(i32),
    /// The tray icon or the gear was clicked; call `open_menu`.
    OpenMenu,
    // Menu items. Show/hide and lock/unlock reuse the hotkey inputs above.
    OpenConfig,
    ChangeLyricsFolder,
    StartWithWindows,
    GenerateLyrics,
    Quit,
}

const HOTKEY_SHOW_HIDE: i32 = 1;
const HOTKEY_LOCK_UNLOCK: i32 = 2;
const HOTKEY_LYRICS_EARLIER: i32 = 3;
const HOTKEY_LYRICS_LATER: i32 = 4;
const HOTKEY_NEXT_CANDIDATE: i32 = 5;
const HOTKEY_TAP_SYNC: i32 = 6;
const HOTKEY_TAP_NEXT: i32 = 7;
const HOTKEY_TAP_UNDO: i32 = 8;
const WM_TRAY: u32 = WM_APP + 1;
const TRAY_ID: u32 = 1;
const GEAR_GAP: i32 = 4; // px between the bar and the gear

thread_local! {
    static INPUTS: RefCell<Vec<Input>> = const { RefCell::new(Vec::new()) };
    /// Wheel delta not yet worth a notch (precision touchpads send small steps).
    static WHEEL: Cell<i32> = const { Cell::new(0) };
}

impl LyricBar {
    /// Starts Locked, styled by `config` (fields `Config::parse` validated).
    pub fn new(config: &Config) -> Result<Self> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(None)?;
            let class = w!("FloatLyricBar");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: class, ..Default::default() });
            // WS_EX_TRANSPARENT: starts Locked (clicks pass through).
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                class,
                w!("FloatLyric"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            let gear_class = w!("FloatLyricGear");
            RegisterClassW(&WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW, // repaint the whole gear when the font size resizes it
                lpfnWndProc: Some(gear_proc),
                hInstance: instance.into(),
                lpszClassName: gear_class,
                hCursor: LoadCursorW(None, IDC_HAND)?,
                ..Default::default()
            });
            let gear = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                gear_class,
                w!("FloatLyric Menu"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            // shortcut: stock icon and no re-add after Explorer restarts (TaskbarCreated); add both if missed.
            let mut tray = tray_data(hwnd);
            tray.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            tray.uCallbackMessage = WM_TRAY;
            tray.hIcon = LoadIconW(None, IDI_APPLICATION)?;
            for (d, c) in tray.szTip.iter_mut().zip("FloatLyric".encode_utf16()) {
                *d = c;
            }
            if !Shell_NotifyIconW(NIM_ADD, &tray).as_bool() {
                eprintln!("Tray icon not added; the gear still opens the Menu");
            }

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let format = text_format(&dwrite, config)?;

            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dpi = GetDpiForWindow(hwnd) as f32;
            let target = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                // Software: a hardware target loads the GPU driver, costing ~400 MB private memory for one line of text.
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: dpi,
                dpiY: dpi,
                ..Default::default()
            })?;
            // ClearType needs an opaque background; ours is translucent.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Self {
                hwnd,
                format,
                dwrite,
                target,
                rgb: config.rgb().unwrap_or([1.0; 3]),
                background_opacity: config.background_opacity,
                position: config.position,
                locked: true,
                gear,
                hover: Hover::default(),
            })
        }
    }

    /// Takes font, colour, opacity and position from `config`; the next `show` draws with them.
    pub fn apply(&mut self, config: &Config) -> Result<()> {
        self.format = text_format(&self.dwrite, config)?;
        self.rgb = config.rgb().unwrap_or([1.0; 3]);
        self.background_opacity = config.background_opacity;
        self.position = config.position;
        Ok(())
    }

    /// (Re)binds the global hotkeys. A combination another app already holds is reported and skipped.
    pub fn register_hotkeys(&self, hotkeys: &Hotkeys) {
        for (id, combo) in [
            (HOTKEY_SHOW_HIDE, &hotkeys.show_hide),
            (HOTKEY_LOCK_UNLOCK, &hotkeys.lock_unlock),
            (HOTKEY_TAP_SYNC, &hotkeys.tap_sync),
            (HOTKEY_TAP_NEXT, &hotkeys.tap_next),
            (HOTKEY_TAP_UNDO, &hotkeys.tap_undo),
            (HOTKEY_LYRICS_EARLIER, &hotkeys.lyrics_earlier),
            (HOTKEY_LYRICS_LATER, &hotkeys.lyrics_later),
            (HOTKEY_NEXT_CANDIDATE, &hotkeys.next_candidate),
        ] {
            unsafe {
                let _ = UnregisterHotKey(Some(self.hwnd), id);
                let registered = config::parse_hotkey(combo).map_err(|e| e.to_string()).and_then(|(mods, vk)| {
                    RegisterHotKey(Some(self.hwnd), id, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, vk).map_err(|e| e.to_string())
                });
                if let Err(e) = registered {
                    eprintln!("Hotkey {combo} not registered: {e}");
                }
            }
        }
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    /// Locked: clicks pass through. Unlocked: the bar takes the mouse (drag, wheel) and gets an outline.
    /// The next `show` redraws the outline.
    pub fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let t = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if locked { style | t } else { style & !t });
        }
    }

    /// Shows or hides the gear next to the bar from where the cursor is; call it every tick.
    pub fn track_hover(&mut self, now_ms: i64) {
        unsafe {
            let shown = IsWindowVisible(self.hwnd).as_bool();
            let (mut bar, mut cursor) = (RECT::default(), POINT::default());
            let ok = shown && GetWindowRect(self.hwnd, &mut bar).is_ok() && GetCursorPos(&mut cursor).is_ok();
            let size = bar.bottom - bar.top;
            let gear = RECT { left: bar.right + GEAR_GAP, top: bar.top, right: bar.right + GEAR_GAP + size, bottom: bar.bottom };
            // the gap counts as over, so crossing it to reach the gear doesn't start the timeout
            let over = ok && PtInRect(&RECT { right: gear.right, ..bar }, cursor).as_bool();
            if self.hover.gear_visible(over, now_ms) && shown {
                let _ = SetWindowPos(self.gear, Some(HWND_TOPMOST), gear.left, gear.top, size, size, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                // paint now; waiting for the next pump shows the old-size gear for a tick
                let _ = windows::Win32::Graphics::Gdi::UpdateWindow(self.gear);
            } else {
                let _ = ShowWindow(self.gear, SW_HIDE);
            }
        }
    }

    /// Shows the Menu at the cursor; the chosen item arrives from the next `pump_messages`.
    /// `generate_lyrics`: `None` leaves out "generate lyrics for this track", `Some(enabled)` shows it.
    pub fn open_menu(&self, generate_lyrics: Option<bool>) {
        const SHOW_HIDE: usize = 1;
        const LOCKED: usize = 2;
        const OPEN_CONFIG: usize = 3;
        const START_WITH_WINDOWS: usize = 4;
        const QUIT: usize = 5;
        const LYRICS_FOLDER: usize = 6;
        const NEXT_CANDIDATE: usize = 7;
        const GENERATE_LYRICS: usize = 8;
        const TAP_SYNC: usize = 9;
        let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let _ = AppendMenuW(menu, MF_STRING, SHOW_HIDE, w!("Show / hide"));
            let _ = AppendMenuW(menu, MF_STRING | check(self.locked), LOCKED, w!("Locked"));
            let _ = AppendMenuW(menu, MF_STRING, NEXT_CANDIDATE, w!("Next candidate (wrong lyrics)"));
            let _ = AppendMenuW(menu, MF_STRING, TAP_SYNC, w!("Tap Sync (enter / leave)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, OPEN_CONFIG, w!("Open config file"));
            let _ = AppendMenuW(menu, MF_STRING, LYRICS_FOLDER, w!("Change lyrics folder…"));
            let _ = AppendMenuW(menu, MF_STRING | check(crate::startup::enabled()), START_WITH_WINDOWS, w!("Start with Windows"));
            if let Some(enabled) = generate_lyrics {
                let grey = if enabled { MF_ENABLED } else { MF_GRAYED };
                let _ = AppendMenuW(menu, MF_STRING | grey, GENERATE_LYRICS, w!("Generate lyrics for this track"));
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, QUIT, w!("Quit"));
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            // Without being foreground, the menu wouldn't close on a click elsewhere (TrackPopupMenu docs).
            let _ = SetForegroundWindow(self.hwnd);
            let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, self.hwnd, None).0 as usize;
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            let input = match chosen {
                SHOW_HIDE => Input::ShowHideHotkey,
                LOCKED => Input::LockUnlockHotkey,
                NEXT_CANDIDATE => Input::NextCandidateHotkey,
                TAP_SYNC => Input::TapSyncHotkey,
                OPEN_CONFIG => Input::OpenConfig,
                LYRICS_FOLDER => Input::ChangeLyricsFolder,
                START_WITH_WINDOWS => Input::StartWithWindows,
                GENERATE_LYRICS => Input::GenerateLyrics,
                QUIT => Input::Quit,
                _ => return, // dismissed
            };
            INPUTS.with_borrow_mut(|v| v.push(input));
        }
    }

    /// Shows `text` centred above the bottom of the primary work area, or hides the bar on `None`.
    pub fn show(&self, text: Option<&str>) -> Result<()> {
        match text {
            Some(t) => self.draw(t),
            None => unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                Ok(())
            },
        }
    }

    fn draw(&self, text: &str) -> Result<()> {
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd) as f32;
            self.target.SetDpi(dpi, dpi); // follows display-scaling changes while running
            let scale = dpi / 96.0;
            let mut work = RECT::default();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut work as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
            let max_w = (work.right - work.left) as f32 * 0.9 / scale - 2.0 * PAD_X;

            let wide: Vec<u16> = text.encode_utf16().collect();
            let layout = self.dwrite.CreateTextLayout(&wide, &self.format, max_w, f32::MAX)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            let (w_dip, h_dip) = (m.width.min(max_w) + 2.0 * PAD_X, m.height + 2.0 * PAD_Y);
            let size = SIZE { cx: (w_dip * scale).ceil() as i32, cy: (h_dip * scale).ceil() as i32 };

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size.cx,
                    biHeight: -size.cy, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc); // draw is retried every tick, so don't leak a DC per failure
                    return Err(e);
                }
            };
            let old = SelectObject(dc, bitmap.into());

            let result = (|| {
                self.target.BindDC(dc, &RECT { left: 0, top: 0, right: size.cx, bottom: size.cy })?;
                let bg = self.target.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: self.background_opacity }, None)?;
                let [r, g, b] = self.rgb;
                let fg = self.target.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a: 1.0 }, None)?;
                self.target.BeginDraw();
                self.target.Clear(Some(&D2D1_COLOR_F::default()));
                let rect = D2D_RECT_F { left: 0.0, top: 0.0, right: w_dip, bottom: h_dip };
                let rounded = D2D1_ROUNDED_RECT { rect, radiusX: CORNER, radiusY: CORNER };
                self.target.FillRoundedRectangle(&rounded, &bg);
                if !self.locked {
                    let edge = D2D_RECT_F { left: 1.0, top: 1.0, right: w_dip - 1.0, bottom: h_dip - 1.0 };
                    self.target.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: edge, ..rounded }, &fg, 2.0, None);
                }
                self.target.DrawTextLayout(Vector2 { x: PAD_X, y: PAD_Y }, &layout, &fg, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                self.target.EndDraw(None, None)?;

                let pos = match self.position {
                    Some(p) => POINT { x: p.x - size.cx / 2, y: p.y },
                    None => POINT {
                        x: (work.left + work.right - size.cx) / 2,
                        y: work.bottom - size.cy - (BOTTOM_GAP * scale) as i32,
                    },
                };
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
                UpdateLayeredWindow(self.hwnd, None, Some(&pos), Some(&size), Some(dc), Some(&POINT::default()), Default::default(), Some(&blend), ULW_ALPHA)
            })();

            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            result?;
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            Ok(())
        }
    }
}

impl Drop for LyricBar {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &tray_data(self.hwnd)); // else a dead icon stays until hovered
        }
    }
}

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: TRAY_ID, ..Default::default() }
}

/// Opens `path` in the app associated with its type, or Notepad when there is none (`.toml` often has none).
pub fn open_file(path: &std::path::Path) {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let file = PCWSTR(wide.as_ptr());
    unsafe {
        // ShellExecuteW returns a value > 32 on success.
        if ShellExecuteW(None, w!("open"), file, None, None, SW_SHOWNORMAL).0 as isize <= 32 {
            ShellExecuteW(None, w!("open"), w!("notepad.exe"), file, None, SW_SHOWNORMAL);
        }
    }
}

/// The Windows folder picker, starting in `start`. `None` when cancelled.
pub fn pick_folder(start: &Path) -> Option<PathBuf> {
    unsafe {
        // Fails harmlessly when this thread is already initialized.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetOptions(dialog.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        let _ = dialog.SetTitle(w!("FloatLyric: choose the lyrics folder"));
        let wide: Vec<u16> = start.as_os_str().encode_wide().chain([0]).collect();
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide.as_ptr()), None) {
            let _ = dialog.SetFolder(&item);
        }
        dialog.Show(None).ok()?; // Err when cancelled
        let path = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let chosen = PathBuf::from(path.to_string().ok()?);
        CoTaskMemFree(Some(path.0 as *const _));
        Some(chosen)
    }
}

/// A Yes/No message box; true on Yes.
pub fn ask(text: &str) -> bool {
    message(text, MB_YESNO | MB_ICONQUESTION) == IDYES
}

pub fn tell(text: &str) {
    message(text, MB_OK | MB_ICONINFORMATION);
}

fn message(text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe { MessageBoxW(None, PCWSTR(wide.as_ptr()), w!("FloatLyric"), style | MB_TOPMOST) }
}

/// Tells the user something failed: stderr, plus a message box (release builds have no console).
/// Blocks until dismissed, so call it off the main loop.
pub fn report_error(text: &str) {
    eprintln!("{text}");
    message(text, MB_OK | MB_ICONWARNING);
}

fn text_format(dwrite: &IDWriteFactory, config: &Config) -> Result<IDWriteTextFormat> {
    unsafe {
        let font: Vec<u16> = config.font.encode_utf16().chain([0]).collect();
        // Latin fonts like Segoe UI have no CJK glyphs; DirectWrite's system fallback picks a CJK font per run.
        let format = dwrite.CreateTextFormat(
            windows::core::PCWSTR(font.as_ptr()),
            None,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            config.font_size,
            w!(""),
        )?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let ellipsis = dwrite.CreateEllipsisTrimmingSign(&format)?;
        format.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &ellipsis)?;
        Ok(format)
    }
}

/// Handles pending window messages without blocking and returns what the user did;
/// the main loop calls it every tick.
pub fn pump_messages() -> Vec<Input> {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg); // WM_HOTKEY is posted to the bar, so it reaches wndproc too
        }
    }
    INPUTS.take()
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let push = |i| INPUTS.with_borrow_mut(|v| v.push(i));
    match msg {
        // Only reached while Unlocked (Locked is WS_EX_TRANSPARENT): the whole bar is a drag handle.
        WM_NCHITTEST => LRESULT(HTCAPTION as isize),
        WM_EXITSIZEMOVE => {
            let mut r = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut r) }.is_ok() {
                push(Input::Moved(Position { x: (r.left + r.right) / 2, y: r.top }));
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = WHEEL.get() + (wparam.0 >> 16) as i16 as i32;
            WHEEL.set(delta % 120);
            if delta / 120 != 0 {
                push(Input::Wheel(delta / 120));
            }
            LRESULT(0)
        }
        WM_TRAY => {
            if matches!(lparam.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
                push(Input::OpenMenu);
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            match wparam.0 as i32 {
                HOTKEY_SHOW_HIDE => push(Input::ShowHideHotkey),
                HOTKEY_LOCK_UNLOCK => push(Input::LockUnlockHotkey),
                HOTKEY_TAP_SYNC => push(Input::TapSyncHotkey),
                HOTKEY_TAP_NEXT => push(Input::TapNextHotkey),
                HOTKEY_TAP_UNDO => push(Input::TapUndoHotkey),
                HOTKEY_LYRICS_EARLIER => push(Input::OffsetHotkey(500)),
                HOTKEY_LYRICS_LATER => push(Input::OffsetHotkey(-500)),
                HOTKEY_NEXT_CANDIDATE => push(Input::NextCandidateHotkey),
                _ => {}
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// The gear: a small square that opens the Menu when clicked.
extern "system" fn gear_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP => {
            INPUTS.with_borrow_mut(|v| v.push(Input::OpenMenu));
            LRESULT(0)
        }
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let bg = CreateSolidBrush(COLORREF(0x202020));
            FillRect(dc, &r, bg);
            let font = CreateFontW(-(r.bottom * 7 / 10), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI Symbol"));
            let old = SelectObject(dc, font.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0xFFFFFF));
            let mut gear: Vec<u16> = "\u{2699}".encode_utf16().collect();
            DrawTextW(dc, &mut gear, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            SelectObject(dc, old);
            let _ = DeleteObject(font.into());
            let _ = DeleteObject(bg.into());
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        },
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// When the gear shows: while the cursor is over the bar or the gear, and for `GEAR_LINGER_MS` after.
#[derive(Default)]
struct Hover {
    last_over_ms: Option<i64>,
}

const GEAR_LINGER_MS: i64 = 1000;

impl Hover {
    fn gear_visible(&mut self, over: bool, now_ms: i64) -> bool {
        if over {
            self.last_over_ms = Some(now_ms);
        }
        self.last_over_ms.is_some_and(|t| now_ms - t < GEAR_LINGER_MS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gear_shows_on_hover_and_lingers_about_a_second() {
        let mut h = Hover::default();
        assert!(!h.gear_visible(false, 0));
        assert!(h.gear_visible(true, 100));
        assert!(h.gear_visible(false, 1000)); // left at 100, still lingering
        assert!(!h.gear_visible(false, 1100));
        assert!(h.gear_visible(true, 5000)); // back again
    }
}
