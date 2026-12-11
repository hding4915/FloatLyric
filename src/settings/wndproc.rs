//! The Settings Window's window procedure: routes Win32 messages to `Ui`.

use super::controls::{Drag, Ed, Id};
use super::later::run;
use super::scrollbar::scroll_from_thumb_top;
use super::{EDIT_COLOURS, H, UI};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HDC, ScreenToClient, SetBkColor, SetTextColor};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT,
    WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETTINGCHANGE, WM_SYSKEYDOWN,
};

pub(super) extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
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
