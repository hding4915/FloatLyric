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
use crate::config::Config;
use crate::core::Track;
use crate::i18n::{Lang, S};
use crate::lrc::{Line, Lyrics};
use std::cell::RefCell;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_IGNORE, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, DEFAULT_CHARSET, DeleteObject, HBRUSH,
    HFONT, InvalidateRect, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{EM_GETMODIFY, EM_LIMITTEXT, EM_SETMODIFY, EM_SETSEL};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, GetKeyState};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_NOHIDESEL,
    ES_WANTRETURN, GetWindowTextLengthW, GetWindowTextW, HMENU, IDC_ARROW, IsChild, IsIconic,
    LoadCursorW, MSG, RegisterClassW, SPI_GETWORKAREA, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW, SetForegroundWindow,
    SetWindowPos, SetWindowTextW, ShowWindow, SystemParametersInfoW, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_KEYDOWN, WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_EX_NOPARENTNOTIFY,
    WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VSCROLL,
};
use windows::core::{PCWSTR, Result, w};

mod controls;
mod fonts;
mod input;
mod later;
mod layout;
mod paint;
mod scrollbar;
mod theme;
mod view;
mod wndproc;

use controls::{Drag, Ed, Id};
use fonts::Fonts;
use later::{Later, run};
use wndproc::wndproc;

pub use view::{ExtractorModel, ExtractorModels, HOTKEY_LABELS, HotkeyProblem, View};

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
