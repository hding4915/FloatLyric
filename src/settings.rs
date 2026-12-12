//! The Settings Window (ADR 0005, spec #25): a Win32 window drawn with Direct2D/DirectWrite, with a
//! dark (style A) and a light (style B) theme, tabs on the left, and native EDIT controls wherever
//! the user types. Everything it changes goes to the main loop as `Input`s, like the Menu; the main
//! loop hands back what to show as a `View` every tick. Manual QA only, like the Lyric Bar.
//!
//! Drawn controls are laid out afresh for every paint and hit test (`Ui::layout`), so drawing,
//! clicking and keyboard focus always agree. Modal things (popup menus, the file picker, the
//! save-or-discard question) run after the window's state is released (`Later`), since they pump
//! messages back into this window.

use crate::bar::{self, Input};
use crate::config::{self, Config, ExtractorDevice, Theme};
use crate::core::Track;
use crate::i18n::{Lang, S};
use crate::lrc::{self, Line, Lyrics};
use crate::update::{self, Status as UpdateStatus};
use std::cell::RefCell;
use std::path::PathBuf;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection,
    IDWriteTextFormat,
};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DeleteObject, EndPaint, HBRUSH, HFONT, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    ScreenToClient, SetBkColor, SetTextColor, HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Controls::{EM_GETMODIFY, EM_LIMITTEXT, EM_LINEINDEX, EM_POSFROMCHAR, EM_SETMODIFY, EM_SETSEL, SetWindowTheme};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, SetFocus, GetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CS_DBLCLKS, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_NOHIDESEL, ES_WANTRETURN,
    GetClientRect, GetCursorPos, GetWindowTextLengthW, GetWindowTextW, HMENU, IDC_ARROW, IsChild, IsIconic, LoadCursorW, MF_CHECKED, MF_STRING, MSG, RegisterClassW, SPI_GETWORKAREA,
    SW_HIDE, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW, SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow,
    SystemParametersInfoW, TPM_RETURNCMD, TrackPopupMenu, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETFONT, WM_SETTINGCHANGE, WM_SYSKEYDOWN, WNDCLASSW, WS_CAPTION,
    WS_CHILD, WS_CLIPCHILDREN, WS_EX_NOPARENTNOTIFY, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VSCROLL,
};
use windows::core::{PCWSTR, Result, w};
use windows_numerics::Vector2;

// docs/design/settings-window-mockup.html; sizes in DIPs.
const W: f32 = 860.0;
const H: f32 = 560.0;
const NAV_W: f32 = 176.0;
const X0: f32 = NAV_W + 22.0;
const X1: f32 = W - 22.0;
const SCROLL_TOP: f32 = 8.0;
const SCROLL_BOTTOM: f32 = H - 8.0;
const SCROLL_MIN_THUMB: f32 = 32.0;
const SCROLL_HIT_LEFT: f32 = W - 14.0;
const SCROLL_DRAW_LEFT: f32 = W - 10.0;
const SCROLL_DRAW_RIGHT: f32 = W - 4.0;
const LIST_ROW: f32 = 26.0;
const LIST_H: f32 = 270.0;
const EDITOR_H: f32 = 300.0;

/// What the Settings Window shows, from the main loop.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub config: Config,
    pub lyrics_folder: PathBuf,
    pub shown: bool,
    pub locked: bool,
    pub start_with_windows: bool,
    pub track: Option<Track>,
    /// The current track's lyrics, as found (Offset included).
    pub lyrics: Option<Lyrics>,
    /// Where they came from: "Local", "LRCLIB", "NetEase"; `None` if not known.
    pub source: Option<&'static str>,
    /// Index of the line being sung.
    pub sung: Option<usize>,
    /// In Tap Sync: the times tapped so far.
    pub taps: Option<Vec<i64>>,
    /// As the Menu: `None` hides "Generate lyrics", `Some(enabled)` shows it.
    pub can_generate: Option<bool>,
    pub extractor_models: ExtractorModels,
    pub hotkey_problem: Option<(usize, HotkeyProblem)>,
    pub update_status: UpdateStatus,
}

/// One Whisper model reported by `extractor --list-models`.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtractorModel {
    pub name: String,
    pub cached: bool,
}

/// State of the async `extractor --list-models` query for the configured `lyric_extractor`.
#[derive(Debug, Clone, PartialEq)]
pub enum ExtractorModels {
    Loading,
    Ready(Vec<ExtractorModel>),
    Unavailable,
}

/// Why a recorded hotkey wasn't saved.
#[derive(Debug, Clone, PartialEq)]
pub enum HotkeyProblem {
    /// Another app holds it (`RegisterHotKey` refused).
    Taken(String),
    /// FloatLyric's hotkey at this index already uses it.
    Duplicate(String, usize),
}

/// The hotkey rows, in `Hotkeys::all` order.
pub const HOTKEY_LABELS: [S; 8] = [S::HkShowHide, S::HkLock, S::HkEarlier, S::HkLater, S::HkNextCandidate, S::HkTapSync, S::HkTapNext, S::HkTapUndo];

