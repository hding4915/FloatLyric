//! The Timing tab: the whole-track Offset and shifting selected lines.

use super::L;
use crate::i18n::S;
use crate::lrc;
use crate::settings::controls::{Align, B, Draw, Ed, Id, St, rect};
use crate::settings::{LIST_H, LIST_ROW, X0, X1, synced_lines};

impl L<'_> {
    pub(super) fn timing(&mut self) {
        let v = &self.ui.view;
        let Some(track) = v.track.clone() else {
            self.track_header(vec![]);
            return;
        };
        let Some((lines, offset)) = synced_lines(&v.lyrics) else {
            self.track_header(vec![]);
            self.text(rect(X0, self.y, X1, self.y + 24.0), self.t(S::NoSynced), St::Dim, Align::Left);
            self.y += 30.0;
            return;
        };
        // header: title, then the whole-track Offset control
        let tw = self.ui.measure(&track.title, St::Bold).min(320.0) + 2.0;
        self.text(rect(X0, self.y, X0 + tw, self.y + 28.0), track.title.clone(), St::Bold, Align::Left);
        let mut x = X0 + tw + 14.0;
        let label = self.t(S::WholeOffset);
        let lw = self.ui.measure(label, St::Body) + 4.0;
        self.text(rect(x, self.y, x + lw, self.y + 28.0), label, St::Dim, Align::Left);
        x += lw + 8.0;
        for (w, id, draw) in [
            self.button("\u{2212}0.5", B::Offset(-500), false, true),
            (64.0, None, Draw::Chip(format!("{:+.1} s", offset as f64 / 1000.0), true)),
            self.button("+0.5", B::Offset(500), false, true),
        ] {
            let h = if matches!(draw, Draw::Chip(..)) { 20.0 } else { 28.0 };
            self.push(rect(x, self.y + 14.0 - h / 2.0, x + w, self.y + 14.0 + h / 2.0), id, draw);
            x += w + 6.0;
        }
        self.y += 40.0;

        let (sel, shift) = (self.ui.sel.map(|(a, b)| (a.min(b), a.max(b))), self.ui.shift_ms);
        let adjusted = match sel {
            Some((a, z)) if shift != 0 => crate::core::shift_range(lines, a..=z, shift),
            _ => lines.to_vec(),
        };
        let top = self.y;
        self.push(rect(X0, top, X1, top + LIST_H), None, Draw::FieldBox);
        let cols = [X0 + 10.0, X0 + 36.0, X0 + 120.0, X0 + 204.0];
        let head = [self.t(S::Original), self.t(S::Adjusted), self.t(S::Lyric)];
        for (i, s) in head.into_iter().enumerate() {
            self.text(rect(cols[i + 1], top, cols[i + 1] + 200.0, top + LIST_ROW), s, St::Dim, Align::Left);
        }
        let visible = ((LIST_H - LIST_ROW) / LIST_ROW) as usize;
        for (i, line) in lines.iter().enumerate().skip(self.ui.list_top).take(visible) {
            let y = top + LIST_ROW * (1 + i - self.ui.list_top) as f32;
            let r = rect(X0 + 1.0, y, X1 - 1.0, y + LIST_ROW);
            let selected = sel.is_some_and(|(a, z)| (a..=z).contains(&i));
            if selected {
                self.push(r, None, Draw::Selected);
            }
            self.push(r, Some(Id::Line(i)), Draw::Text(String::new(), St::Body, Align::Left)); // the row's hit area
            let row = |l: f32, w: f32| rect(l, y, l + w, y + LIST_ROW);
            self.text(row(cols[0], 22.0), if selected { "\u{2611}" } else { "\u{2610}" }, St::Body, Align::Left);
            self.text(row(cols[1], 80.0), lrc::format_time(line.time_ms), St::Mono, Align::Left);
            let moved = adjusted[i].time_ms != line.time_ms;
            self.text(row(cols[2], 80.0), lrc::format_time(adjusted[i].time_ms), if moved { St::MonoHi } else { St::Mono }, Align::Left);
            let text = if self.ui.view.sung == Some(i) { format!("\u{266A} {}", line.text) } else { line.text.clone() };
            self.text(row(cols[3], X1 - cols[3] - 10.0), text, St::Body, Align::Left);
        }
        self.y += LIST_H + 10.0;

        let n = sel.map_or(0, |(a, z)| z - a + 1);
        let label = self.ui.lang.f(S::Selected, &[&n]);
        let lw = self.ui.measure(&label, St::Body) + 6.0;
        self.text(rect(X0, self.y, X0 + lw, self.y + 28.0), label, St::Dim, Align::Left);
        let mut x = X0 + lw + 4.0;
        let some = sel.is_some();
        let shifts = [
            self.button("\u{2212}0.5", B::Shift(-500), false, some),
            self.button("\u{2212}0.1", B::Shift(-100), false, some),
            (80.0, Some(Id::Edit(Ed::Seconds)), Draw::Edit),
            self.button("+0.1", B::Shift(100), false, some),
            self.button("+0.5", B::Shift(500), false, some),
        ];
        for (w, id, draw) in shifts {
            self.push(rect(x, self.y, x + w, self.y + 28.0), id, draw);
            x += w + 6.0;
        }
        let right = vec![self.button(self.t(S::Cancel), B::Cancel, false, shift != 0), self.button(self.t(S::Apply), B::Apply, true, some && shift != 0)];
        self.buttons(right, true);
        self.y += 36.0;
        self.text(rect(X0 + 2.0, self.y, X1, self.y + 18.0), self.t(S::TimingHint), St::Dim, Align::Left);
        self.y += 24.0;
    }
}
