//! Modal things (popup menus, the file picker, the save-or-discard question) pump messages back
//! into the window, so they run after its state is released.

use super::controls::Ch;
use super::{UI, push};
use crate::bar::{self, Input};
use crate::core::Track;
use crate::i18n::{Lang, S};
use crate::lrc::{self};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, DestroyWindow, GetCursorPos, MF_CHECKED, MF_STRING,
    TPM_RETURNCMD, TrackPopupMenu,
};
use windows::core::PCWSTR;

/// Things that pump messages; run with the window's state released.
pub(super) enum Later {
    Menu(Ch, Vec<(String, bool)>),
    PickExtractor,
    AskSave { track: Track, text: String, close: bool },
    Close,
}

/// Runs what had to wait until the window's state was released.
pub(super) fn run(later: Option<Later>) {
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