const TABS: [(S, &str); 6] = [
    (S::TabGeneral, "\u{2699}"),
    (S::TabEditLyrics, "\u{270E}"),
    (S::TabTiming, "\u{21C6}"),
    (S::TabTapSync, "\u{25C9}"),
    (S::TabHotkeys, "\u{2328}"),
    (S::TabHelp, "?"),
];
pub const TAB_GENERAL: usize = 0;
const EDIT_LYRICS: usize = 1;
const TIMING: usize = 2;
pub const TAB_HELP: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Id {
    Tab(usize),
    Toggle(Tg),
    Choice(Ch),
    Slider(Sl),
    Btn(B),
    Hotkey(usize),
    ClearHotkey(usize),
    Line(usize),
    Edit(Ed),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tg {
    ShowBar,
    Locked,
    HideWhenPaused,
    AnyPlayer,
    StartWithWindows,
    Traditional,
    NetEase,
    TapUndoRewinds,
    TapFromStart,
    CheckUpdates,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Ch {
    Theme,
    Language,
    Font,
    MaxLines,
    ExtractorModel,
    ExtractorDevice,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Sl {
    FontSize,
    Opacity,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    Slider(Sl),
    Scrollbar { offset: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum B {
    LyricsFolder,
    Extractor,
    ClearExtractor,
    OpenConfig,
    NextCandidate,
    SearchWeb,
    Generate,
    Revert,
    Save,
    Offset(i64),
    Shift(i64),
    Apply,
    Cancel,
    StartTap,
    Undo,
    TapLine,
    Leave,
    ResetHotkeys,
    CheckUpdates,
    InstallUpdate,
    RestartApp,
    OpenGitHub,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Ed {
    Editor,
    Seconds,
    Colour,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum St {
    Body,
    Bold,
    Heading,
    Big,
    Small,
    Dim,
    Mono,
    MonoHi,
    Warn,
    Hi,
    WrapDim,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
enum Draw {
    Panel,
    FieldBox,
    Rule,
    Text(String, St, Align),
    Toggle(bool),
    Button(String, bool, bool),
    Field(String, bool),
    Slider(f32),
    Chip(String, bool),
    Swatch([f32; 3]),
    Nav(String, String, bool, bool),
    Selected,
    Progress(f32),
    Edit,
}

#[derive(Debug, Clone, PartialEq)]
struct Item {
    rect: D2D_RECT_F,
    id: Option<Id>,
    draw: Draw,
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

fn contains(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// Things that pump messages; run with the window's state released.
enum Later {
    Menu(Ch, Vec<(String, bool)>),
    PickExtractor,
    AskSave { track: Track, text: String, close: bool },
    Close,
}

struct Palette {
    bg: [f32; 4],
    nav: [f32; 4],
    panel: [f32; 4],
    line: [f32; 4],
    fg: [f32; 4],
    dim: [f32; 4],
    hi: [f32; 4],
    on_hi: [f32; 4],
    field: [f32; 4],
    button: [f32; 4],
    selected: [f32; 4],
    hi_soft: [f32; 4],
    warn: [f32; 4],
}

const fn rgb(r: u8, g: u8, b: u8, a: f32) -> [f32; 4] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a]
}

/// Style A: dark glass, like the Lyric Bar.
const DARK: Palette = Palette {
    bg: rgb(28, 28, 34, 1.0),
    nav: rgb(0, 0, 0, 0.18),
    panel: rgb(255, 255, 255, 0.045),
    line: rgb(255, 255, 255, 0.09),
    fg: rgb(242, 242, 244, 1.0),
    dim: rgb(160, 160, 168, 1.0),
    hi: rgb(30, 215, 96, 1.0),
    on_hi: rgb(11, 11, 12, 1.0),
    field: rgb(18, 18, 22, 1.0),
    button: rgb(255, 255, 255, 0.07),
    selected: rgb(255, 255, 255, 0.09),
    hi_soft: rgb(30, 215, 96, 0.13),
    warn: rgb(255, 138, 122, 1.0),
};

/// Style B: the Windows 11 Settings look.
const LIGHT: Palette = Palette {
    bg: rgb(243, 243, 243, 1.0),
    nav: rgb(0, 0, 0, 0.0),
    panel: rgb(251, 251, 251, 1.0),
    line: rgb(229, 229, 229, 1.0),
    fg: rgb(27, 27, 27, 1.0),
    dim: rgb(95, 95, 95, 1.0),
    hi: rgb(0, 103, 192, 1.0),
    on_hi: rgb(255, 255, 255, 1.0),
    field: rgb(255, 255, 255, 1.0),
    button: rgb(253, 253, 253, 1.0),
    selected: rgb(0, 0, 0, 0.06),
    hi_soft: rgb(0, 103, 192, 0.10),
    warn: rgb(196, 43, 28, 1.0),
};

fn colorref(c: [f32; 4]) -> COLORREF {
    let [r, g, b, _] = c.map(|v| (v * 255.0).round() as u32);
    COLORREF(r | g << 8 | b << 16)
}

/// Windows' "app mode" (Settings › Personalisation › Colours).
fn windows_uses_dark() -> bool {
    let mut light = 1u32;
    let mut size = 4u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut light as *mut _ as _),
            Some(&mut size),
        )
    };
    read.is_ok() && light == 0
}

struct Fonts {
    body: IDWriteTextFormat,
    bold: IDWriteTextFormat,
    heading: IDWriteTextFormat,
    big: IDWriteTextFormat,
    small: IDWriteTextFormat,
    mono: IDWriteTextFormat,
    wrap_dim: IDWriteTextFormat,
}

fn format(dwrite: &IDWriteFactory, family: PCWSTR, weight: DWRITE_FONT_WEIGHT, size: f32) -> Result<IDWriteTextFormat> {
    unsafe {
        let f = dwrite.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let ellipsis = dwrite.CreateEllipsisTrimmingSign(&f)?;
        f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &ellipsis)?;
        Ok(f)
    }
}

fn wrapped_format(dwrite: &IDWriteFactory, family: PCWSTR, size: f32) -> Result<IDWriteTextFormat> {
    unsafe {
        let f = dwrite.CreateTextFormat(family, None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
        Ok(f)
    }
}

impl Fonts {
    fn new(dwrite: &IDWriteFactory) -> Result<Self> {
        let ui = w!("Segoe UI"); // DirectWrite's fallback picks a CJK font for Chinese text
        Ok(Self {
            body: format(dwrite, ui, DWRITE_FONT_WEIGHT_NORMAL, 14.0)?,
            bold: format(dwrite, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 14.0)?,
            heading: format(dwrite, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 20.0)?,
            big: format(dwrite, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 24.0)?,
            small: format(dwrite, ui, DWRITE_FONT_WEIGHT_NORMAL, 12.0)?,
            mono: format(dwrite, w!("Cascadia Mono"), DWRITE_FONT_WEIGHT_NORMAL, 12.5)?,
            wrap_dim: wrapped_format(dwrite, ui, 13.5)?,
        })
    }

    fn of(&self, st: St) -> &IDWriteTextFormat {
        match st {
            St::Body | St::Hi => &self.body,
            St::Bold => &self.bold,
            St::Heading => &self.heading,
            St::Big => &self.big,
            St::Small | St::Dim | St::Warn => &self.small,
            St::Mono | St::MonoHi => &self.mono,
            St::WrapDim => &self.wrap_dim,
        }
    }
}

struct Ui {
    hwnd: HWND,
    dwrite: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    fonts: Fonts,
    view: View,
    lang: Lang,
    dark: bool,
    tab: usize,
    scroll: f32,
    focus: Option<Id>,
    dragging: Option<Drag>,
    recording: Option<usize>,
    edits: [HWND; 3],
    edit_rects: [Option<RECT>; 3],
    editor_font: HFONT,
    edit_font: HFONT,
    mono_font: HFONT,
    field_brush: HBRUSH,
    /// The lyrics the editor last loaded (or saved): new lyrics reload it unless it has edits.
    editor_seen: Option<Lyrics>,
    edit_error: Option<String>,
    colour_bad: bool,
    /// Timing: selected lines (anchor, end), the pending shift, and the first line in view.
    sel: Option<(usize, usize)>,
    shift_ms: i64,
    list_top: usize,
    fonts_list: Vec<String>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    /// The edit boxes' text and background colours and brush. Kept apart from `UI` because they ask
    /// for them (WM_CTLCOLOREDIT) while being moved or shown during a paint, when `UI` is borrowed.
    static EDIT_COLOURS: std::cell::Cell<(COLORREF, COLORREF, HBRUSH)> = const { std::cell::Cell::new((COLORREF(0), COLORREF(0), HBRUSH(std::ptr::null_mut()))) };
}

/// Opens the Settings Window on the General tab, or brings the open one to the front.
pub fn open(view: View) {
    open_tab(view, TAB_GENERAL);
}

/// Opens the Settings Window on `tab`, or brings the open one to the front.
pub fn open_tab(view: View, tab: usize) {
    let existing = UI.with_borrow(|ui| ui.as_ref().map(|u| u.hwnd));
    if let Some(hwnd) = existing {
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
        return;
    }
    match Ui::new(view, tab.min(TABS.len() - 1)) {
        Ok(ui) => {
            let hwnd = ui.hwnd;
            UI.set(Some(ui));
            let later = UI.with_borrow_mut(|ui| ui.as_mut().and_then(|u| u.sync_editor(None)));
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            }
            run(later);
        }
        Err(e) => eprintln!("Settings Window not opened: {e}"),
    }
}

pub fn is_open() -> bool {
    UI.with_borrow(|ui| ui.is_some())
}

/// The main loop's latest state; repaints only when something shown changed.
pub fn update(view: View) {
    let later = UI.with_borrow_mut(|ui| {
        let ui = ui.as_mut()?;
        if ui.view == view {
            return None;
        }
        let old = std::mem::replace(&mut ui.view, view);
        ui.set_lang(Lang::resolve(ui.view.config.language));
        ui.on_view_change(&old)
    });
    run(later);
}

/// Handles keys native Win32 EDIT controls don't do themselves: Tab moves focus, Ctrl+A selects all.
/// Returns `true` when consumed (skipping `TranslateMessage`/`DispatchMessageW` to avoid the EDIT beep).
pub fn handle_edit_key(msg: &mut MSG) -> bool {
    const VK_TAB: usize = 0x09;
    const VK_A: usize = 0x41;
    if msg.message != WM_KEYDOWN {
        return false;
    }
    let Some(hwnd) = UI.with_borrow(|ui| ui.as_ref().map(|u| u.hwnd)) else {
        return false;
    };
    if !unsafe { IsChild(hwnd, msg.hwnd) }.as_bool() {
        return false;
    }
    if msg.wParam.0 == VK_TAB {
        msg.hwnd = hwnd;
        return false;
    }
    if msg.wParam.0 == VK_A && unsafe { GetKeyState(0x11) } < 0 && unsafe { GetKeyState(0x12) } >= 0 {
        unsafe { SendMessageW(msg.hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1))) };
        return true;
    }
    false
}

fn push(input: Input) {
    bar::push_input(input);
}

impl Ui {
    fn new(view: View, tab: usize) -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = w!("FloatLyricSettings");
            RegisterClassW(&WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                hIcon: bar::app_icon(instance.into())?,
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            });
            let lang = Lang::resolve(view.config.language);
            let title: Vec<u16> = lang.t(S::Title).encode_utf16().chain([0]).collect();
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), class, PCWSTR(title.as_ptr()), style, 0, 0, 0, 0, None, None, Some(instance.into()), None)?;
            let edit = |ws: WINDOW_STYLE, id: isize| {
                CreateWindowExW(
                    WS_EX_NOPARENTNOTIFY,
                    w!("EDIT"),
                    w!(""),
                    WS_CHILD | WS_TABSTOP | ws,
                    0,
                    0,
                    0,
                    0,
                    Some(hwnd),
                    Some(HMENU(id as _)),
                    Some(instance.into()),
                    None,
                )
            };
            let multiline = WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | ES_NOHIDESEL) as u32) | WS_VSCROLL;
            let editor = edit(multiline, 1)?;
            let seconds = edit(WINDOW_STYLE(ES_AUTOHSCROLL as u32), 2)?;
            let colour = edit(WINDOW_STYLE(ES_AUTOHSCROLL as u32), 3)?;
            SendMessageW(editor, EM_LIMITTEXT, Some(WPARAM(0)), None); // no 32K cap on long lyrics
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            // Software, as for the Lyric Bar (ADR 0001): a hardware target loads the GPU driver.
            let target = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                ..Default::default()
            })?;
            let mut ui = Self {
                hwnd,
                fonts: Fonts::new(&dwrite)?,
                dwrite,
                target,
                view,
                lang,
                dark: true,
                tab,
                scroll: 0.0,
                focus: Some(Id::Tab(tab)),
                dragging: None,
                recording: None,
                edits: [editor, seconds, colour],
                edit_rects: [None; 3],
                editor_font: HFONT::default(),
                edit_font: HFONT::default(),
                mono_font: HFONT::default(),
                field_brush: HBRUSH::default(),
                editor_seen: None,
                edit_error: None,
                colour_bad: false,
                sel: None,
                shift_ms: 0,
                list_top: 0,
                fonts_list: Vec::new(),
            };
            ui.fit_to_dpi(None);
            ui.apply_theme();
            ui.set_text(Ed::Colour, &ui.view.config.color.clone());
            ui.set_text(Ed::Seconds, "+0.00");
            Ok(ui)
        }
    }

    fn scale(&self) -> f32 {
        unsafe { GetDpiForWindow(self.hwnd) as f32 / 96.0 }
    }

    /// Sizes the window for its DPI (centred on the work area the first time) and makes the edit fonts.
    fn fit_to_dpi(&mut self, suggested: Option<RECT>) {
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd);
            let s = dpi as f32 / 96.0;
            match suggested {
                Some(r) => {
                    let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                None => {
                    let mut r = RECT { left: 0, top: 0, right: (W * s).round() as i32, bottom: (H * s).round() as i32 };
                    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
                    let _ = AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), dpi);
                    let mut work = RECT::default();
                    let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut work as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
                    let (w, h) = (r.right - r.left, r.bottom - r.top);
                    let _ = SetWindowPos(self.hwnd, None, (work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
            for f in [self.editor_font, self.edit_font, self.mono_font] {
                if !f.is_invalid() {
                    let _ = DeleteObject(f.into());
                }
            }
            let font = |px: f32, face: PCWSTR| {
                CreateFontW(-(px * s).round() as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, face)
            };
            // Segoe UI matches DirectWrite's UI font, links to Microsoft JhengHei/YaHei UI for CJK,
            // and has tabular digits so `[00:33.30]` timestamps still align in the lyrics editor.
            self.editor_font = font(14.0, w!("Segoe UI"));
            self.edit_font = font(13.0, w!("Segoe UI"));
            self.mono_font = font(13.0, w!("Consolas"));
            for (e, f) in self.edits.iter().zip([self.editor_font, self.edit_font, self.mono_font]) {
                SendMessageW(*e, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1)));
            }
            self.edit_rects = [None; 3];
        }
    }

    /// Picks the palette (config, or Windows' app mode) and themes the title bar and edit boxes.
    fn apply_theme(&mut self) {
        let dark = match self.view.config.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => windows_uses_dark(),
        };
        if dark == self.dark && !self.field_brush.is_invalid() {
            return;
        }
        self.dark = dark;
        unsafe {
            let on = windows::core::BOOL::from(dark);
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4);
            if !self.field_brush.is_invalid() {
                let _ = DeleteObject(self.field_brush.into());
            }
            self.field_brush = CreateSolidBrush(colorref(self.pal().field));
            EDIT_COLOURS.set((colorref(self.pal().fg), colorref(self.pal().field), self.field_brush));
            for e in self.edits {
                let _ = SetWindowTheme(e, if dark { w!("DarkMode_Explorer") } else { w!("Explorer") }, None); // dark scroll bars
            }
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn pal(&self) -> &'static Palette {
        if self.dark { &DARK } else { &LIGHT }
    }

    fn t(&self, s: S) -> &'static str {
        self.lang.t(s)
    }

    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn edit(&self, e: Ed) -> HWND {
        self.edits[e as usize]
    }

    fn text(&self, e: Ed) -> String {
        unsafe {
            let h = self.edit(e);
            let mut buf = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
            let n = GetWindowTextW(h, &mut buf);
            String::from_utf16_lossy(&buf[..n.max(0) as usize]).replace("\r\n", "\n")
        }
    }

    /// Sets an edit box's text. Its EN_CHANGE reaches `wndproc` while this state is borrowed, so it's ignored there.
    fn set_text(&self, e: Ed, text: &str) {
        let wide: Vec<u16> = text.replace('\n', "\r\n").encode_utf16().chain([0]).collect();
        unsafe {
            let _ = SetWindowTextW(self.edit(e), PCWSTR(wide.as_ptr()));
        }
    }

    fn editor_modified(&self) -> bool {
        unsafe { SendMessageW(self.edit(Ed::Editor), EM_GETMODIFY, None, None).0 != 0 }
    }

    fn set_editor(&mut self, lyrics: Option<Lyrics>) {
        self.set_text(Ed::Editor, &lyrics.as_ref().map(Lyrics::to_lrc).unwrap_or_default());
        unsafe { SendMessageW(self.edit(Ed::Editor), EM_SETMODIFY, Some(WPARAM(0)), None) };
        self.editor_seen = lyrics;
        self.edit_error = None;
    }

    /// Reloads the editor for new lyrics; a track change with unsaved edits asks first.
    fn sync_editor(&mut self, old_track: Option<&Track>) -> Option<Later> {
        let track_changed = old_track != self.view.track.as_ref();
        let modified = self.editor_modified();
        let ask = match (track_changed && modified, old_track) {
            (true, Some(t)) => Some(Later::AskSave { track: t.clone(), text: self.text(Ed::Editor), close: false }),
            _ => None,
        };
        if track_changed || (self.view.lyrics != self.editor_seen && !modified) {
            self.set_editor(self.view.lyrics.clone());
        }
        ask
    }

    fn on_view_change(&mut self, old: &View) -> Option<Later> {
        self.apply_theme();
        if self.view.config.color != old.config.color && unsafe { GetFocus() } != self.edit(Ed::Colour) {
            self.set_text(Ed::Colour, &self.view.config.color.clone());
            self.colour_bad = false;
        }
        if self.view.lyrics != old.lyrics {
            self.shift_ms = 0;
            self.set_text(Ed::Seconds, "+0.00");
            let n = synced_lines(&self.view.lyrics).map_or(0, |(l, _)| l.len());
            self.sel = self.sel.filter(|&(a, b)| self.view.track == old.track && a.max(b) < n);
        }
        if self.view.track != old.track {
            self.list_top = 0;
        }
        if self.view.hotkey_problem.is_some() && self.recording.take().is_some() {
            push(Input::RecordingHotkey(false));
        }
        self.invalidate();
        self.sync_editor(old.track.as_ref())
    }

    /// Updates the UI language and refreshes the native window title bar when it changes.
    fn set_lang(&mut self, lang: Lang) {
        if lang == self.lang {
            return;
        }
        self.lang = lang;
        let title: Vec<u16> = lang.t(S::Title).encode_utf16().chain([0]).collect();
        unsafe {
            let _ = SetWindowTextW(self.hwnd, PCWSTR(title.as_ptr()));
        }
    }

    /// Changes a setting: shown at once, saved by the main loop.
    fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let mut c = self.view.config.clone();
        f(&mut c);
        self.view.config = c.clone();
        self.set_lang(Lang::resolve(c.language));
        self.apply_theme();
        push(Input::Config(Box::new(c)));
        self.invalidate();
    }

    fn measure(&self, s: &str, st: St) -> f32 {
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&wide, self.fonts.of(st), f32::MAX, f32::MAX) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut m);
            m.width
        }
    }

    fn measure_wrapped(&self, s: &str, st: St, max_w: f32) -> f32 {
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&wide, self.fonts.of(st), max_w, f32::MAX) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut m);
            m.height.ceil()
        }
    }

    // ---------- layout ----------

    fn layout(&self) -> Vec<Item> {
        let mut l = L { ui: self, items: Vec::new(), y: 16.0 - self.scroll, first: true };
        let has_update = matches!(self.view.update_status, UpdateStatus::Available(_) | UpdateStatus::Updated(_));
        for (i, (s, icon)) in TABS.iter().enumerate() {
            let top = 8.0 + i as f32 * 40.0;
            let badge = has_update && matches!(i, TAB_GENERAL | TAB_HELP);
            l.items.push(Item { rect: rect(8.0, top, NAV_W - 8.0, top + 36.0), id: Some(Id::Tab(i)), draw: Draw::Nav(icon.to_string(), self.t(*s).into(), i == self.tab, badge) });
        }
        l.heading(self.t(TABS[self.tab].0));
        match self.tab {
            0 => l.general(),
            EDIT_LYRICS => l.edit_lyrics(),
            TIMING => l.timing(),
            3 => l.tap_sync(),
            4 => l.hotkeys(),
            _ => l.help(),
        }
        l.items
    }

    fn content_height(&self) -> f32 {
        self.content_height_from(&self.layout())
    }

    fn content_height_from(&self, items: &[Item]) -> f32 {
        items.iter().filter(|i| !matches!(i.draw, Draw::Nav(..))).map(|i| i.rect.bottom).fold(0.0, f32::max) + self.scroll + 22.0
    }

    // ---------- painting ----------

    fn paint(&mut self) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(self.hwnd, &mut ps);
            let items = self.layout();
            self.place_edits(&items);
            if let Err(e) = self.draw(hdc, &items) {
                eprintln!("Settings Window draw failed: {e}");
            }
            let _ = EndPaint(self.hwnd, &ps);
        }
    }

    /// Moves each edit box to its place in the layout, or hides it when this tab has none.
    fn place_edits(&mut self, items: &[Item]) {
        let s = self.scale();
        for (i, e) in [Ed::Editor, Ed::Seconds, Ed::Colour].into_iter().enumerate() {
            // single-line boxes sit inside their drawn field, with its padding; the editor fills its rect
            let (dx, dy) = if e == Ed::Editor { (0.0, 0.0) } else { (8.0, 5.0) };
            let at = items.iter().find(|it| it.id == Some(Id::Edit(e))).map(|it| RECT {
                left: ((it.rect.left + dx) * s).round() as i32,
                top: ((it.rect.top + dy) * s).round() as i32,
                right: ((it.rect.right - dx) * s).round() as i32,
                bottom: ((it.rect.bottom - dy) * s).round() as i32,
            });
            if at == self.edit_rects[i] {
                continue;
            }
            self.edit_rects[i] = at;
            unsafe {
                match at {
                    Some(r) => {
                        let _ = SetWindowPos(self.edits[i], None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                        let _ = ShowWindow(self.edits[i], SW_SHOW);
                    }
                    None => {
                        let _ = ShowWindow(self.edits[i], SW_HIDE);
                    }
                }
            }
        }
    }

    fn draw(&self, hdc: HDC, items: &[Item]) -> Result<()> {
        unsafe {
            let mut client = RECT::default();
            GetClientRect(self.hwnd, &mut client)?;
            let dpi = GetDpiForWindow(self.hwnd) as f32;
            let t = &self.target;
            t.SetDpi(dpi, dpi);
            t.BindDC(hdc, &client)?;
            t.BeginDraw();
            let p = self.pal();
            let brush = |c: [f32; 4]| t.CreateSolidColorBrush(&D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] }, None);
            let [r, g, b, a] = p.bg;
            t.Clear(Some(&D2D1_COLOR_F { r, g, b, a }));
            t.FillRectangle(&rect(0.0, 0.0, NAV_W, H * 4.0), &brush(p.nav)?);
            t.FillRectangle(&rect(NAV_W - 1.0, 0.0, NAV_W, H * 4.0), &brush(p.line)?);
            let mut clipped = false;
            for item in items {
                if !clipped && !matches!(item.draw, Draw::Nav(..)) {
                    t.PushAxisAlignedClip(&rect(NAV_W, 0.0, W, H * 4.0), D2D1_ANTIALIAS_MODE_ALIASED);
                    clipped = true;
                }
                self.draw_item(item, &brush)?;
                if item.id.is_some() && item.id == self.focus && !matches!(item.draw, Draw::Edit) {
                    let r = &item.rect;
                    let ring = D2D1_ROUNDED_RECT { rect: rect(r.left - 2.0, r.top - 2.0, r.right + 2.0, r.bottom + 2.0), radiusX: 6.0, radiusY: 6.0 };
                    t.DrawRoundedRectangle(&ring, &brush(p.hi)?, 1.5, None);
                }
            }
            if clipped {
                t.PopAxisAlignedClip();
            }
            if let Some((top, bottom)) = scrollbar_metrics(self.content_height_from(items), H, self.scroll) {
                let mut c = if matches!(self.dragging, Some(Drag::Scrollbar { .. })) { p.hi } else { p.dim };
                if !matches!(self.dragging, Some(Drag::Scrollbar { .. })) {
                    c[3] = if self.dark { 0.45 } else { 0.5 };
                }
                let thumb = D2D1_ROUNDED_RECT { rect: rect(SCROLL_DRAW_LEFT, top, SCROLL_DRAW_RIGHT, bottom), radiusX: 3.0, radiusY: 3.0 };
                t.FillRoundedRectangle(&thumb, &brush(c)?);
            }
            t.EndDraw(None, None)
        }
    }

    fn draw_item(&self, item: &Item, brush: &dyn Fn([f32; 4]) -> Result<ID2D1SolidColorBrush>) -> Result<()> {
        let t = &self.target;
        let p = self.pal();
        let r = item.rect;
        let rounded = |radius: f32| D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
        unsafe {
            match &item.draw {
                Draw::Panel => {
                    t.FillRoundedRectangle(&rounded(8.0), &brush(p.panel)?);
                    t.DrawRoundedRectangle(&rounded(8.0), &brush(p.line)?, 1.0, None);
                }
                Draw::FieldBox => {
                    t.FillRoundedRectangle(&rounded(6.0), &brush(p.field)?);
                    t.DrawRoundedRectangle(&rounded(6.0), &brush(p.line)?, 1.0, None);
                }
                Draw::Rule => t.FillRectangle(&r, &brush(p.line)?),
                Draw::Selected => t.FillRectangle(&r, &brush(p.hi_soft)?),
                Draw::Text(s, st, align) => {
                    let colour = match st {
                        St::Dim | St::Mono | St::WrapDim => p.dim,
                        St::MonoHi | St::Hi => p.hi,
                        St::Warn => p.warn,
                        _ => p.fg,
                    };
                    self.text_in(s, *st, *align, r, &brush(colour)?)?;
                }
                Draw::Toggle(on) => {
                    let pill = D2D1_ROUNDED_RECT { rect: r, radiusX: 10.0, radiusY: 10.0 };
                    let cy = (r.top + r.bottom) / 2.0;
                    if *on {
                        t.FillRoundedRectangle(&pill, &brush(p.hi)?);
                        t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { x: r.right - 10.0, y: cy }, radiusX: 6.0, radiusY: 6.0 }, &brush(p.on_hi)?);
                    } else {
                        t.DrawRoundedRectangle(&pill, &brush(p.dim)?, 1.0, None);
                        t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { x: r.left + 10.0, y: cy }, radiusX: 6.0, radiusY: 6.0 }, &brush(p.dim)?);
                    }
                }
                Draw::Button(s, primary, enabled) => {
                    let primary = &(*primary && *enabled); // a greyed button looks the same either way
                    let fill = if *primary { p.hi } else { p.button };
                    t.FillRoundedRectangle(&rounded(6.0), &brush(fill)?);
                    if !primary {
                        t.DrawRoundedRectangle(&rounded(6.0), &brush(p.line)?, 1.0, None);
                    }
                    let mut fg = if *primary { p.on_hi } else { p.fg };
                    if !enabled {
                        fg[3] = 0.4;
                    }
                    self.text_in(s, if *primary { St::Bold } else { St::Body }, Align::Center, r, &brush(fg)?)?;
                }
                Draw::Field(s, recording) => {
                    t.FillRoundedRectangle(&rounded(6.0), &brush(p.field)?);
                    let edge = if *recording { p.hi } else { p.line };
                    t.DrawRoundedRectangle(&rounded(6.0), &brush(edge)?, 1.0, None);
                    let inner = rect(r.left + 10.0, r.top, r.right - 10.0, r.bottom);
                    self.text_in(s, St::Body, Align::Left, inner, &brush(if *recording { p.hi } else { p.fg })?)?;
                }
                Draw::Slider(frac) => {
                    let cy = (r.top + r.bottom) / 2.0;
                    let track = |right: f32| D2D1_ROUNDED_RECT { rect: rect(r.left, cy - 2.0, right, cy + 2.0), radiusX: 2.0, radiusY: 2.0 };
                    let x = r.left + (r.right - r.left) * frac.clamp(0.0, 1.0);
                    t.FillRoundedRectangle(&track(r.right), &brush(p.line)?);
                    t.FillRoundedRectangle(&track(x), &brush(p.hi)?);
                    t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { x, y: cy }, radiusX: 7.0, radiusY: 7.0 }, &brush(if self.dark { p.fg } else { p.hi })?);
                }
                Draw::Chip(s, hi) => {
                    let pill = rounded(9.0);
                    let c = if *hi { p.hi } else { p.dim };
                    t.DrawRoundedRectangle(&pill, &brush(if *hi { p.hi } else { p.line })?, 1.0, None);
                    self.text_in(s, St::Small, Align::Center, r, &brush(c)?)?;
                }
                Draw::Swatch([cr, cg, cb]) => {
                    t.FillRoundedRectangle(&rounded(3.0), &brush([*cr, *cg, *cb, 1.0])?);
                    t.DrawRoundedRectangle(&rounded(3.0), &brush(p.dim)?, 1.0, None);
                }
                Draw::Nav(icon, s, selected, badge) => {
                    if *selected {
                        t.FillRoundedRectangle(&rounded(6.0), &brush(p.selected)?);
                        let bar = D2D1_ROUNDED_RECT { rect: rect(r.left, r.top + 9.0, r.left + 3.0, r.bottom - 9.0), radiusX: 1.5, radiusY: 1.5 };
                        t.FillRoundedRectangle(&bar, &brush(p.hi)?);
                    }
                    let fg = brush(p.fg)?;
                    self.text_in(icon, St::Body, Align::Center, rect(r.left + 8.0, r.top, r.left + 30.0, r.bottom), &fg)?;
                    let text_right = if *badge { r.right - 22.0 } else { r.right };
                    self.text_in(s, if *selected { St::Bold } else { St::Body }, Align::Left, rect(r.left + 38.0, r.top, text_right, r.bottom), &fg)?;
                    if *badge {
                        let cy = (r.top + r.bottom) / 2.0;
                        t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { x: r.right - 12.0, y: cy }, radiusX: 3.5, radiusY: 3.5 }, &brush(p.hi)?);
                    }
                }
                Draw::Progress(frac) => {
                    let bar = |right: f32| D2D1_ROUNDED_RECT { rect: rect(r.left, r.top, right, r.bottom), radiusX: 2.0, radiusY: 2.0 };
                    t.FillRoundedRectangle(&bar(r.right), &brush(p.line)?);
                    t.FillRoundedRectangle(&bar(r.left + (r.right - r.left) * frac), &brush(p.hi)?);
                }
                Draw::Edit if item.id != Some(Id::Edit(Ed::Editor)) => {
                    let edge = if self.colour_bad && item.id == Some(Id::Edit(Ed::Colour)) { p.warn } else { p.line };
                    t.FillRoundedRectangle(&rounded(6.0), &brush(p.field)?);
                    t.DrawRoundedRectangle(&rounded(6.0), &brush(edge)?, 1.0, None);
                }
                Draw::Edit => {}
            }
        }
        Ok(())
    }

    fn text_in(&self, s: &str, st: St, align: Align, r: D2D_RECT_F, brush: &ID2D1SolidColorBrush) -> Result<()> {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let format = self.fonts.of(st);
        let a: DWRITE_TEXT_ALIGNMENT = match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        unsafe {
            format.SetTextAlignment(a)?;
            self.target.DrawText(&wide, format, &r, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
        }
        Ok(())
    }

    // ---------- input ----------

    fn hit(&self, x: f32, y: f32) -> Option<(Id, D2D_RECT_F)> {
        self.layout().into_iter().rev().find(|i| i.id.is_some() && contains(&i.rect, x, y)).map(|i| (i.id.unwrap(), i.rect))
    }

    fn point(&self, lparam: LPARAM) -> (f32, f32) {
        let s = self.scale();
        ((lparam.0 & 0xFFFF) as i16 as f32 / s, (lparam.0 >> 16 & 0xFFFF) as i16 as f32 / s)
    }

    fn mouse_down(&mut self, x: f32, y: f32, double: bool) -> Option<Later> {
        if x >= SCROLL_HIT_LEFT && (SCROLL_TOP..=SCROLL_BOTTOM).contains(&y) {
            let content_h = self.content_height();
            if let Some((top, bottom)) = scrollbar_metrics(content_h, H, self.scroll) {
                let offset = if (top..=bottom).contains(&y) {
                    y - top
                } else {
                    let half = (bottom - top) / 2.0;
                    self.scroll = scroll_from_thumb_top(content_h, H, y - half);
                    scrollbar_metrics(content_h, H, self.scroll).map_or(half, |(new_top, new_bot)| (y - new_top).clamp(0.0, new_bot - new_top))
                };
                self.dragging = Some(Drag::Scrollbar { offset });
                unsafe { SetCapture(self.hwnd) };
                self.invalidate();
                return None;
            }
        }
        let (id, r) = self.hit(x, y)?;
        if !matches!(id, Id::Edit(_)) {
            unsafe {
                let _ = SetFocus(Some(self.hwnd));
            }
        }
        self.focus = Some(id);
        self.invalidate();
        match id {
            Id::Slider(s) => {
                self.dragging = Some(Drag::Slider(s));
                unsafe { SetCapture(self.hwnd) };
                self.slide(s, (x - r.left) / (r.right - r.left));
                None
            }
            Id::Line(i) => {
                let shift = unsafe { GetKeyState(0x10) } < 0;
                self.select(i, shift);
                if double && let Some((lines, offset)) = synced_lines(&self.view.lyrics) {
                    push(Input::Seek((lines[i].time_ms - offset).max(0)));
                }
                None
            }
            _ => self.activate(id),
        }
    }

    fn select(&mut self, i: usize, extend: bool) {
        self.sel = Some(match (self.sel, extend) {
            (Some((anchor, _)), true) => (anchor, i),
            _ => (i, i),
        });
        let visible = ((LIST_H - LIST_ROW) / LIST_ROW) as usize;
        self.list_top = self.list_top.min(i).max((i + 1).saturating_sub(visible));
        self.invalidate();
    }

    fn slide(&mut self, s: Sl, frac: f32) {
        let frac = frac.clamp(0.0, 1.0);
        match s {
            Sl::FontSize => {
                let size = (config::MIN_FONT_SIZE + frac * (config::MAX_FONT_SIZE - config::MIN_FONT_SIZE)).round();
                if size != self.view.config.font_size {
                    self.set(|c| c.font_size = size);
                }
            }
            Sl::Opacity => {
                let o = (frac * 100.0).round() / 100.0;
                if o != self.view.config.background_opacity {
                    self.set(|c| c.background_opacity = o);
                }
            }
        }
    }

    fn slider_frac(&self, s: Sl) -> f32 {
        match s {
            Sl::FontSize => (self.view.config.font_size - config::MIN_FONT_SIZE) / (config::MAX_FONT_SIZE - config::MIN_FONT_SIZE),
            Sl::Opacity => self.view.config.background_opacity,
        }
    }

    /// A click, or Space/Enter on the focused control.
    fn activate(&mut self, id: Id) -> Option<Later> {
        let v = &self.view;
        match id {
            Id::Tab(i) => {
                self.tab = i;
                self.scroll = 0.0;
                if self.recording.take().is_some() {
                    push(Input::RecordingHotkey(false));
                }
                self.invalidate();
            }
            Id::Toggle(tg) => match tg {
                Tg::ShowBar => push(Input::ShowHideHotkey),
                Tg::Locked => push(Input::LockUnlockHotkey),
                Tg::StartWithWindows => push(Input::StartWithWindows),
                Tg::HideWhenPaused => self.set(|c| c.hide_when_paused = !c.hide_when_paused),
                Tg::AnyPlayer => self.set(|c| c.any_player = !c.any_player),
                Tg::Traditional => self.set(|c| c.traditional_chinese = !c.traditional_chinese),
                Tg::NetEase => self.set(|c| c.netease_lyrics = !c.netease_lyrics),
                Tg::TapUndoRewinds => self.set(|c| c.tap_undo_rewinds = !c.tap_undo_rewinds),
                Tg::TapFromStart => self.set(|c| c.tap_sync_from_start = !c.tap_sync_from_start),
                Tg::CheckUpdates => self.set(|c| c.check_updates = !c.check_updates),
            },
            Id::Choice(ch) => {
                let items = match ch {
                    Ch::Theme => [S::ThemeSystem, S::ThemeDark, S::ThemeLight]
                        .iter()
                        .zip([Theme::System, Theme::Dark, Theme::Light])
                        .map(|(s, t)| (self.t(*s).to_string(), v.config.theme == t))
                        .collect(),
                    Ch::Language => [(self.t(S::LanguageSystem), config::Language::System), ("繁體中文", config::Language::ZhTw), ("English", config::Language::En)]
                        .iter()
                        .map(|(s, l)| (s.to_string(), v.config.language == *l))
                        .collect(),
                    Ch::MaxLines => (1..=5).map(|n| (n.to_string(), v.config.max_lines == n)).collect(),
                    Ch::Font => {
                        if self.fonts_list.is_empty() {
                            self.fonts_list = font_families(&self.dwrite);
                        }
                        self.fonts_list.iter().map(|f| (f.clone(), *f == self.view.config.font)).collect()
                    }
                    Ch::ExtractorModel => {
                        let items: Vec<(String, bool)> = self.model_choices().into_iter().map(|(_, label, checked)| (label, checked)).collect();
                        if items.is_empty() {
                            return None;
                        }
                        items
                    }
                    Ch::ExtractorDevice => [S::DeviceAuto, S::DeviceCuda, S::DeviceCpu]
                        .iter()
                        .zip([ExtractorDevice::Auto, ExtractorDevice::Cuda, ExtractorDevice::Cpu])
                        .map(|(s, d)| (self.t(*s).to_string(), v.config.lyric_extractor_device == d))
                        .collect(),
                };
                return Some(Later::Menu(ch, items));
            }
            Id::Slider(_) | Id::Line(_) | Id::Edit(_) => {}
            Id::Hotkey(i) => {
                self.recording = if self.recording == Some(i) { None } else { Some(i) };
                push(Input::RecordingHotkey(self.recording.is_some()));
                self.invalidate();
            }
            Id::ClearHotkey(i) => {
                if self.recording.take().is_some() {
                    push(Input::RecordingHotkey(false));
                }
                push(Input::SetHotkey(i, String::new()));
            }
            Id::Btn(b) => return self.button(b),
        }
        None
    }

    fn button(&mut self, b: B) -> Option<Later> {
        match b {
            B::LyricsFolder => push(Input::ChangeLyricsFolder),
            B::Extractor => return Some(Later::PickExtractor),
            B::ClearExtractor => self.set(|c| c.lyric_extractor = None),
            B::OpenConfig => push(Input::OpenConfig),
            B::NextCandidate => push(Input::NextCandidateHotkey),
            B::SearchWeb => push(Input::SearchLyrics),
            B::Generate if self.view.can_generate == Some(true) => push(Input::GenerateLyrics),
            B::Generate => {}
            B::Revert => {
                self.set_editor(self.view.lyrics.clone());
                self.invalidate();
            }
            B::Save => {
                let track = self.view.track.clone()?;
                let text = self.text(Ed::Editor);
                match lrc::check(&text) {
                    Err((n, line)) => self.edit_error = Some(self.lang.f(S::BadLine, &[&n, &line])),
                    Ok(()) => {
                        self.editor_seen = Lyrics::from_lrc(&text);
                        unsafe { SendMessageW(self.edit(Ed::Editor), EM_SETMODIFY, Some(WPARAM(0)), None) };
                        self.edit_error = None;
                        push(Input::SaveLyrics(track, text));
                    }
                }
                self.invalidate();
            }
            B::Offset(ms) => push(Input::OffsetHotkey(ms)),
            B::Shift(ms) if self.sel.is_some() => {
                self.shift_ms += ms;
                self.set_text(Ed::Seconds, &format!("{:+.2}", self.shift_ms as f64 / 1000.0));
                self.invalidate();
            }
            B::Shift(_) => {}
            B::Apply => {
                if let (Some(track), Some((lines, offset)), Some((a, z))) = (self.view.track.clone(), synced_lines(&self.view.lyrics), self.sel)
                    && self.shift_ms != 0
                {
                    let shifted = crate::core::shift_range(lines, a.min(z)..=a.max(z), self.shift_ms);
                    push(Input::SaveLyrics(track, Lyrics::Synced { lines: shifted, offset_ms: offset }.to_lrc()));
                }
            }
            B::Cancel => {
                self.shift_ms = 0;
                self.set_text(Ed::Seconds, "+0.00");
                self.invalidate();
            }
            B::StartTap | B::Leave => push(Input::TapSyncHotkey),
            B::Undo => push(Input::TapUndoHotkey),
            B::TapLine => push(Input::TapNextHotkey),
            B::ResetHotkeys => push(Input::ResetHotkeys),
            B::CheckUpdates => push(Input::CheckUpdates),
            B::InstallUpdate => push(Input::InstallUpdate),
            B::RestartApp => push(Input::RestartApp),
            B::OpenGitHub => push(Input::OpenUrl(update::REPO_URL.into())),
        }
        None
    }

    /// The focusable controls in Tab order, and the focused one's place among them.
    fn focus_order(&self) -> (Vec<Id>, Option<usize>) {
        // the line list is one stop (the selected line, else the first in view); arrows move within it
        let line_stop = self.sel.map_or(self.list_top, |s| s.1);
        let order: Vec<Id> = self.layout().into_iter().filter_map(|i| i.id).filter(|id| !matches!(id, Id::Line(n) if *n != line_stop)).collect();
        let focused = unsafe { GetFocus() };
        let current = [Ed::Editor, Ed::Seconds, Ed::Colour].into_iter().find(|e| self.edit(*e) == focused).map(Id::Edit).or(self.focus);
        let at = current.and_then(|c| order.iter().position(|o| *o == c));
        (order, at)
    }

    fn move_focus(&mut self, forward: bool) {
        let (order, at) = self.focus_order();
        if order.is_empty() {
            return;
        }
        let n = order.len();
        let next = order[match at {
            Some(i) if forward => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
            None => 0,
        }];
        self.focus = Some(next);
        unsafe {
            let _ = SetFocus(Some(match next {
                Id::Edit(e) => self.edit(e),
                _ => self.hwnd,
            }));
        }
        self.scroll_into_view(next);
        self.invalidate();
    }

    fn scroll_into_view(&mut self, id: Id) {
        if let Some(item) = self.layout().into_iter().find(|i| i.id == Some(id)) {
            if item.rect.bottom > H - 8.0 {
                self.scroll += item.rect.bottom - (H - 8.0);
            } else if item.rect.top < 8.0 {
                self.scroll = (self.scroll - (8.0 - item.rect.top)).max(0.0);
            }
        }
    }

    fn key(&mut self, vk: u32) -> Option<Later> {
        let shift = unsafe { GetKeyState(0x10) } < 0;
        if let Some(i) = self.recording {
            const MODIFIERS: [u32; 11] = [0x10, 0x11, 0x12, 0x5B, 0x5C, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5];
            if vk == 0x1B {
                self.recording = None;
                push(Input::RecordingHotkey(false));
                self.invalidate();
            } else if !MODIFIERS.contains(&vk) {
                let down = |k: i32| unsafe { GetKeyState(k) } < 0;
                let mods = u32::from(down(0x12)) | u32::from(down(0x11)) << 1 | u32::from(down(0x10)) << 2 | u32::from(down(0x5B) || down(0x5C)) << 3;
                if let Some(combo) = config::format_hotkey(mods, vk) {
                    self.recording = None;
                    push(Input::RecordingHotkey(false));
                    push(Input::SetHotkey(i, combo));
                    self.invalidate();
                }
            }
            return None;
        }
        match vk {
            0x09 => self.move_focus(!shift),
            0x20 | 0x0D => return self.focus.and_then(|id| self.activate(id)),
            0x25..=0x28 => {
                let (back, vertical) = (vk == 0x25 || vk == 0x26, vk == 0x26 || vk == 0x28);
                match self.focus {
                    Some(Id::Tab(i)) if vertical => {
                        let next = if back { (i + TABS.len() - 1) % TABS.len() } else { (i + 1) % TABS.len() };
                        self.focus = Some(Id::Tab(next));
                        return self.activate(Id::Tab(next));
                    }
                    Some(Id::Slider(s)) if !vertical => {
                        let step = match s {
                            Sl::FontSize => 1.0 / (config::MAX_FONT_SIZE - config::MIN_FONT_SIZE),
                            Sl::Opacity => 0.05,
                        };
                        self.slide(s, self.slider_frac(s) + if back { -step } else { step });
                    }
                    Some(Id::Line(i)) if vertical => {
                        let n = synced_lines(&self.view.lyrics).map_or(0, |(l, _)| l.len());
                        let next = if back { i.saturating_sub(1) } else { (i + 1).min(n.saturating_sub(1)) };
                        self.focus = Some(Id::Line(next));
                        self.select(next, shift);
                    }
                    _ => self.move_focus(!back),
                }
            }
            _ => {}
        }
        None
    }

    fn wheel(&mut self, x: f32, y: f32, notches: f32) {
        let over_list = self.tab == TIMING && self.layout().iter().any(|i| matches!(i.id, Some(Id::Line(_))) && contains(&i.rect, x, y));
        if over_list {
            let n = synced_lines(&self.view.lyrics).map_or(0, |(l, _)| l.len());
            let visible = ((LIST_H - LIST_ROW) / LIST_ROW) as usize;
            self.list_top = (self.list_top as f32 - notches * 3.0).clamp(0.0, n.saturating_sub(visible) as f32) as usize;
        } else {
            let max = (self.content_height() - H).max(0.0);
            self.scroll = (self.scroll - notches * 48.0).clamp(0.0, max);
        }
        self.invalidate();
    }

    /// An edit box changed (EN_CHANGE), typed by the user.
    fn edited(&mut self, e: Ed) {
        match e {
            Ed::Colour => {
                let colour = self.text(Ed::Colour).trim().to_uppercase();
                let candidate = Config { color: colour.clone(), ..Config::default() };
                self.colour_bad = candidate.rgb().is_err();
                if !self.colour_bad && colour != self.view.config.color {
                    self.set(|c| c.color = colour);
                }
                self.invalidate();
            }
            Ed::Seconds => {
                if let Ok(s) = self.text(Ed::Seconds).trim().trim_end_matches('s').trim().parse::<f64>()
                    && s.is_finite()
                {
                    self.shift_ms = (s * 1000.0).round() as i64;
                    self.invalidate();
                }
            }
            Ed::Editor => self.invalidate(), // the ♪ marker follows the text
        }
    }

    /// `(raw_name, display_label, selected)` for the model dropdown, keeping a custom config value if unlisted.
    fn model_choices(&self) -> Vec<(String, String, bool)> {
        let ExtractorModels::Ready(models) = &self.view.extractor_models else {
            return Vec::new();
        };
        let current = &self.view.config.lyric_extractor_model;
        let mut out = Vec::with_capacity(models.len() + 1);
        if !models.iter().any(|m| m.name == *current) {
            out.push((current.clone(), current.clone(), true));
        }
        for m in models {
            let label = if m.cached { self.lang.f(S::ModelCached, &[&m.name]) } else { m.name.clone() };
            out.push((m.name.clone(), label, m.name == *current));
        }
        out
    }

    fn chose(&mut self, ch: Ch, index: usize) {
        match ch {
            Ch::Theme => self.set(|c| c.theme = [Theme::System, Theme::Dark, Theme::Light][index]),
            Ch::Language => self.set(|c| c.language = [config::Language::System, config::Language::ZhTw, config::Language::En][index]),
            Ch::MaxLines => self.set(|c| c.max_lines = index as u32 + 1),
            Ch::Font => {
                if let Some(f) = self.fonts_list.get(index).cloned() {
                    self.set(|c| c.font = f);
                }
            }
            Ch::ExtractorModel => {
                if let Some((name, _, _)) = self.model_choices().into_iter().nth(index) {
                    self.set(|c| c.lyric_extractor_model = name);
                }
            }
            Ch::ExtractorDevice => self.set(|c| c.lyric_extractor_device = [ExtractorDevice::Auto, ExtractorDevice::Cuda, ExtractorDevice::Cpu][index]),
        }
    }

    fn close(&mut self) -> Option<Later> {
        if self.editor_modified()
            && let Some(track) = self.view.track.clone()
        {
            return Some(Later::AskSave { track, text: self.text(Ed::Editor), close: true });
        }
        Some(Later::Close)
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        unsafe {
            for o in [self.editor_font.into(), self.edit_font.into(), self.mono_font.into(), self.field_brush.into()] {
                let _ = DeleteObject(o);
            }
        }
        if self.recording.is_some() {
            push(Input::RecordingHotkey(false));
        }
    }
}

