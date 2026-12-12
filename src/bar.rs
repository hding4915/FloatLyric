//! The Lyric Bar: a set-width, always-on-top, layered Win32 window. Text is drawn with
//! Direct2D + DirectWrite into a per-pixel-alpha bitmap (ADR 0001); DirectWrite's system
//! font fallback covers CJK, so no fonts are bundled. Manual QA only (spec #1, Testing Decisions).
//!
//! Locked: clicks pass through. Unlocked: drag to move, drag a side handle to set the width,
//! mouse wheel to resize the font.
//! The Menu opens from the tray icon. A gear window shows while the cursor is over the bar and
//! opens the Settings Window; the cursor is polled, so this works while Locked too.

use crate::config::{self, Config, Hotkeys, Position};
use crate::core::{BarText, Track};
use crate::i18n::{Lang, S};
use std::cell::{Cell, RefCell};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Instant;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONINFORMATION, MB_ICONWARNING, MB_ICONQUESTION, MB_OK, MB_TOPMOST, MB_YESNO, MESSAGEBOX_RESULT, MESSAGEBOX_STYLE, MessageBoxW};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_COMBINE_MODE_EXCLUDE, D2D1_DASH_STYLE_DASH, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_STROKE_STYLE_PROPERTIES, ID2D1StrokeStyle, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1CreateFactory, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_HIT_TEST_METRICS, DWRITE_LINE_METRICS, DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, PtInRect, SelectObject,
};
use windows::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, ShellExecuteW, Shell_NotifyIconW};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, ReleaseCapture, SetCapture, UnregisterHotKey};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, FindWindowW, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, HTCAPTION, SetWindowLongPtrW,
    WM_EXITSIZEMOVE, WM_HOTKEY, WM_MOUSEWHEEL, WM_NCHITTEST, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, RegisterClassW,
    SPI_GETCLIENTAREAANIMATION, SPI_GETWORKAREA, SW_HIDE, SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ShowWindow,
    SystemParametersInfoW, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, AppendMenuW, CreatePopupMenu, DestroyMenu,
    GetCursorPos, HICON, HWND_TOPMOST, IDC_HAND, IDI_APPLICATION, IsWindowVisible, LoadCursorW, LoadIconW, MA_NOACTIVATE,
    MF_CHECKED, MF_ENABLED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, PostMessageW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetForegroundWindow, SetWindowPos, TranslateMessage, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_NULL, WM_RBUTTONUP, HTLEFT, HTRIGHT, WM_CAPTURECHANGED, WM_MOUSEMOVE, WM_NCLBUTTONDOWN,
};
use windows::core::{Interface, PCWSTR, Result, w};
use windows_numerics::Vector2;

// Style A, docs/design/lyric-bar-mockup.html. All sizes in DIPs.
const PAD_X: f32 = 18.0;
const PAD_Y: f32 = 9.0;
const CORNER: f32 = 14.0;
const BOTTOM_GAP: f32 = 48.0; // above the taskbar
/// Room around the box in the bar's window for the shadow, the Unlocked side handles (sides) and chip (top).
const MARGIN_SIDE: f32 = 14.0;
const MARGIN_TOP: f32 = 30.0;
const MARGIN_BOTTOM: f32 = 18.0;
const BOX_RGB: [f32; 3] = [18.0 / 255.0, 18.0 / 255.0, 22.0 / 255.0];
const GEAR_SIZE: f32 = 30.0;
const GEAR_GAP: f32 = 8.0; // between the box and the gear
const SHADOW_STEPS: u32 = 7; // stacked rings standing in for a blurred shadow
const INFO_GAP: f32 = 5.0; // between the lyric and Track Info
const NOTE_GAP: f32 = 6.0; // between ♪ and the Track Info text
const FADE: f32 = 14.0; // a scrolling Track Info fades out over this much at each edge
const GRIP: f32 = 10.0; // how far either side of the box's left/right edge drags the width

pub struct LyricBar {
    hwnd: HWND,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    format: IDWriteTextFormat,
    info_format: IDWriteTextFormat,
    chip_format: IDWriteTextFormat,
    gear_format: IDWriteTextFormat,
    dashed: ID2D1StrokeStyle,
    target: ID2D1DCRenderTarget,
    rgb: [f32; 3],
    background_opacity: f32,
    /// The box's width in DIPs.
    width: f32,
    max_lines: u32,
    position: Option<Position>,
    locked: bool,
    gear: HWND,
    hover: Hover,
    /// Where the gear was last drawn (x, y, size); `None` forces a redraw.
    gear_drawn: Option<(i32, i32, i32)>,
    /// The Track Info the marquee is scrolling, and when it started.
    marquee: RefCell<(String, Instant)>,
    /// The last draw left a marquee scrolling, so the bar needs redrawing every frame.
    scrolling: Cell<bool>,
    lang: Lang,
}

/// The bar's window around its box: the box centred, with margins, and wide enough for the chip
/// (`chip_w`, 0 while Locked) that can outgrow a short lyric.
#[derive(Debug, PartialEq)]
struct Frame {
    width: f32,
    height: f32,
    box_left: f32,
}

fn frame(box_w: f32, box_h: f32, chip_w: f32, top: f32) -> Frame {
    let width = box_w.max(chip_w) + 2.0 * MARGIN_SIDE;
    Frame { width, height: top + box_h + MARGIN_BOTTOM, box_left: (width - box_w) / 2.0 }
}

