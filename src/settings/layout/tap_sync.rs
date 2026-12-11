//! The Tap Sync tab: tapping each line's time while the song plays.

use super::L;
use crate::i18n::S;
use crate::lrc::{self, Line, Lyrics};
use crate::settings::controls::{Align, B, Draw, St, Tg, rect};
use crate::settings::{X0, X1};

impl L<'_> {
    pub(super) fn tap_sync(&mut self) {
        let v = &self.ui.view;
        let hk = &v.config.hotkeys;
        let with_key = |s: &str, combo: &str| if combo.is_empty() { s.to_string() } else { format!("{s}   {combo}") };
        let (undo, tap, toggle) = (with_key(self.t(S::Undo), &hk.tap_undo), with_key(self.t(S::TapLine), &hk.tap_next), with_key(self.t(S::StartTap), &hk.tap_sync));
        let lines: Vec<Line> = match &v.lyrics {
            Some(Lyrics::Synced { lines, .. }) => lines.clone(),
            Some(Lyrics::Plain(t)) => t.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| Line { time_ms: 0, text: l.into() }).collect(),
            None => vec![],
        };
        let taps = v.taps.clone();
        let (undo_rewinds, from_start) = (v.config.tap_undo_rewinds, v.config.tap_sync_from_start);
        let progress = taps.as_ref().map(|t| format!("{} / {}", t.len(), lines.len()));
        if self.track_header(progress.into_iter().map(|p| (p, false)).collect()).is_none() {
            return;
        }
        match taps {
            Some(taps) => {
                self.push(rect(X0, self.y, X1, self.y + 4.0), None, Draw::Progress(taps.len() as f32 / lines.len().max(1) as f32));
                self.y += 16.0;
                let top = self.y;
                self.push(rect(X0, top, X1, top + 130.0), None, Draw::Panel);
                let n = taps.len();
                if let (Some(prev), Some(&at)) = (n.checked_sub(1).and_then(|i| lines.get(i)), taps.last()) {
                    self.text(rect(X0, top + 16.0, X1, top + 38.0), format!("{}    {}", prev.text, lrc::format_time(at)), St::Dim, Align::Center);
                }
                if let Some(next) = lines.get(n) {
                    self.text(rect(X0 + 10.0, top + 44.0, X1 - 10.0, top + 84.0), format!("\u{25B6} {}", next.text), St::Big, Align::Center);
                }
                if let Some(after) = lines.get(n + 1) {
                    self.text(rect(X0, top + 92.0, X1, top + 114.0), after.text.clone(), St::Dim, Align::Center);
                }
                self.y += 142.0;
                let buttons = vec![self.button(&undo, B::Undo, false, n > 0), self.button(&tap, B::TapLine, true, true), self.button(self.t(S::Leave), B::Leave, false, true)];
                let total: f32 = buttons.iter().map(|b| b.0 + 10.0).sum::<f32>() - 10.0;
                let mut x = (X0 + X1 - total) / 2.0;
                for (w, id, draw) in buttons {
                    self.push(rect(x, self.y, x + w, self.y + 34.0), id, draw);
                    x += w + 10.0;
                }
                self.y += 48.0;
            }
            None if lines.is_empty() => {
                self.text(rect(X0, self.y, X1, self.y + 24.0), self.t(S::TapNeedsLyrics), St::Dim, Align::Left);
                self.y += 36.0;
            }
            None => {
                let start = vec![self.button(&toggle, B::StartTap, true, true)];
                self.buttons(start, false);
                self.y += 44.0;
            }
        }
        self.group(|l| {
            l.row(l.t(S::TapUndoRewinds), Some((l.t(S::TapUndoRewindsHint).into(), St::Dim)), l.toggle(Tg::TapUndoRewinds, undo_rewinds));
            l.row(l.t(S::TapFromStart), Some((l.t(S::TapFromStartHint).into(), St::Dim)), l.toggle(Tg::TapFromStart, from_start));
        });
        self.text(rect(X0 + 2.0, self.y, X1, self.y + 18.0), self.t(S::TapHint), St::Dim, Align::Left);
        self.y += 24.0;
    }
}