/// The current lyrics' lines and Offset when they are Synced.
fn synced_lines(lyrics: &Option<Lyrics>) -> Option<(&[Line], i64)> {
    match lyrics {
        Some(Lyrics::Synced { lines, offset_ms }) => Some((lines, *offset_ms)),
        _ => None,
    }
}

fn mm_ss(ms: i64) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1000 % 60)
}

/// Installed font families, by their English name (else their first), sorted.
fn font_families(dwrite: &IDWriteFactory) -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let mut collection: Option<IDWriteFontCollection> = None;
        if dwrite.GetSystemFontCollection(&mut collection, false).is_err() {
            return names;
        }
        let Some(c) = collection else { return names };
        for i in 0..c.GetFontFamilyCount() {
            let Ok(strings) = c.GetFontFamily(i).and_then(|f| f.GetFamilyNames()) else { continue };
            let (mut index, mut exists) = (0u32, windows::core::BOOL(0));
            let _ = strings.FindLocaleName(w!("en-us"), &mut index, &mut exists);
            let index = if exists.as_bool() { index } else { 0 };
            let Ok(len) = strings.GetStringLength(index) else { continue };
            let mut buf = vec![0u16; len as usize + 1];
            if strings.GetString(index, &mut buf).is_ok() {
                names.push(String::from_utf16_lossy(&buf[..len as usize]));
            }
        }
    }
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// Builds one tab's items top to bottom.
struct L<'a> {
    ui: &'a Ui,
    items: Vec<Item>,
    y: f32,
    first: bool,
}