/// The top margin in pixels. A saved Position is the box's top centre, so the window sits this far above it.
fn top_margin_px(dpi: u32) -> i32 {
    (MARGIN_TOP * dpi as f32 / 96.0).round() as i32
}

/// What the user did to the Lyric Bar, the Menu or the Settings Window, collected by `pump_messages`.
#[derive(Debug, Clone, PartialEq)]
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
    /// A side handle is being dragged: the new width in DIPs (not yet clamped); `done` on release.
    Resize { width: f32, done: bool },
    /// Mouse-wheel notches over the Unlocked bar; positive is away from the user.
    Wheel(i32),
    /// The tray icon or the gear was clicked; call `open_menu`.
    OpenMenu,
    // Menu items. Show/hide and lock/unlock reuse the hotkey inputs above.
    OpenConfig,
    ChangeLyricsFolder,
    StartWithWindows,
    GenerateLyrics,
    EditLyrics,
    SearchLyrics,
    /// The gear or the Menu's "Settings…".
    OpenSettings,
    Quit,
    // From the Settings Window.
    /// A changed setting: save it and apply it.
    Config(Box<Config>),
    /// Rebind the hotkey at this index (`Hotkeys::all` order); "" turns it off.
    SetHotkey(usize, String),
    ResetHotkeys,
    /// A hotkey box is recording: FloatLyric's own hotkeys must let the keys through.
    RecordingHotkey(bool),
    /// Write this text as the track's Local Lyrics and show them.
    SaveLyrics(Track, String),
    /// Move Spotify's playback position to this many ms.
    Seek(i64),
    /// Check GitHub Releases now.
    CheckUpdates,
    /// Download & install the available update (or trigger Winget upgrade).
    InstallUpdate,
    /// Restart FloatLyric into the newly installed executable.
    RestartApp,
    /// Open an external URL in the default browser.
    OpenUrl(String),
}

/// For the Settings Window, which shares the main loop's input queue.
pub fn push_input(input: Input) {
    INPUTS.with_borrow_mut(|v| v.push(input));
}

// Hotkey ids: index in `Hotkeys::all` + 1.
const HOTKEY_SHOW_HIDE: i32 = 1;
const HOTKEY_LOCK_UNLOCK: i32 = 2;
const HOTKEY_LYRICS_EARLIER: i32 = 3;
const HOTKEY_LYRICS_LATER: i32 = 4;
const HOTKEY_NEXT_CANDIDATE: i32 = 5;
const HOTKEY_TAP_SYNC: i32 = 6;
const HOTKEY_TAP_NEXT: i32 = 7;
const HOTKEY_TAP_UNDO: i32 = 8;
const WM_TRAY: u32 = WM_APP + 1;
const WM_WAKE: u32 = WM_APP + 2;
const TRAY_ID: u32 = 1;
const BAR_CLASS: PCWSTR = w!("FloatLyricBar");

/// Asks an already-running FloatLyric instance to open its Settings Window.
pub fn wake_existing_instance() {
    unsafe {
        if let Ok(hwnd) = FindWindowW(BAR_CLASS, None)
            && !hwnd.is_invalid()
        {
            // Grant foreground rights to the running instance so SetForegroundWindow succeeds.
            let mut pid = 0u32;
            let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 {
                let _ = AllowSetForegroundWindow(pid);
            }
            let _ = PostMessageW(Some(hwnd), WM_WAKE, WPARAM(0), LPARAM(0));
        }
    }
}

thread_local! {
    static INPUTS: RefCell<Vec<Input>> = const { RefCell::new(Vec::new()) };
    /// Wheel delta not yet worth a notch (precision touchpads send small steps).
    static WHEEL: Cell<i32> = const { Cell::new(0) };
    /// The box's screen rect as last drawn: the gear hangs off its right edge, the width grips sit on its sides.
    static BOX: Cell<RECT> = const { Cell::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }) };
    /// A side handle is being dragged.
    static RESIZING: Cell<bool> = const { Cell::new(false) };
}

