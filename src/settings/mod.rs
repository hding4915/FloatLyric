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
use crate::i18n::{Lang, S};
use crate::lrc::{Line, Lyrics};
use std::cell::RefCell;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::ID2D1DCRenderTarget;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows::Win32::Graphics::Gdi::{HBRUSH, HFONT};
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    IsChild, IsIconic, MSG, SW_RESTORE, SW_SHOW, SendMessageW, SetForegroundWindow, ShowWindow,
    WM_KEYDOWN,
};

mod controls;
mod fonts;
mod input;
mod later;
mod layout;
mod paint;
mod scrollbar;
mod theme;
mod view;
mod window;
mod wndproc;

use controls::{Drag, Id};
use fonts::Fonts;
use later::run;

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

/// The current lyrics' lines and Offset when they are Synced.
fn synced_lines(lyrics: &Option<Lyrics>) -> Option<(&[Line], i64)> {
    match lyrics {
        Some(Lyrics::Synced { lines, offset_ms }) => Some((lines, *offset_ms)),
        _ => None,
    }
}
