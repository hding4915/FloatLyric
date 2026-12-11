//! The two palettes (style A dark, style B light) and picking one: from the config, or Windows' app mode.

use super::{EDIT_COLOURS, Ui};
use crate::config::Theme;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, InvalidateRect};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::core::w;

pub(super) struct Palette {
    pub(super) bg: [f32; 4],
    pub(super) nav: [f32; 4],
    pub(super) panel: [f32; 4],
    pub(super) line: [f32; 4],
    pub(super) fg: [f32; 4],
    pub(super) dim: [f32; 4],
    pub(super) hi: [f32; 4],
    pub(super) on_hi: [f32; 4],
    pub(super) field: [f32; 4],
    pub(super) button: [f32; 4],
    pub(super) selected: [f32; 4],
    pub(super) hi_soft: [f32; 4],
    pub(super) warn: [f32; 4],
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

impl Ui {
    /// Picks the palette (config, or Windows' app mode) and themes the title bar and edit boxes.
    pub(super) fn apply_theme(&mut self) {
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

    pub(super) fn pal(&self) -> &'static Palette {
        if self.dark { &DARK } else { &LIGHT }
    }
}