impl LyricBar {
    /// Starts Locked, styled by `config` (fields `Config::parse` validated).
    pub fn new(config: &Config) -> Result<Self> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(None)?;
            let class = BAR_CLASS;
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
                lpfnWndProc: Some(gear_proc),
                hInstance: instance.into(),
                lpszClassName: gear_class,
                hCursor: LoadCursorW(None, IDC_HAND)?,
                ..Default::default()
            });
            // Layered like the bar: per-pixel alpha, so only the round button takes clicks.
            let gear = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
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
            // shortcut: no re-add after Explorer restarts (TaskbarCreated); add if missed.
            let mut tray = tray_data(hwnd);
            tray.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            tray.uCallbackMessage = WM_TRAY;
            tray.hIcon = app_icon(instance.into())?;
            for (d, c) in tray.szTip.iter_mut().zip("FloatLyric".encode_utf16()) {
                *d = c;
            }
            if !Shell_NotifyIconW(NIM_ADD, &tray).as_bool() {
                eprintln!("Tray icon not added; the gear still opens the Menu");
            }

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let format = text_format(&dwrite, config)?;
            let info_format = info_format(&dwrite, config)?;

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
            let chip_format = dwrite.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 11.0, w!(""))?;
            let gear_format = dwrite.CreateTextFormat(w!("Segoe UI Symbol"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 16.0, w!(""))?;
            gear_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            gear_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let dashed = d2d.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { dashStyle: D2D1_DASH_STYLE_DASH, ..Default::default() }, None)?;
            Ok(Self {
                hwnd,
                d2d,
                format,
                info_format,
                chip_format,
                gear_format,
                dashed,
                dwrite,
                target,
                rgb: config.rgb().unwrap_or([1.0; 3]),
                background_opacity: config.background_opacity,
                width: config.width,
                max_lines: config.max_lines,
                position: config.position,
                locked: true,
                gear,
                hover: Hover::default(),
                gear_drawn: None,
                marquee: RefCell::new((String::new(), Instant::now())),
                scrolling: Cell::new(false),
                lang: Lang::resolve(config.language),
            })
        }
    }

    /// Takes font, colour, opacity and position from `config`; the next `show` draws with them.
    pub fn apply(&mut self, config: &Config) -> Result<()> {
        self.format = text_format(&self.dwrite, config)?;
        self.info_format = info_format(&self.dwrite, config)?;
        self.rgb = config.rgb().unwrap_or([1.0; 3]);
        self.background_opacity = config.background_opacity;
        self.width = config.width;
        self.max_lines = config.max_lines;
        self.gear_drawn = None; // the gear shares the box's opacity
        self.position = config.position;
        self.lang = Lang::resolve(config.language);
        Ok(())
    }

    /// (Re)binds the global hotkeys; "" leaves one off. Returns the indexes (`Hotkeys::all` order)
    /// of combinations that couldn't be registered, usually because another app holds them.
    pub fn register_hotkeys(&self, hotkeys: &Hotkeys) -> Vec<usize> {
        self.unregister_hotkeys();
        let mut failed = Vec::new();
        for (i, combo) in hotkeys.all().into_iter().enumerate().filter(|(_, c)| !c.is_empty()) {
            let registered = config::parse_hotkey(combo).map_err(|e| e.to_string()).and_then(|(mods, vk)| unsafe {
                RegisterHotKey(Some(self.hwnd), i as i32 + 1, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, vk).map_err(|e| e.to_string())
            });
            if let Err(e) = registered {
                eprintln!("Hotkey {combo} not registered: {e}");
                failed.push(i);
            }
        }
        failed
    }

    /// Frees every global hotkey, e.g. while the Settings Window records a new one.
    pub fn unregister_hotkeys(&self) {
        for id in 1..=8 {
            unsafe {
                let _ = UnregisterHotKey(Some(self.hwnd), id);
            }
        }
    }

    /// The box's width in DIPs while a side handle is dragged; the next `show` draws it.
    pub fn set_width(&mut self, width: f32) {
        self.width = width;
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    /// Locked: clicks pass through. Unlocked: the bar takes the mouse (drag, wheel) and gets a dashed
    /// edge, side handles and a chip; the next `show` draws them.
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
            let mut cursor = POINT::default();
            let ok = shown && GetCursorPos(&mut cursor).is_ok();
            let scale = GetDpiForWindow(self.hwnd) as f32 / 96.0;
            let bar = BOX.get();
            let size = (GEAR_SIZE * scale).round() as i32;
            let left = bar.right + (GEAR_GAP * scale).round() as i32;
            let top = (bar.top + bar.bottom - size) / 2;
            // the gap counts as over, so crossing it to reach the gear doesn't start the timeout
            let over_rect = RECT { left: bar.left, top: bar.top.min(top), right: left + size, bottom: bar.bottom.max(top + size) };
            let over = ok && PtInRect(&over_rect, cursor).as_bool();
            let at = (left, top, size);
            let visible = self.hover.gear_visible(over, now_ms) && shown;
            // redraw only when moved, resized or restyled; a layered redraw every tick is wasted work
            if visible && self.gear_drawn != Some(at) {
                self.gear_drawn = self.draw_gear(POINT { x: left, y: top }, size).is_ok().then_some(at);
            }
            if visible && self.gear_drawn.is_some() {
                let _ = SetWindowPos(self.gear, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            } else {
                let _ = ShowWindow(self.gear, SW_HIDE);
            }
        }
    }

    /// The gear: a round translucent button in the box's style.
    fn draw_gear(&self, pos: POINT, size: i32) -> Result<()> {
        unsafe {
            present(&self.target, self.gear, pos, SIZE { cx: size, cy: size }, |t| {
                let r = GEAR_SIZE / 2.0;
                let [br, bg, bb] = BOX_RGB;
                // a layered window only takes clicks where alpha > 0, so keep the whole button clickable at low opacity
                let fill = t.CreateSolidColorBrush(&D2D1_COLOR_F { r: br, g: bg, b: bb, a: self.background_opacity.max(0.3) }, None)?;
                let edge = t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.12 }, None)?;
                let glyph = t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.85 }, None)?;
                let centre = Vector2 { x: r, y: r };
                t.FillEllipse(&D2D1_ELLIPSE { point: centre, radiusX: r, radiusY: r }, &fill);
                t.DrawEllipse(&D2D1_ELLIPSE { point: centre, radiusX: r - 0.5, radiusY: r - 0.5 }, &edge, 1.0, None);
                let gear: Vec<u16> = "\u{2699}".encode_utf16().collect();
                let rect = D2D_RECT_F { left: 0.0, top: 0.0, right: GEAR_SIZE, bottom: GEAR_SIZE };
                t.DrawText(&gear, &self.gear_format, &rect, &glyph, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                Ok(())
            })
        }
    }

    /// Shows the Menu at the cursor; the chosen item arrives from the next `pump_messages`.
    /// `generate_lyrics`: `None` leaves out "generate lyrics for this track", `Some(enabled)` shows it.
    /// `has_track`: whether the items for the current track ("edit lyrics file", "search lyrics on
    /// the web") are enabled.
    pub fn open_menu(&self, generate_lyrics: Option<bool>, has_track: bool, update_version: Option<&str>) {
        const SHOW_HIDE: usize = 1;
        const LOCKED: usize = 2;
        const OPEN_CONFIG: usize = 3;
        const START_WITH_WINDOWS: usize = 4;
        const QUIT: usize = 5;
        const LYRICS_FOLDER: usize = 6;
        const NEXT_CANDIDATE: usize = 7;
        const GENERATE_LYRICS: usize = 8;
        const TAP_SYNC: usize = 9;
        const EDIT_LYRICS: usize = 10;
        const SEARCH_LYRICS: usize = 11;
        const SETTINGS: usize = 12;
        const UPDATE: usize = 13;
        let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
        let enable = |on: bool| if on { MF_ENABLED } else { MF_GRAYED };
        let t = |s: S| -> Vec<u16> { self.lang.t(s).encode_utf16().chain([0]).collect() };
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let item = |flags, id, s: S| {
                let text = t(s);
                let _ = AppendMenuW(menu, flags, id, PCWSTR(text.as_ptr()));
            };
            item(MF_STRING, SHOW_HIDE, S::MenuShowHide);
            item(MF_STRING | check(self.locked), LOCKED, S::MenuLocked);
            item(MF_STRING, NEXT_CANDIDATE, S::MenuNextCandidate);
            item(MF_STRING, TAP_SYNC, S::MenuTapSync);
            item(MF_STRING | enable(has_track), EDIT_LYRICS, S::MenuEditLyrics);
            item(MF_STRING | enable(has_track), SEARCH_LYRICS, S::MenuSearchLyrics);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            item(MF_STRING, OPEN_CONFIG, S::MenuOpenConfig);
            item(MF_STRING, LYRICS_FOLDER, S::MenuLyricsFolder);
            item(MF_STRING | check(crate::startup::enabled()), START_WITH_WINDOWS, S::MenuStartWithWindows);
            if let Some(enabled) = generate_lyrics {
                item(MF_STRING | enable(enabled), GENERATE_LYRICS, S::MenuGenerate);
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            if let Some(ver) = update_version {
                let text: Vec<u16> = self.lang.f(S::MenuUpdateAvailable, &[&ver]).encode_utf16().chain([0]).collect();
                let _ = AppendMenuW(menu, MF_STRING, UPDATE, PCWSTR(text.as_ptr()));
            }
            item(MF_STRING, SETTINGS, S::MenuSettings);
            item(MF_STRING, QUIT, S::MenuQuit);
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
                EDIT_LYRICS => Input::EditLyrics,
                SEARCH_LYRICS => Input::SearchLyrics,
                SETTINGS => Input::OpenSettings,
                UPDATE => Input::InstallUpdate,
                QUIT => Input::Quit,
                _ => return, // dismissed
            };
            INPUTS.with_borrow_mut(|v| v.push(input));
        }
    }

    /// Shows `text` centred above the bottom of the primary work area, or hides the bar on `None`.
    pub fn show(&self, text: Option<&BarText>) -> Result<()> {
        match text {
            Some(t) => self.draw(t),
            None => unsafe {
                self.scrolling.set(false);
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                Ok(())
            },
        }
    }

    /// Track Info is scrolling: call `show` every frame (~30 fps) instead of only on change.
    pub fn scrolling(&self) -> bool {
        self.scrolling.get()
    }

    fn draw(&self, text: &BarText) -> Result<()> {
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd) as f32;
            self.target.SetDpi(dpi, dpi); // follows display-scaling changes while running
            let scale = dpi / 96.0;
            let mut work = RECT::default();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut work as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
            let w_dip = self.width.min((work.right - work.left) as f32 * 0.9 / scale);
            let content_w = w_dip - 2.0 * PAD_X;
            let lyric = match &text.lyric {
                Some(l) => Some(lyric_layout(&self.dwrite, &self.format, l, content_w, self.max_lines)?),
                None => None, // no lyric line: only Track Info
            };
            let text_h = lyric.as_ref().map_or(0.0, |(_, h)| h + INFO_GAP);

            // Track Info: ♪, then the text; centred when it fits, else a marquee (or "…" with animations off).
            let note = self.dwrite.CreateTextLayout(&"\u{266A}".encode_utf16().collect::<Vec<_>>(), &self.info_format, f32::MAX, f32::MAX)?;
            let info_wide: Vec<u16> = text.info.encode_utf16().collect();
            let info = self.dwrite.CreateTextLayout(&info_wide, &self.info_format, f32::MAX, f32::MAX)?;
            let (mut nm, mut im) = (DWRITE_TEXT_METRICS::default(), DWRITE_TEXT_METRICS::default());
            note.GetMetrics(&mut nm)?;
            info.GetMetrics(&mut im)?;
            let room = content_w - nm.width - NOTE_GAP;
            let fits = im.width <= room;
            let mut animations = windows::core::BOOL(1);
            let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut animations as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            let scroll = !fits && animations.as_bool();
            self.scrolling.set(scroll);
            let elapsed_ms = {
                let mut m = self.marquee.borrow_mut();
                if m.0 != text.info {
                    *m = (text.info.clone(), Instant::now()); // a new track starts from the beginning
                }
                m.1.elapsed().as_millis() as i64
            };
            let info_h = im.height.max(nm.height);
            let h_dip = text_h + info_h + 2.0 * PAD_Y;

            let chip: Vec<u16> = self.lang.t(S::Chip).encode_utf16().collect();
            let chip_layout = self.dwrite.CreateTextLayout(&chip, &self.chip_format, f32::MAX, f32::MAX)?;
            let mut cm = DWRITE_TEXT_METRICS::default();
            chip_layout.GetMetrics(&mut cm)?;
            let (chip_w, chip_h) = (cm.width + 16.0, cm.height + 4.0);

            let top_px = top_margin_px(dpi as u32);
            let top = top_px as f32 / scale;
            let f = frame(w_dip, h_dip, if self.locked { 0.0 } else { chip_w }, top);
            let size = SIZE { cx: (f.width * scale).ceil() as i32, cy: (f.height * scale).ceil() as i32 };
            let pos = match self.position {
                Some(p) => POINT { x: p.x - size.cx / 2, y: p.y - top_px },
                None => POINT {
                    x: (work.left + work.right - size.cx) / 2,
                    y: work.bottom - ((h_dip + BOTTOM_GAP) * scale).ceil() as i32 - top_px,
                },
            };
            let (bx, by) = (pos.x + (f.box_left * scale).round() as i32, pos.y + top_px);
            BOX.set(RECT { left: bx, top: by, right: bx + (w_dip * scale).round() as i32, bottom: by + (h_dip * scale).round() as i32 });

            present(&self.target, self.hwnd, pos, size, |t| {
                let [br, bg, bb] = BOX_RGB;
                let fill = t.CreateSolidColorBrush(&D2D1_COLOR_F { r: br, g: bg, b: bb, a: self.background_opacity }, None)?;
                let inner = t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.10 }, None)?;
                let shadow = t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.28 / SHADOW_STEPS as f32 }, None)?;
                let [r, g, b] = self.rgb;
                let fg = t.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a: 1.0 }, None)?;
                let rect = D2D_RECT_F { left: f.box_left, top, right: f.box_left + w_dip, bottom: top + h_dip };
                let rounded = D2D1_ROUNDED_RECT { rect, radiusX: CORNER, radiusY: CORNER };

                // Soft shadow (0 6px 20px in the design): stacked rings, kept out from under the
                // translucent box so it doesn't darken it past `background_opacity`.
                let box_geometry = self.d2d.CreateRoundedRectangleGeometry(&rounded)?;
                for i in 1..=SHADOW_STEPS {
                    let grow = i as f32 * 1.5;
                    let ring = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: rect.left - grow, top: rect.top + 6.0 - grow, right: rect.right + grow, bottom: rect.bottom + 6.0 + grow },
                        radiusX: CORNER + grow,
                        radiusY: CORNER + grow,
                    };
                    let outside = self.d2d.CreatePathGeometry()?;
                    let sink = outside.Open()?;
                    self.d2d.CreateRoundedRectangleGeometry(&ring)?.CombineWithGeometry(&box_geometry, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink)?;
                    sink.Close()?;
                    t.FillGeometry(&outside, &shadow, None);
                }
                t.FillRoundedRectangle(&rounded, &fill);
                let edge = D2D_RECT_F { left: rect.left + 0.5, top: rect.top + 0.5, right: rect.right - 0.5, bottom: rect.bottom - 0.5 };
                t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: edge, ..rounded }, &inner, 1.0, None);

                if !self.locked {
                    let white = t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.75 }, None)?;
                    let o = 3.0; // the dashed edge sits just outside the box
                    let dash = D2D_RECT_F { left: rect.left - o, top: rect.top - o, right: rect.right + o, bottom: rect.bottom + o };
                    t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: dash, radiusX: CORNER + o, radiusY: CORNER + o }, &white, 1.5, &self.dashed);
                    // the grips that drag the width (`GRIP`, wndproc) cover these
                    let hh = 28.0f32.min(h_dip);
                    let ht = top + (h_dip - hh) / 2.0;
                    for hl in [rect.left - 7.0, rect.right + 1.0] {
                        let handle = D2D_RECT_F { left: hl, top: ht, right: hl + 6.0, bottom: ht + hh };
                        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: handle, radiusX: 3.0, radiusY: 3.0 }, &white);
                    }
                    let chip_bg = t.CreateSolidColorBrush(&D2D1_COLOR_F { r: br, g: bg, b: bb, a: 0.75 }, None)?;
                    let chip_text = t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)?;
                    let cl = (f.width - chip_w) / 2.0;
                    let ct = top - 26.0;
                    let chip_rect = D2D_RECT_F { left: cl, top: ct, right: cl + chip_w, bottom: ct + chip_h };
                    t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: chip_rect, radiusX: 10.0, radiusY: 10.0 }, &chip_bg);
                    t.DrawTextLayout(Vector2 { x: cl + 8.0, y: ct + 2.0 }, &chip_layout, &chip_text, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
                // A soft shadow under the text (copies drawn a little down, faint) keeps it readable over
                // whatever shows through the translucent box without blurring small glyphs like an outline.
                let shadowed = |at: Vector2, layout: &IDWriteTextLayout, brush: &ID2D1Brush, shadow: &ID2D1Brush, offsets: &[(f32, f32)], options| {
                    for (dx, dy) in offsets {
                        t.DrawTextLayout(Vector2 { x: at.x + dx, y: at.y + dy }, layout, shadow, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    }
                    t.DrawTextLayout(at, layout, brush, options);
                };
                let shadow = D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.3 };
                if let Some((layout, _)) = &lyric {
                    let shadow_brush = t.CreateSolidColorBrush(&shadow, None)?;
                    let soft = [(-0.5, 0.5), (0.5, 0.5), (0.0, 1.0), (0.0, 1.5)];
                    let at = Vector2 { x: rect.left + PAD_X, y: top + PAD_Y };
                    match text.sung {
                        None => shadowed(at, layout, &fg.cast()?, &shadow_brush.cast()?, &soft, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT),
                        // Word Timing: the whole line dimmed, then the sung part over it in full colour.
                        Some(sung) => {
                            let unsung = t.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a: 0.5 }, None)?;
                            shadowed(at, layout, &unsung.cast()?, &shadow_brush.cast()?, &soft, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                            for clip in sung_clips(layout, sung, at)? {
                                t.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
                                t.DrawTextLayout(at, layout, &fg, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                                t.PopAxisAlignedClip();
                            }
                        }
                    }
                }

                // Track Info is small: nearly opaque text and one crisp 1-DIP shadow, not a dimmed colour.
                let dim = D2D1_COLOR_F { r, g, b, a: 0.85 };
                let info_shadow = D2D1_COLOR_F { a: 0.85, ..shadow };
                let dim_brush: ID2D1Brush = t.CreateSolidColorBrush(&dim, None)?.cast()?;
                let shadow_brush: ID2D1Brush = t.CreateSolidColorBrush(&info_shadow, None)?.cast()?;
                let info_text = |at: Vector2, layout: &IDWriteTextLayout, brush: &ID2D1Brush, shadow: &ID2D1Brush| shadowed(at, layout, brush, shadow, &[(0.0, 1.0)], D2D1_DRAW_TEXT_OPTIONS_NONE);
                let iy = top + PAD_Y + text_h;
                let left = rect.left + PAD_X;
                if fits {
                    let nx = left + (content_w - (nm.width + NOTE_GAP + im.width)) / 2.0;
                    info_text(Vector2 { x: nx, y: iy }, &note, &dim_brush, &shadow_brush);
                    info_text(Vector2 { x: nx + nm.width + NOTE_GAP, y: iy }, &info, &dim_brush, &shadow_brush);
                    return Ok(());
                }
                info_text(Vector2 { x: left, y: iy }, &note, &dim_brush, &shadow_brush);
                let (ml, mr) = (left + nm.width + NOTE_GAP, rect.right - PAD_X);
                if !scroll {
                    let cut = self.dwrite.CreateTextLayout(&info_wide, &self.info_format, room, f32::MAX)?; // trimmed with "…"
                    info_text(Vector2 { x: ml, y: iy }, &cut, &dim_brush, &shadow_brush);
                    return Ok(());
                }
                // Faded edges: the text (and its outline) is painted with brushes transparent at both ends of the marquee.
                let f = FADE / (mr - ml);
                let fade = |c: D2D1_COLOR_F| -> Result<ID2D1Brush> {
                    let clear = D2D1_COLOR_F { a: 0.0, ..c };
                    let stops = t.CreateGradientStopCollection(
                        &[
                            D2D1_GRADIENT_STOP { position: 0.0, color: clear },
                            D2D1_GRADIENT_STOP { position: f, color: c },
                            D2D1_GRADIENT_STOP { position: 1.0 - f, color: c },
                            D2D1_GRADIENT_STOP { position: 1.0, color: clear },
                        ],
                        D2D1_GAMMA_2_2,
                        D2D1_EXTEND_MODE_CLAMP,
                    )?;
                    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { x: ml, y: 0.0 }, endPoint: Vector2 { x: mr, y: 0.0 } };
                    t.CreateLinearGradientBrush(&props, None, &stops)?.cast()
                };
                let overflow = im.width + 2.0 * FADE - room; // the text starts and ends a fade's width inside the edges
                t.PushAxisAlignedClip(&D2D_RECT_F { left: ml, top: iy, right: mr, bottom: iy + info_h }, D2D1_ANTIALIAS_MODE_ALIASED);
                info_text(Vector2 { x: ml + FADE - marquee_offset(overflow, elapsed_ms), y: iy }, &info, &fade(dim)?, &fade(info_shadow)?);
                t.PopAxisAlignedClip();
                Ok(())
            })?;
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            Ok(())
        }
    }
}