impl L<'_> {
    fn push(&mut self, r: D2D_RECT_F, id: Option<Id>, draw: Draw) {
        self.items.push(Item { rect: r, id, draw });
    }

    fn text(&mut self, r: D2D_RECT_F, s: impl Into<String>, st: St, align: Align) {
        self.push(r, None, Draw::Text(s.into(), st, align));
    }

    fn t(&self, s: S) -> &'static str {
        self.ui.t(s)
    }

    fn heading(&mut self, s: &str) {
        self.text(rect(X0, self.y, X1, self.y + 28.0), s, St::Heading, Align::Left);
        self.y += 40.0;
    }

    fn group_title(&mut self, s: &str) {
        self.y += 4.0;
        self.text(rect(X0 + 2.0, self.y, X1, self.y + 18.0), s, St::Dim, Align::Left);
        self.y += 24.0;
    }

    fn group(&mut self, rows: impl FnOnce(&mut Self)) {
        let at = self.items.len();
        self.push(rect(X0, self.y, X1, self.y), None, Draw::Panel);
        self.first = true;
        rows(self);
        self.items[at].rect.bottom = self.y;
        self.y += 12.0;
    }

    /// A row in a group: label (and hint) on the left, `controls` right-aligned (rightmost last).
    fn row(&mut self, label: &str, hint: Option<(String, St)>, controls: Vec<(f32, Option<Id>, Draw)>) {
        let h = if hint.is_some() { 58.0 } else { 46.0 };
        let (top, cy) = (self.y, self.y + h / 2.0);
        if !std::mem::take(&mut self.first) {
            self.push(rect(X0 + 1.0, top, X1 - 1.0, top + 1.0), None, Draw::Rule);
        }
        let mut x = X1 - 14.0;
        for (w, id, draw) in controls.into_iter().rev() {
            let ch = match draw {
                Draw::Toggle(_) | Draw::Chip(..) => 20.0,
                Draw::Swatch(_) => 16.0,
                _ => 28.0,
            };
            self.push(rect(x - w, cy - ch / 2.0, x, cy + ch / 2.0), id, draw);
            x -= w + 10.0;
        }
        let right = x - 2.0;
        match hint {
            Some((hint, st)) => {
                self.text(rect(X0 + 14.0, top + 9.0, right, top + 29.0), label, St::Body, Align::Left);
                self.text(rect(X0 + 14.0, top + 29.0, right, top + 48.0), hint, st, Align::Left);
            }
            None => self.text(rect(X0 + 14.0, top, right, top + h), label, St::Body, Align::Left),
        }
        self.y += h;
    }

    fn button(&self, s: &str, b: B, primary: bool, enabled: bool) -> (f32, Option<Id>, Draw) {
        (self.ui.measure(s, St::Bold) + 26.0, Some(Id::Btn(b)), Draw::Button(s.into(), primary, enabled))
    }

    fn toggle(&self, tg: Tg, on: bool) -> Vec<(f32, Option<Id>, Draw)> {
        vec![(40.0, Some(Id::Toggle(tg)), Draw::Toggle(on))]
    }

    fn choice(&self, ch: Ch, s: &str, w: f32) -> Vec<(f32, Option<Id>, Draw)> {
        vec![(w, Some(Id::Choice(ch)), Draw::Field(format!("{s}  \u{25BE}"), false))]
    }

    /// A row of buttons, left-aligned from `x`, or right-aligned ending at `X1` when `right`.
    fn buttons(&mut self, buttons: Vec<(f32, Option<Id>, Draw)>, right: bool) {
        let total: f32 = buttons.iter().map(|b| b.0 + 6.0).sum::<f32>() - 6.0;
        let mut x = if right { X1 - total } else { X0 };
        for (w, id, draw) in buttons {
            self.push(rect(x, self.y, x + w, self.y + 28.0), id, draw);
            x += w + 6.0;
        }
    }

    fn track_header(&mut self, extra: Vec<(String, bool)>) -> Option<Track> {
        let Some(track) = self.ui.view.track.clone() else {
            self.text(rect(X0, self.y, X1, self.y + 24.0), self.t(S::NoTrack), St::Dim, Align::Left);
            self.y += 36.0;
            return None;
        };
        let mut x = X0;
        let tw = self.ui.measure(&track.title, St::Bold).min(300.0) + 2.0;
        self.text(rect(x, self.y, x + tw, self.y + 24.0), track.title.clone(), St::Bold, Align::Left);
        x += tw + 10.0;
        let sub = format!("{} · {}", track.artist, mm_ss(track.duration_ms));
        let sw = self.ui.measure(&sub, St::Body).min(260.0) + 2.0;
        self.text(rect(x, self.y, x + sw, self.y + 24.0), sub, St::Dim, Align::Left);
        x += sw + 10.0;
        for (s, hi) in extra {
            let w = self.ui.measure(&s, St::Small) + 16.0;
            self.push(rect(x, self.y + 2.0, x + w, self.y + 22.0), None, Draw::Chip(s, hi));
            x += w + 8.0;
        }
        self.y += 36.0;
        Some(track)
    }

    fn general(&mut self) {
        let v = &self.ui.view;
        let c = &v.config;
        let (shown, locked, start, hide, trad) = (v.shown, v.locked, v.start_with_windows, c.hide_when_paused, c.traditional_chinese);
        self.group(|l| {
            l.row(l.t(S::ShowBar), None, l.toggle(Tg::ShowBar, shown));
            l.row(l.t(S::Locked), Some((l.t(S::LockedHint).into(), St::Dim)), l.toggle(Tg::Locked, locked));
            l.row(l.t(S::HideWhenPaused), None, l.toggle(Tg::HideWhenPaused, hide));
            l.row(l.t(S::AnyPlayer), Some((l.t(S::AnyPlayerHint).into(), St::Dim)), l.toggle(Tg::AnyPlayer, c.any_player));
            l.row(l.t(S::StartWithWindows), None, l.toggle(Tg::StartWithWindows, start));
        });
        self.group_title(self.t(S::Appearance));
        let theme = self.t(match c.theme {
            Theme::System => S::ThemeSystem,
            Theme::Dark => S::ThemeDark,
            Theme::Light => S::ThemeLight,
        });
        let language = match c.language {
            config::Language::System => self.t(S::LanguageSystem),
            config::Language::ZhTw => "繁體中文",
            config::Language::En => "English",
        };
        let (font, size, opacity, max_lines, rgb) = (c.font.clone(), c.font_size, c.background_opacity, c.max_lines, c.rgb().unwrap_or([1.0; 3]));
        let colour_bad = self.ui.colour_bad;
        self.group(|l| {
            l.row(l.t(S::Theme), None, l.choice(Ch::Theme, theme, 180.0));
            l.row(l.t(S::Language), None, l.choice(Ch::Language, language, 180.0));
            l.row(l.t(S::Traditional), Some((l.t(S::TraditionalHint).into(), St::Dim)), l.toggle(Tg::Traditional, trad));
            l.row(l.t(S::Font), None, l.choice(Ch::Font, &font, 240.0));
            let size_slider = l.ui.slider_frac(Sl::FontSize);
            l.row(l.t(S::FontSize), None, vec![(140.0, Some(Id::Slider(Sl::FontSize)), Draw::Slider(size_slider)), (44.0, None, Draw::Chip(format!("{size}"), false))]);
            let hint = colour_bad.then(|| (l.t(S::BadColour).to_string(), St::Warn));
            l.row(l.t(S::TextColour), hint, vec![(16.0, None, Draw::Swatch(rgb)), (96.0, Some(Id::Edit(Ed::Colour)), Draw::Edit)]);
            l.row(l.t(S::Opacity), None, vec![(140.0, Some(Id::Slider(Sl::Opacity)), Draw::Slider(opacity)), (44.0, None, Draw::Chip(format!("{}%", (opacity * 100.0).round()), false))]);
            l.row(l.t(S::MaxLines), Some((l.t(S::MaxLinesHint).into(), St::Dim)), l.choice(Ch::MaxLines, &max_lines.to_string(), 80.0));
        });
        self.group_title(self.t(S::Files));
        let folder = v.lyrics_folder.display().to_string();
        let netease = c.netease_lyrics;
        let extractor_set = c.lyric_extractor.is_some();
        let extractor = c.lyric_extractor.as_ref().map_or(self.t(S::NotSet).to_string(), |p| p.display().to_string());
        let model_label = match &v.extractor_models {
            ExtractorModels::Ready(models) if models.iter().any(|m| m.name == c.lyric_extractor_model && m.cached) => {
                self.ui.lang.f(S::ModelCached, &[&c.lyric_extractor_model])
            }
            _ => c.lyric_extractor_model.clone(),
        };
        let model_hint = match &v.extractor_models {
            ExtractorModels::Loading => Some((self.t(S::ModelsLoading).into(), St::Dim)),
            ExtractorModels::Unavailable => Some((self.t(S::ModelsUnavailable).into(), St::Dim)),
            ExtractorModels::Ready(_) => Some((self.t(S::ExtractorModelHint).into(), St::Dim)),
        };
        let device_label = match c.lyric_extractor_device {
            ExtractorDevice::Auto => self.t(S::DeviceAuto),
            ExtractorDevice::Cuda => self.t(S::DeviceCuda),
            ExtractorDevice::Cpu => self.t(S::DeviceCpu),
        };
        self.group(|l| {
            let change = l.button(l.t(S::Change), B::LyricsFolder, false, true);
            l.row(l.t(S::LyricsFolder), None, vec![(300.0, None, Draw::Text(folder, St::Mono, Align::Right)), change]);
            l.row(l.t(S::NetEaseLyrics), Some((l.t(S::NetEaseLyricsHint).into(), St::Dim)), l.toggle(Tg::NetEase, netease));
            let open = l.button(l.t(S::Open), B::OpenConfig, false, true);
            l.row(l.t(S::ConfigFile), Some((l.t(S::ConfigHint).into(), St::Dim)), vec![open]);
        });
        self.group_title(self.t(S::Extractor));
        self.group(|l| {
            let choose = l.button(l.t(S::Choose), B::Extractor, false, true);
            if extractor_set {
                let clear = l.button(l.t(S::Clear), B::ClearExtractor, false, true);
                l.row(l.t(S::Extractor), None, vec![(230.0, None, Draw::Text(extractor, St::Mono, Align::Right)), clear, choose]);
                l.row(l.t(S::ExtractorModel), model_hint, l.choice(Ch::ExtractorModel, &model_label, 220.0));
                l.row(l.t(S::ExtractorDevice), None, l.choice(Ch::ExtractorDevice, device_label, 220.0));
            } else {
                l.row(l.t(S::Extractor), None, vec![(300.0, None, Draw::Text(extractor, St::Mono, Align::Right)), choose]);
            }
        });
        let check_updates = c.check_updates;
        self.group_title(self.t(S::Updates));
        self.group(|l| {
            l.row(l.t(S::CheckUpdates), Some((l.t(S::CheckUpdatesHint).into(), St::Dim)), l.toggle(Tg::CheckUpdates, check_updates));
            l.update_status_row(false);
        });
    }

    fn update_status_row(&mut self, with_github: bool) {
        let ver = env!("CARGO_PKG_VERSION");
        let (label, hint, action) = match &self.ui.view.update_status {
            UpdateStatus::Idle => (
                self.ui.lang.f(S::CurrentVersion, &[&ver]),
                None,
                self.button(self.t(S::CheckNow), B::CheckUpdates, false, true),
            ),
            UpdateStatus::Checking => (
                self.ui.lang.f(S::CurrentVersion, &[&ver]),
                Some((self.t(S::UpdateChecking).into(), St::Dim)),
                self.button(self.t(S::CheckNow), B::CheckUpdates, false, false),
            ),
            UpdateStatus::UpToDate => (
                self.ui.lang.f(S::UpdateUpToDate, &[&ver]),
                None,
                self.button(self.t(S::CheckNow), B::CheckUpdates, false, true),
            ),
            UpdateStatus::Available(rel) => (
                self.ui.lang.f(S::UpdateAvailable, &[&rel.version, &ver]),
                None,
                self.button(self.t(S::UpdateNow), B::InstallUpdate, true, true),
            ),
            UpdateStatus::Updating(target) => (
                self.ui.lang.f(S::UpdateDownloading, &[target]),
                None,
                self.button(self.t(S::UpdateNow), B::InstallUpdate, true, false),
            ),
            UpdateStatus::Updated(target) => (
                self.ui.lang.f(S::UpdateReady, &[target]),
                None,
                self.button(self.t(S::RestartNow), B::RestartApp, true, true),
            ),
            UpdateStatus::Failed(err) => (
                self.ui.lang.f(S::CurrentVersion, &[&ver]),
                Some((self.ui.lang.f(S::UpdateFailed, &[err]), St::Warn)),
                self.button(self.t(S::CheckNow), B::CheckUpdates, false, true),
            ),
        };
        let mut controls = Vec::new();
        if with_github {
            controls.push(self.button(self.t(S::OpenGitHub), B::OpenGitHub, false, true));
        }
        controls.push(action);
        self.row(&label, hint, controls);
    }

    /// A multi-line wrapped paragraph inside a group panel.
    fn para(&mut self, heading: Option<&str>, body: &str, body_style: St) {
        if !std::mem::take(&mut self.first) {
            self.push(rect(X0 + 1.0, self.y, X1 - 1.0, self.y + 1.0), None, Draw::Rule);
        }
        let left = X0 + 14.0;
        let right = X1 - 14.0;
        let max_w = right - left;
        self.y += 12.0;
        if let Some(h) = heading {
            self.text(rect(left, self.y, right, self.y + 20.0), h, St::Bold, Align::Left);
            self.y += 24.0;
        }
        let h = self.ui.measure_wrapped(body, body_style, max_w).max(18.0);
        self.text(rect(left, self.y, right, self.y + h + 2.0), body, body_style, Align::Left);
        self.y += h + 14.0;
    }

    fn help(&mut self) {
        self.group_title(self.t(S::HelpQuickStartTitle));
        self.group(|l| {
            l.para(Some(l.t(S::HelpAutoShowTitle)), l.t(S::HelpAutoShowBody), St::WrapDim);
            l.para(Some(l.t(S::HelpMoveResizeTitle)), l.t(S::HelpMoveResizeBody), St::WrapDim);
            l.para(Some(l.t(S::HelpSettingsHotkeysTitle)), l.t(S::HelpSettingsHotkeysBody), St::WrapDim);
        });
        self.group_title(self.t(S::HelpToolsTitle));
        self.group(|l| {
            l.para(Some(l.t(S::HelpSourcesTitle)), l.t(S::HelpSourcesBody), St::WrapDim);
            l.para(Some(l.t(S::HelpEditingTitle)), l.t(S::HelpEditingBody), St::WrapDim);
            l.para(Some(l.t(S::HelpTapSyncTitle)), l.t(S::HelpTapSyncBody), St::WrapDim);
            l.para(Some(l.t(S::HelpExtractorTitle)), l.t(S::HelpExtractorBody), St::WrapDim);
        });
        self.group_title(self.t(S::HelpFaqTitle));
        self.group(|l| {
            l.para(Some(l.t(S::HelpFaqMpoQ)), l.t(S::HelpFaqMpoA), St::WrapDim);
            l.para(Some(l.t(S::HelpFaqSpotifyQ)), l.t(S::HelpFaqSpotifyA), St::WrapDim);
        });
        self.group_title(self.t(S::HelpAboutTitle));
        self.group(|l| l.update_status_row(true));
    }

    fn edit_lyrics(&mut self) {
        let v = &self.ui.view;
        let source = match (&v.lyrics, v.source) {
            (None, _) => Some(self.t(S::SourceNone).to_string()),
            (Some(_), s) => s.map(String::from),
        };
        let can_generate = v.can_generate;
        if self.track_header(source.into_iter().map(|s| (s, true)).collect()).is_none() {
            return;
        }
        let mut left = vec![self.button(self.t(S::NextCandidate), B::NextCandidate, false, true), self.button(self.t(S::SearchWeb), B::SearchWeb, false, true)];
        if let Some(enabled) = can_generate {
            left.push(self.button(self.t(S::Generate), B::Generate, false, enabled));
        }
        self.buttons(left, false);
        let right = vec![self.button(self.t(S::Revert), B::Revert, false, true), self.button(self.t(S::Save), B::Save, true, true)];
        self.buttons(right, true);
        self.y += 38.0;
        let top = self.y;
        self.push(rect(X0, top, X1, top + EDITOR_H), None, Draw::FieldBox);
        self.push(rect(X0 + 22.0, top + 6.0, X1 - 2.0, top + EDITOR_H - 6.0), Some(Id::Edit(Ed::Editor)), Draw::Edit);
        if let Some(y) = self.sung_line_y() {
            let y = top + 6.0 + y;
            if y >= top && y + 18.0 <= top + EDITOR_H {
                self.text(rect(X0 + 4.0, y, X0 + 22.0, y + 18.0), "\u{266A}", St::Hi, Align::Center);
            }
        }
        self.y += EDITOR_H + 8.0;
        match &self.ui.edit_error {
            Some(e) => self.text(rect(X0 + 2.0, self.y, X1, self.y + 18.0), e.clone(), St::Warn, Align::Left),
            None => self.text(rect(X0 + 2.0, self.y, X1, self.y + 18.0), self.t(S::EditHint), St::Dim, Align::Left),
        }
        self.y += 24.0;
    }

    /// Where the line being sung sits in the editor (DIPs from its top): the editor's line whose
    /// first time is that line's time.
    fn sung_line_y(&self) -> Option<f32> {
        let (lines, _) = synced_lines(&self.ui.view.lyrics)?;
        let time = lines.get(self.ui.view.sung?)?.time_ms;
        let text = self.ui.text(Ed::Editor);
        let n = text.lines().position(|l| lrc::parse(l).first().is_some_and(|p| p.time_ms == time))?;
        let editor = self.ui.edit(Ed::Editor);
        unsafe {
            let index = SendMessageW(editor, EM_LINEINDEX, Some(WPARAM(n)), None).0;
            let pos = SendMessageW(editor, EM_POSFROMCHAR, Some(WPARAM(index as usize)), None).0;
            if pos == -1 {
                return None;
            }
            Some((pos >> 16 & 0xFFFF) as i16 as f32 / self.ui.scale())
        }
    }

    fn timing(&mut self) {
        let v = &self.ui.view;
        let Some(track) = v.track.clone() else {
            self.track_header(vec![]);
            return;
        };
        let Some((lines, offset)) = synced_lines(&v.lyrics) else {
            self.track_header(vec![]);
            self.text(rect(X0, self.y, X1, self.y + 24.0), self.t(S::NoSynced), St::Dim, Align::Left);
            self.y += 30.0;
            return;
        };
        // header: title, then the whole-track Offset control
        let tw = self.ui.measure(&track.title, St::Bold).min(320.0) + 2.0;
        self.text(rect(X0, self.y, X0 + tw, self.y + 28.0), track.title.clone(), St::Bold, Align::Left);
        let mut x = X0 + tw + 14.0;
        let label = self.t(S::WholeOffset);
        let lw = self.ui.measure(label, St::Body) + 4.0;
        self.text(rect(x, self.y, x + lw, self.y + 28.0), label, St::Dim, Align::Left);
        x += lw + 8.0;
        for (w, id, draw) in [
            self.button("\u{2212}0.5", B::Offset(-500), false, true),
            (64.0, None, Draw::Chip(format!("{:+.1} s", offset as f64 / 1000.0), true)),
            self.button("+0.5", B::Offset(500), false, true),
        ] {
            let h = if matches!(draw, Draw::Chip(..)) { 20.0 } else { 28.0 };
            self.push(rect(x, self.y + 14.0 - h / 2.0, x + w, self.y + 14.0 + h / 2.0), id, draw);
            x += w + 6.0;
        }
        self.y += 40.0;

        let (sel, shift) = (self.ui.sel.map(|(a, b)| (a.min(b), a.max(b))), self.ui.shift_ms);
        let adjusted = match sel {
            Some((a, z)) if shift != 0 => crate::core::shift_range(lines, a..=z, shift),
            _ => lines.to_vec(),
        };
        let top = self.y;
        self.push(rect(X0, top, X1, top + LIST_H), None, Draw::FieldBox);
        let cols = [X0 + 10.0, X0 + 36.0, X0 + 120.0, X0 + 204.0];
        let head = [self.t(S::Original), self.t(S::Adjusted), self.t(S::Lyric)];
        for (i, s) in head.into_iter().enumerate() {
            self.text(rect(cols[i + 1], top, cols[i + 1] + 200.0, top + LIST_ROW), s, St::Dim, Align::Left);
        }
        let visible = ((LIST_H - LIST_ROW) / LIST_ROW) as usize;
        for (i, line) in lines.iter().enumerate().skip(self.ui.list_top).take(visible) {
            let y = top + LIST_ROW * (1 + i - self.ui.list_top) as f32;
            let r = rect(X0 + 1.0, y, X1 - 1.0, y + LIST_ROW);
            let selected = sel.is_some_and(|(a, z)| (a..=z).contains(&i));
            if selected {
                self.push(r, None, Draw::Selected);
            }
            self.push(r, Some(Id::Line(i)), Draw::Text(String::new(), St::Body, Align::Left)); // the row's hit area
            let row = |l: f32, w: f32| rect(l, y, l + w, y + LIST_ROW);
            self.text(row(cols[0], 22.0), if selected { "\u{2611}" } else { "\u{2610}" }, St::Body, Align::Left);
            self.text(row(cols[1], 80.0), lrc::format_time(line.time_ms), St::Mono, Align::Left);
            let moved = adjusted[i].time_ms != line.time_ms;
            self.text(row(cols[2], 80.0), lrc::format_time(adjusted[i].time_ms), if moved { St::MonoHi } else { St::Mono }, Align::Left);
            let text = if self.ui.view.sung == Some(i) { format!("\u{266A} {}", line.text) } else { line.text.clone() };
            self.text(row(cols[3], X1 - cols[3] - 10.0), text, St::Body, Align::Left);
        }
        self.y += LIST_H + 10.0;

        let n = sel.map_or(0, |(a, z)| z - a + 1);
        let label = self.ui.lang.f(S::Selected, &[&n]);
        let lw = self.ui.measure(&label, St::Body) + 6.0;
        self.text(rect(X0, self.y, X0 + lw, self.y + 28.0), label, St::Dim, Align::Left);
        let mut x = X0 + lw + 4.0;
        let some = sel.is_some();
        let shifts = [
            self.button("\u{2212}0.5", B::Shift(-500), false, some),
            self.button("\u{2212}0.1", B::Shift(-100), false, some),
            (80.0, Some(Id::Edit(Ed::Seconds)), Draw::Edit),
            self.button("+0.1", B::Shift(100), false, some),
            self.button("+0.5", B::Shift(500), false, some),
        ];
        for (w, id, draw) in shifts {
            self.push(rect(x, self.y, x + w, self.y + 28.0), id, draw);
            x += w + 6.0;
        }
        let right = vec![self.button(self.t(S::Cancel), B::Cancel, false, shift != 0), self.button(self.t(S::Apply), B::Apply, true, some && shift != 0)];
        self.buttons(right, true);
        self.y += 36.0;
        self.text(rect(X0 + 2.0, self.y, X1, self.y + 18.0), self.t(S::TimingHint), St::Dim, Align::Left);
        self.y += 24.0;
    }

    fn tap_sync(&mut self) {
        let v = &self.ui.view;
        let hk = &v.config.hotkeys;
        let with_key = |s: &str, combo: &str| if combo.is_empty() { s.to_string() } else { format!("{s}   {combo}") };
        let (undo, tap, toggle) = (with_key(self.t(S::Undo), &hk.tap_undo), with_key(self.t(S::TapLine), &hk.tap_next), with_key(self.t(S::StartTap), &hk.tap_sync));
        let lines: Vec<Line> = match &v.lyrics {
            Some(Lyrics::Synced { lines, .. }) => lines.clone(),
            Some(Lyrics::Plain(t)) => t.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| Line { time_ms: 0, text: l.into() }).collect(),
            None => vec![],
        };
        let taps = v.taps.clone();
        let (undo_rewinds, from_start) = (v.config.tap_undo_rewinds, v.config.tap_sync_from_start);
        let progress = taps.as_ref().map(|t| format!("{} / {}", t.len(), lines.len()));
        if self.track_header(progress.into_iter().map(|p| (p, false)).collect()).is_none() {
            return;
        }
        match taps {
            Some(taps) => {
                self.push(rect(X0, self.y, X1, self.y + 4.0), None, Draw::Progress(taps.len() as f32 / lines.len().max(1) as f32));
                self.y += 16.0;
                let top = self.y;
                self.push(rect(X0, top, X1, top + 130.0), None, Draw::Panel);
                let n = taps.len();
                if let (Some(prev), Some(&at)) = (n.checked_sub(1).and_then(|i| lines.get(i)), taps.last()) {
                    self.text(rect(X0, top + 16.0, X1, top + 38.0), format!("{}    {}", prev.text, lrc::format_time(at)), St::Dim, Align::Center);
                }
                if let Some(next) = lines.get(n) {
                    self.text(rect(X0 + 10.0, top + 44.0, X1 - 10.0, top + 84.0), format!("\u{25B6} {}", next.text), St::Big, Align::Center);
                }
                if let Some(after) = lines.get(n + 1) {
                    self.text(rect(X0, top + 92.0, X1, top + 114.0), after.text.clone(), St::Dim, Align::Center);
                }
                self.y += 142.0;
                let buttons = vec![self.button(&undo, B::Undo, false, n > 0), self.button(&tap, B::TapLine, true, true), self.button(self.t(S::Leave), B::Leave, false, true)];
                let total: f32 = buttons.iter().map(|b| b.0 + 10.0).sum::<f32>() - 10.0;
                let mut x = (X0 + X1 - total) / 2.0;
                for (w, id, draw) in buttons {
                    self.push(rect(x, self.y, x + w, self.y + 34.0), id, draw);
                    x += w + 10.0;
                }
                self.y += 48.0;
            }
            None if lines.is_empty() => {
                self.text(rect(X0, self.y, X1, self.y + 24.0), self.t(S::TapNeedsLyrics), St::Dim, Align::Left);
                self.y += 36.0;
            }
            None => {
                let start = vec![self.button(&toggle, B::StartTap, true, true)];
                self.buttons(start, false);
                self.y += 44.0;
            }
        }
        self.group(|l| {
            l.row(l.t(S::TapUndoRewinds), Some((l.t(S::TapUndoRewindsHint).into(), St::Dim)), l.toggle(Tg::TapUndoRewinds, undo_rewinds));
            l.row(l.t(S::TapFromStart), Some((l.t(S::TapFromStartHint).into(), St::Dim)), l.toggle(Tg::TapFromStart, from_start));
        });
        self.text(rect(X0 + 2.0, self.y, X1, self.y + 18.0), self.t(S::TapHint), St::Dim, Align::Left);
        self.y += 24.0;
    }

    fn hotkeys(&mut self) {
        let all: Vec<String> = self.ui.view.config.hotkeys.all().map(String::from).to_vec();
        let rows = |l: &mut Self, range: std::ops::Range<usize>| {
            for i in range {
                let recording = l.ui.recording == Some(i);
                let shown = if recording {
                    l.t(S::HkRecording).to_string()
                } else if all[i].is_empty() {
                    l.t(S::HkOff).to_string()
                } else {
                    all[i].clone()
                };
                let warning = match &l.ui.view.hotkey_problem {
                    Some((at, HotkeyProblem::Taken(c))) if *at == i => Some(l.ui.lang.f(S::HkTaken, &[c])),
                    Some((at, HotkeyProblem::Duplicate(c, other))) if *at == i => Some(l.ui.lang.f(S::HkDuplicate, &[c, &l.t(HOTKEY_LABELS[*other])])),
                    _ => None,
                };
                let controls = vec![(170.0, Some(Id::Hotkey(i)), Draw::Field(shown, recording)), (32.0, Some(Id::ClearHotkey(i)), Draw::Button("\u{2715}".into(), false, true))];
                l.row(l.t(HOTKEY_LABELS[i]), warning.map(|w| (w, St::Warn)), controls);
            }
        };
        self.group(|l| rows(l, 0..5));
        self.group_title(self.t(S::TabTapSync));
        self.group(|l| rows(l, 5..8));
        let reset = vec![self.button(self.t(S::HkReset), B::ResetHotkeys, false, true)];
        self.buttons(reset, true);
        self.y += 36.0;
    }
}

