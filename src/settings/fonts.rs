//! DirectWrite text formats for each text style, measuring text, and listing installed fonts.

use super::Ui;
use super::controls::St;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
    IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
};
use windows::core::{PCWSTR, Result, w};

pub(super) struct Fonts {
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
    pub(super) fn new(dwrite: &IDWriteFactory) -> Result<Self> {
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

    pub(super) fn of(&self, st: St) -> &IDWriteTextFormat {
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

impl Ui {
    pub(super) fn measure(&self, s: &str, st: St) -> f32 {
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&wide, self.fonts.of(st), f32::MAX, f32::MAX) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut m);
            m.width
        }
    }

    pub(super) fn measure_wrapped(&self, s: &str, st: St, max_w: f32) -> f32 {
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&wide, self.fonts.of(st), max_w, f32::MAX) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut m);
            m.height.ceil()
        }
    }
}

/// Installed font families, by their English name (else their first), sorted.
pub(super) fn font_families(dwrite: &IDWriteFactory) -> Vec<String> {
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