/// Draws `paint` into a `size` per-pixel-alpha bitmap and puts it on the layered window `hwnd` at `pos`.
fn present(target: &ID2D1DCRenderTarget, hwnd: HWND, pos: POINT, size: SIZE, paint: impl FnOnce(&ID2D1DCRenderTarget) -> Result<()>) -> Result<()> {
    unsafe {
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
            target.BindDC(dc, &RECT { left: 0, top: 0, right: size.cx, bottom: size.cy })?;
            target.BeginDraw();
            target.Clear(Some(&D2D1_COLOR_F::default()));
            let painted = paint(target);
            target.EndDraw(None, None)?; // always end, even when `paint` failed
            painted?;
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
            UpdateLayeredWindow(hwnd, None, Some(&pos), Some(&size), Some(dc), Some(&POINT::default()), Default::default(), Some(&blend), ULW_ALPHA)
        })();

        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        result
    }
}

impl Drop for LyricBar {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &tray_data(self.hwnd)); // else a dead icon stays until hovered
        }
    }
}

/// Loads the embedded app icon (resource ID 1 from `build.rs`), falling back to the stock icon.
pub(crate) fn app_icon(instance: HINSTANCE) -> Result<HICON> {
    unsafe { LoadIconW(Some(instance), PCWSTR(std::ptr::without_provenance(1))).or_else(|_| LoadIconW(None, IDI_APPLICATION)) }
}

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: TRAY_ID, ..Default::default() }
}