/// Runs what had to wait until the window's state was released.
fn run(later: Option<Later>) {
    let Some(later) = later else { return };
    let hwnd = UI.with_borrow(|ui| ui.as_ref().map(|u| u.hwnd));
    let Some(hwnd) = hwnd else { return };
    match later {
        Later::Menu(ch, items) => {
            let chosen = unsafe {
                let Ok(menu) = CreatePopupMenu() else { return };
                for (i, (s, checked)) in items.iter().enumerate() {
                    let wide: Vec<u16> = s.encode_utf16().chain([0]).collect();
                    let _ = AppendMenuW(menu, MF_STRING | if *checked { MF_CHECKED } else { Default::default() }, i + 1, PCWSTR(wide.as_ptr()));
                }
                let mut at = POINT::default();
                let _ = GetCursorPos(&mut at);
                let chosen = TrackPopupMenu(menu, TPM_RETURNCMD, at.x, at.y, None, hwnd, None).0 as usize;
                let _ = DestroyMenu(menu);
                chosen
            };
            if chosen > 0 {
                UI.with_borrow_mut(|ui| ui.as_mut().map(|u| u.chose(ch, chosen - 1)));
            }
        }
        Later::PickExtractor => {
            let start = UI.with_borrow(|ui| ui.as_ref().and_then(|u| u.view.config.lyric_extractor.clone()));
            if let Some(path) = bar::pick_file(hwnd, start.as_deref()) {
                UI.with_borrow_mut(|ui| ui.as_mut().map(|u| u.set(|c| c.lyric_extractor = Some(path))));
            }
        }
        Later::AskSave { track, text, close } => {
            let lang = UI.with_borrow(|ui| ui.as_ref().map(|u| u.lang)).unwrap_or(Lang::En);
            if bar::ask(&lang.f(S::AskSaveEdits, &[&track.title])) {
                match lrc::check(&text) {
                    Ok(()) => push(Input::SaveLyrics(track, text)),
                    Err((n, line)) => bar::tell(&lang.f(S::BadLine, &[&n, &line])),
                }
            }
            if close {
                run(Some(Later::Close));
            }
        }
        Later::Close => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            drop(UI.take());
        }
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_CTLCOLOREDIT {
        let (fg, bg, brush) = EDIT_COLOURS.get();
        let hdc = HDC(wparam.0 as _);
        unsafe {
            SetTextColor(hdc, fg);
            SetBkColor(hdc, bg);
        }
        return LRESULT(brush.0 as isize);
    }
    let handled = UI.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else { return None }; // re-entered from a call below
        let ui = guard.as_mut().filter(|u| u.hwnd == hwnd)?;
        let (result, later) = match msg {
            WM_PAINT => {
                ui.paint();
                (0, None)
            }
            WM_ERASEBKGND => (1, None),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (x, y) = ui.point(lparam);
                (0, ui.mouse_down(x, y, msg == WM_LBUTTONDBLCLK))
            }
            WM_MOUSEMOVE => {
                match ui.dragging {
                    Some(Drag::Slider(s)) => {
                        let (x, _) = ui.point(lparam);
                        if let Some(r) = ui.layout().into_iter().find(|i| i.id == Some(Id::Slider(s))).map(|i| i.rect) {
                            ui.slide(s, (x - r.left) / (r.right - r.left));
                        }
                    }
                    Some(Drag::Scrollbar { offset }) => {
                        let (_, y) = ui.point(lparam);
                        let content_h = ui.content_height();
                        ui.scroll = scroll_from_thumb_top(content_h, H, y - offset);
                        ui.invalidate();
                    }
                    None => {}
                }
                (0, None)
            }
            WM_LBUTTONUP => {
                if ui.dragging.take().is_some() {
                    let _ = unsafe { ReleaseCapture() };
                    ui.invalidate();
                }
                (0, None)
            }
            WM_CAPTURECHANGED => {
                if ui.dragging.take().is_some() {
                    ui.invalidate();
                }
                (0, None)
            }
            WM_MOUSEWHEEL => {
                let mut p = POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: (lparam.0 >> 16 & 0xFFFF) as i16 as i32 };
                unsafe {
                    let _ = ScreenToClient(hwnd, &mut p);
                }
                let s = ui.scale();
                ui.wheel(p.x as f32 / s, p.y as f32 / s, (wparam.0 >> 16) as i16 as f32 / 120.0);
                (0, None)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN if ui.recording.is_some() || msg == WM_KEYDOWN => (0, ui.key(wparam.0 as u32)),
            WM_CHAR if ui.recording.is_some() => (0, None),
            WM_COMMAND => {
                const EN_CHANGE: usize = 0x0300;
                const EN_VSCROLL: usize = 0x0602;
                let (id, code) = (wparam.0 & 0xFFFF, wparam.0 >> 16);
                let e = [Ed::Editor, Ed::Seconds, Ed::Colour].get(id.wrapping_sub(1)).copied();
                match (e, code) {
                    (Some(e), EN_CHANGE) => ui.edited(e),
                    (Some(Ed::Editor), EN_VSCROLL) => ui.invalidate(),
                    _ => {}
                }
                (0, None)
            }
            WM_SETTINGCHANGE => {
                ui.apply_theme(); // follows Windows' light/dark switch live
                (0, None)
            }
            WM_DPICHANGED => {
                let r = unsafe { *(lparam.0 as *const RECT) };
                ui.fit_to_dpi(Some(r));
                ui.invalidate();
                (0, None)
            }
            WM_CLOSE => (0, ui.close()),
            _ => return None,
        };
        Some((result, later))
    });
    match handled {
        Some((result, later)) => {
            run(later);
            LRESULT(result)
        }
        None => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// `(max_scroll, thumb_h, travel)` for the vertical scrollbar, or `None` when content fits.
fn scrollbar_geometry(content_h: f32, viewport_h: f32) -> Option<(f32, f32, f32)> {
    let max_scroll = content_h - viewport_h;
    if max_scroll <= 1.0 {
        return None;
    }
    let track = SCROLL_BOTTOM - SCROLL_TOP;
    let thumb_h = (track * (viewport_h / content_h)).clamp(SCROLL_MIN_THUMB, track);
    let travel = (track - thumb_h).max(0.0);
    Some((max_scroll, thumb_h, travel))
}

/// Vertical scrollbar thumb `(top, bottom)` in DIPs, or `None` when the content fits in the viewport.
fn scrollbar_metrics(content_h: f32, viewport_h: f32, scroll: f32) -> Option<(f32, f32)> {
    let (max_scroll, thumb_h, travel) = scrollbar_geometry(content_h, viewport_h)?;
    let frac = (scroll / max_scroll).clamp(0.0, 1.0);
    let top = SCROLL_TOP + frac * travel;
    Some((top, top + thumb_h))
}

/// Converts a dragged scrollbar thumb `top` (in DIPs) back into a clamped scroll offset.
fn scroll_from_thumb_top(content_h: f32, viewport_h: f32, thumb_top: f32) -> f32 {
    let Some((max_scroll, _, travel)) = scrollbar_geometry(content_h, viewport_h) else {
        return 0.0;
    };
    if travel <= 0.0 {
        return 0.0;
    }
    let frac = ((thumb_top - SCROLL_TOP) / travel).clamp(0.0, 1.0);
    frac * max_scroll
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollbar_hidden_when_content_fits() {
        assert_eq!(scrollbar_metrics(400.0, H, 0.0), None);
        assert_eq!(scrollbar_metrics(H, H, 0.0), None);
    }

    #[test]
    fn scrollbar_thumb_tracks_scroll_and_round_trips() {
        let content_h = 1120.0;
        let (top0, bot0) = scrollbar_metrics(content_h, H, 0.0).unwrap();
        assert_eq!(top0, SCROLL_TOP);
        assert!(bot0 > top0 + SCROLL_MIN_THUMB);

        let max_scroll = content_h - H;
        let (top_end, bot_end) = scrollbar_metrics(content_h, H, max_scroll).unwrap();
        assert!((bot_end - SCROLL_BOTTOM).abs() < 0.01);
        assert!(top_end > top0);

        let mid = max_scroll * 0.4;
        let (top_mid, _) = scrollbar_metrics(content_h, H, mid).unwrap();
        assert!((scroll_from_thumb_top(content_h, H, top_mid) - mid).abs() < 0.01);
        assert_eq!(scroll_from_thumb_top(content_h, H, -100.0), 0.0);
        assert!((scroll_from_thumb_top(content_h, H, 9999.0) - max_scroll).abs() < 0.01);
    }
}
