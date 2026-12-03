//! The Lyric Bar: a one-line, always-on-top, layered Win32 window. Text is drawn with
//! Direct2D + DirectWrite into a per-pixel-alpha bitmap (ADR 0001); DirectWrite's system
//! font fallback covers CJK, so no fonts are bundled. Manual QA only (spec #1, Testing Decisions).

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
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
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, RegisterClassW,
    SPI_GETWORKAREA, SW_HIDE, SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ShowWindow,
    SystemParametersInfoW, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{Result, w};
use windows_numerics::Vector2;

const FONT_SIZE: f32 = 28.0; // DIPs
const PAD_X: f32 = 16.0;
const PAD_Y: f32 = 6.0;
const CORNER: f32 = 8.0;
const BOTTOM_GAP: f32 = 48.0; // above the taskbar

pub struct LyricBar {
    hwnd: HWND,
    dwrite: IDWriteFactory,
    format: IDWriteTextFormat,
    target: ID2D1DCRenderTarget,
}

impl LyricBar {
    pub fn new() -> Result<Self> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(None)?;
            let class = w!("FloatLyricBar");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: class, ..Default::default() });
            // WS_EX_TRANSPARENT: starts Locked (clicks pass through); Unlocked/drag is #6.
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

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // Segoe UI has no CJK glyphs; DirectWrite's system fallback picks a CJK font per run.
            let format = dwrite.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                FONT_SIZE,
                w!(""),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let ellipsis = dwrite.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &ellipsis)?;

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
            Ok(Self { hwnd, dwrite, format, target })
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
                let bg = self.target.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.55 }, None)?;
                let fg = self.target.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)?;
                self.target.BeginDraw();
                self.target.Clear(Some(&D2D1_COLOR_F::default()));
                let rect = D2D_RECT_F { left: 0.0, top: 0.0, right: w_dip, bottom: h_dip };
                self.target.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: CORNER, radiusY: CORNER }, &bg);
                self.target.DrawTextLayout(Vector2 { x: PAD_X, y: PAD_Y }, &layout, &fg, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                self.target.EndDraw(None, None)?;

                let pos = POINT {
                    x: (work.left + work.right - size.cx) / 2,
                    y: work.bottom - size.cy - (BOTTOM_GAP * scale) as i32,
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

/// Handles pending window messages without blocking; the main loop calls it every tick.
pub fn pump_messages() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