/// Opens `path` (or a URL) in the app associated with its type, or Notepad when there is none (`.toml` often has none).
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
    pick_path(None, Some(start), true, Some(w!("FloatLyric: choose the lyrics folder")))
}

/// The Windows file picker for a program, starting at `start`. `None` when cancelled.
pub fn pick_file(owner: HWND, start: Option<&Path>) -> Option<PathBuf> {
    pick_path(Some(owner), start.and_then(Path::parent), false, None)
}

fn pick_path(owner: Option<HWND>, folder: Option<&Path>, folders_only: bool, title: Option<PCWSTR>) -> Option<PathBuf> {
    unsafe {
        // Fails harmlessly when this thread is already initialized.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let mut opts = dialog.GetOptions().ok()? | FOS_FORCEFILESYSTEM;
        if folders_only {
            opts |= FOS_PICKFOLDERS;
        }
        dialog.SetOptions(opts).ok()?;
        if let Some(title) = title {
            let _ = dialog.SetTitle(title);
        }
        if let Some(folder) = folder {
            let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide.as_ptr()), None) {
                let _ = dialog.SetFolder(&item);
            }
        }
        dialog.Show(owner).ok()?; // Err when cancelled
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

const MARQUEE_PAUSE_MS: i64 = 2000;
const MARQUEE_SPEED: f32 = 30.0; // DIPs a second

