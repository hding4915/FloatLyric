//! Input: mouse, keyboard and wheel on the drawn controls, and what activating each one does.

use super::controls::{B, Ch, Drag, Ed, Id, Sl, Tg, contains};
use super::fonts::font_families;
use super::later::Later;
use super::scrollbar::{scroll_from_thumb_top, scrollbar_metrics};
use super::{
    ExtractorModels, H, LIST_H, LIST_ROW, SCROLL_BOTTOM, SCROLL_HIT_LEFT, SCROLL_TOP, TABS, TIMING,
    Ui, push, synced_lines,
};
use crate::bar::Input;
use crate::config::{self, Config, ExtractorDevice, Theme};
use crate::i18n::S;
use crate::lrc::{self, Lyrics};
use crate::update;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Controls::EM_SETMODIFY;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, GetKeyState, SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

impl Ui {
    fn hit(&self, x: f32, y: f32) -> Option<(Id, D2D_RECT_F)> {
        self.layout().into_iter().rev().find(|i| i.id.is_some() && contains(&i.rect, x, y)).map(|i| (i.id.unwrap(), i.rect))
    }

    pub(super) fn point(&self, lparam: LPARAM) -> (f32, f32) {
        let s = self.scale();
        ((lparam.0 & 0xFFFF) as i16 as f32 / s, (lparam.0 >> 16 & 0xFFFF) as i16 as f32 / s)
    }

    pub(super) fn mouse_down(&mut self, x: f32, y: f32, double: bool) -> Option<Later> {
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

    pub(super) fn slide(&mut self, s: Sl, frac: f32) {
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

    pub(super) fn slider_frac(&self, s: Sl) -> f32 {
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
                Tg::WordHighlight => self.set(|c| c.word_highlight = !c.word_highlight),
                Tg::NetEase => self.set(|c| c.netease_lyrics = !c.netease_lyrics),
                Tg::NetEaseWordTiming => self.set(|c| c.netease_word_timing = !c.netease_word_timing),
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

    pub(super) fn key(&mut self, vk: u32) -> Option<Later> {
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

    pub(super) fn wheel(&mut self, x: f32, y: f32, notches: f32) {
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
    pub(super) fn edited(&mut self, e: Ed) {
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

    pub(super) fn chose(&mut self, ch: Ch, index: usize) {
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

    pub(super) fn close(&mut self) -> Option<Later> {
        if self.editor_modified()
            && let Some(track) = self.view.track.clone()
        {
            return Some(Later::AskSave { track, text: self.text(Ed::Editor), close: true });
        }
        Some(Later::Close)
    }
}
