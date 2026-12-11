//! Painting: draws the laid-out items with Direct2D and moves the native edit boxes into place.

use super::controls::{Align, Drag, Draw, Ed, Id, Item, St, rect};
use super::scrollbar::scrollbar_metrics;
use super::{H, NAV_W, SCROLL_DRAW_LEFT, SCROLL_DRAW_RIGHT, Ui, W};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, HDC, PAINTSTRUCT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow,
};
use windows::core::Result;
use windows_numerics::Vector2;

impl Ui {
    pub(super) fn paint(&mut self) {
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
}