/// How far a marquee `overflow` DIPs too wide has scrolled `elapsed_ms` after it started:
/// still for `MARQUEE_PAUSE_MS`, scrolls to the end, still again, then restarts.
fn marquee_offset(overflow: f32, elapsed_ms: i64) -> f32 {
    let scroll_ms = (overflow / MARQUEE_SPEED * 1000.0) as i64;
    let t = elapsed_ms % (2 * MARQUEE_PAUSE_MS + scroll_ms);
    ((t - MARQUEE_PAUSE_MS).clamp(0, scroll_ms) as f32 * MARQUEE_SPEED / 1000.0).min(overflow)
}

/// Track Info: the lyric's font, smaller and regular weight, one line, cut with "…" when given a width.
fn info_format(dwrite: &IDWriteFactory, config: &Config) -> Result<IDWriteTextFormat> {
    unsafe {
        let font: Vec<u16> = config.font.encode_utf16().chain([0]).collect();
        let size = (config.font_size * 0.55).max(config::MIN_FONT_SIZE); // the design: 12px info under a 22px lyric
        let format = dwrite.CreateTextFormat(PCWSTR(font.as_ptr()), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let ellipsis = dwrite.CreateEllipsisTrimmingSign(&format)?;
        format.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &ellipsis)?;
        Ok(format)
    }
}

