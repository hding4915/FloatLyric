//! The Edit Lyrics tab: the lyrics editor for the current track, with the sung line marked.

use super::L;
use crate::i18n::S;
use crate::lrc;
use crate::settings::controls::{Align, B, Draw, Ed, Id, St, rect};
use crate::settings::{EDITOR_H, X0, X1, synced_lines};
use windows::Win32::Foundation::WPARAM;
use windows::Win32::UI::Controls::{EM_LINEINDEX, EM_POSFROMCHAR};
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

impl L<'_> {
    pub(super) fn edit_lyrics(&mut self) {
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
            let label = if matches!(v.lyrics, Some(lrc::Lyrics::Synced { .. })) { S::GenerateWords } else { S::Generate };
            left.push(self.button(self.t(label), B::Generate, false, enabled));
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
}