/// `text` wrapped to `width` DIPs, at most `max_lines` lines (the last one cut with "…"), and its height.
fn lyric_layout(dwrite: &IDWriteFactory, format: &IDWriteTextFormat, text: &str, width: f32, max_lines: u32) -> Result<(IDWriteTextLayout, f32)> {
    unsafe {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let layout = dwrite.CreateTextLayout(&wide, format, width, f32::MAX)?;
        let mut count = 0;
        let _ = layout.GetLineMetrics(None, &mut count); // fails with "buffer too small", giving the count
        let mut lines = vec![DWRITE_LINE_METRICS::default(); count as usize];
        layout.GetLineMetrics(Some(&mut lines), &mut count)?;
        let height = lines.iter().take(max_lines as usize).map(|l| l.height).sum();
        layout.SetMaxHeight(height)?; // past it, the trimming set in `text_format` ends the last line with "…"
        Ok((layout, height))
    }
}

/// Where the sung part of a lyric layout drawn at `at` is, `sung` UTF-16 units in: every row above
/// the one being sung, and that row up to the fill point, part way through its character.
fn sung_clips(layout: &IDWriteTextLayout, sung: f32, at: Vector2) -> Result<Vec<D2D_RECT_F>> {
    let wide = f32::MAX / 4.0; // rows are centred, so clip by height and fill point only
    let unit = sung.floor() as u32;
    let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
    unsafe { layout.HitTestTextPosition(unit, false, &mut x, &mut y, &mut m)? };
    if m.length == 0 {
        return Ok(vec![D2D_RECT_F { left: -wide, top: -wide, right: wide, bottom: wide }]); // past the end: all of it
    }
    let fill = at.x + m.left + (sung - unit as f32) * m.width;
    Ok(vec![
        D2D_RECT_F { left: -wide, top: -wide, right: wide, bottom: at.y + m.top },
        D2D_RECT_F { left: -wide, top: at.y + m.top, right: fill, bottom: at.y + m.top + m.height },
    ])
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
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
        format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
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
            if crate::settings::handle_edit_key(&mut msg) {
                continue;
            }
            let _ = TranslateMessage(&msg); // WM_CHAR (and IME input) for the Settings Window's edit boxes
            DispatchMessageW(&msg); // WM_HOTKEY is posted to the bar, so it reaches wndproc too
        }
    }
    INPUTS.take()
}

/// Sleeps until `timeout` passes or a message arrives, so typing and dragging in the Settings
/// Window don't wait for the next tick.
pub fn wait(timeout: std::time::Duration) {
    use windows::Win32::UI::WindowsAndMessaging::{MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT};
    unsafe {
        MsgWaitForMultipleObjectsEx(None, timeout.as_millis() as u32, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let push = |i| INPUTS.with_borrow_mut(|v| v.push(i));
    match msg {
        // Only reached while Unlocked (Locked is WS_EX_TRANSPARENT): the box's sides drag the width
        // (HTLEFT/HTRIGHT also give the ↔ cursor), the rest of the bar moves it.
        WM_NCHITTEST => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as i32, (lparam.0 >> 16) as i16 as i32);
            let b = BOX.get();
            let grip = (GRIP * unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0).round() as i32;
            let side = |edge: i32| (b.top..b.bottom).contains(&y) && (x - edge).abs() <= grip; // not the chip row or shadow
            LRESULT(if side(b.left) { HTLEFT } else if side(b.right) { HTRIGHT } else { HTCAPTION } as isize)
        }
        // Not DefWindowProc's sizing loop: it would stretch the layered bitmap and resize the height too.
        WM_NCLBUTTONDOWN if matches!(wparam.0 as u32, HTLEFT | HTRIGHT) => {
            RESIZING.set(true);
            unsafe { SetCapture(hwnd) };
            LRESULT(0)
        }
        WM_MOUSEMOVE if RESIZING.get() => {
            push(Input::Resize { width: dragged_width(hwnd), done: false });
            LRESULT(0)
        }
        WM_LBUTTONUP if RESIZING.get() => {
            let _ = unsafe { ReleaseCapture() }; // WM_CAPTURECHANGED finishes the drag
            LRESULT(0)
        }
        WM_CAPTURECHANGED if RESIZING.replace(false) => {
            push(Input::Resize { width: dragged_width(hwnd), done: true });
            LRESULT(0)
        }
        WM_EXITSIZEMOVE => {
            let mut r = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut r) }.is_ok() {
                let dpi = unsafe { GetDpiForWindow(hwnd) };
                push(Input::Moved(Position { x: (r.left + r.right) / 2, y: r.top + top_margin_px(dpi) }));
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
        WM_WAKE => {
            push(Input::OpenSettings);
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

/// The box's width, kept centred, with its side under the cursor.
fn dragged_width(hwnd: HWND) -> f32 {
    let mut cursor = POINT::default();
    let _ = unsafe { GetCursorPos(&mut cursor) };
    let b = BOX.get();
    let scale = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
    (2 * (cursor.x - (b.left + b.right) / 2)).abs() as f32 / scale
}

/// The gear: opens the Settings Window when clicked. `LyricBar::draw_gear` paints it.
extern "system" fn gear_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP => {
            INPUTS.with_borrow_mut(|v| v.push(Input::OpenSettings));
            LRESULT(0)
        }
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

    #[test]
    fn long_lines_wrap_to_at_most_max_lines() {
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.unwrap();
        let format = text_format(&dwrite, &Config::default()).unwrap();
        let lines = |text: &str, max_lines| {
            let (layout, height) = lyric_layout(&dwrite, &format, text, 300.0, max_lines).unwrap();
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe { layout.GetMetrics(&mut m) }.unwrap();
            assert!(m.height <= height + 0.5, "drawn text ({}) taller than the box ({height})", m.height);
            height
        };
        let one = lines("短", 3); // CJK fallback fonts have taller lines than Segoe UI
        assert!((lines("一二三四五六七八九十一二三四五六七八九十", 3) / one - 2.0).abs() < 0.1);
        let long = "很長的歌詞".repeat(100);
        assert!((lines(&long, 3) / one - 3.0).abs() < 0.1);
        assert!((lines(&long, 1) / one - 1.0).abs() < 0.1);
        assert!((lines(&long, 5) / one - 5.0).abs() < 0.1);
    }

    #[test]
    fn marquee_pauses_scrolls_to_the_end_pauses_and_restarts() {
        // 60 DIPs of overflow at 30 DIP/s: 2 s still, 2 s scrolling, 2 s at the end
        assert_eq!(marquee_offset(60.0, 0), 0.0);
        assert_eq!(marquee_offset(60.0, 1_999), 0.0);
        assert_eq!(marquee_offset(60.0, 3_000), 30.0);
        assert_eq!(marquee_offset(60.0, 4_000), 60.0);
        assert_eq!(marquee_offset(60.0, 5_999), 60.0);
        assert_eq!(marquee_offset(60.0, 6_000), 0.0);
        assert_eq!(marquee_offset(60.0, 9_000), 30.0);
    }

    #[test]
    fn frame_centres_the_box_and_widens_for_the_chip() {
        let locked = frame(300.0, 50.0, 0.0, 30.0);
        assert_eq!(locked, Frame { width: 300.0 + 2.0 * MARGIN_SIDE, height: 30.0 + 50.0 + MARGIN_BOTTOM, box_left: MARGIN_SIDE });
        // a short lyric: the Unlocked chip is wider than the box, so the window grows and the box stays centred
        let unlocked = frame(100.0, 50.0, 200.0, 30.0);
        assert_eq!(unlocked.width, 200.0 + 2.0 * MARGIN_SIDE);
        assert_eq!(unlocked.box_left, (unlocked.width - 100.0) / 2.0);
    }
}
