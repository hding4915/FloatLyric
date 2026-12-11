//! Layout: builds every drawn control's place for the current tab, top to bottom (`L`).

use super::controls::{Align, B, Ch, Draw, Id, Item, St, Tg, rect};
use super::{EDIT_LYRICS, NAV_W, TAB_GENERAL, TAB_HELP, TABS, TIMING, Ui, X0, X1};
use crate::core::Track;
use crate::i18n::S;
use crate::update::Status as UpdateStatus;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

mod edit_lyrics;
mod general;
mod help;
mod hotkeys;
mod tap_sync;
mod timing;

impl Ui {
    pub(super) fn layout(&self) -> Vec<Item> {
        let mut l = L { ui: self, items: Vec::new(), y: 16.0 - self.scroll, first: true };
        let has_update = matches!(self.view.update_status, UpdateStatus::Available(_) | UpdateStatus::Updated(_));
        for (i, (s, icon)) in TABS.iter().enumerate() {
            let top = 8.0 + i as f32 * 40.0;
            let badge = has_update && matches!(i, TAB_GENERAL | TAB_HELP);
            l.items.push(Item { rect: rect(8.0, top, NAV_W - 8.0, top + 36.0), id: Some(Id::Tab(i)), draw: Draw::Nav(icon.to_string(), self.t(*s).into(), i == self.tab, badge) });
        }
        l.heading(self.t(TABS[self.tab].0));
        match self.tab {
            0 => l.general(),
            EDIT_LYRICS => l.edit_lyrics(),
            TIMING => l.timing(),
            3 => l.tap_sync(),
            4 => l.hotkeys(),
            _ => l.help(),
        }
        l.items
    }

    pub(super) fn content_height(&self) -> f32 {
        self.content_height_from(&self.layout())
    }

    pub(super) fn content_height_from(&self, items: &[Item]) -> f32 {
        items.iter().filter(|i| !matches!(i.draw, Draw::Nav(..))).map(|i| i.rect.bottom).fold(0.0, f32::max) + self.scroll + 22.0
    }
}

fn mm_ss(ms: i64) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1000 % 60)
}

/// Builds one tab's items top to bottom.
struct L<'a> {
    ui: &'a Ui,
    items: Vec<Item>,
    y: f32,
    first: bool,
}

impl L<'_> {
    fn push(&mut self, r: D2D_RECT_F, id: Option<Id>, draw: Draw) {
        self.items.push(Item { rect: r, id, draw });
    }

    fn text(&mut self, r: D2D_RECT_F, s: impl Into<String>, st: St, align: Align) {
        self.push(r, None, Draw::Text(s.into(), st, align));
    }

    fn t(&self, s: S) -> &'static str {
        self.ui.t(s)
    }

    fn heading(&mut self, s: &str) {
        self.text(rect(X0, self.y, X1, self.y + 28.0), s, St::Heading, Align::Left);
        self.y += 40.0;
    }

    fn group_title(&mut self, s: &str) {
        self.y += 4.0;
        self.text(rect(X0 + 2.0, self.y, X1, self.y + 18.0), s, St::Dim, Align::Left);
        self.y += 24.0;
    }

    fn group(&mut self, rows: impl FnOnce(&mut Self)) {
        let at = self.items.len();
        self.push(rect(X0, self.y, X1, self.y), None, Draw::Panel);
        self.first = true;
        rows(self);
        self.items[at].rect.bottom = self.y;
        self.y += 12.0;
    }

    /// A row in a group: label (and hint) on the left, `controls` right-aligned (rightmost last).
    fn row(&mut self, label: &str, hint: Option<(String, St)>, controls: Vec<(f32, Option<Id>, Draw)>) {
        let h = if hint.is_some() { 58.0 } else { 46.0 };
        let (top, cy) = (self.y, self.y + h / 2.0);
        if !std::mem::take(&mut self.first) {
            self.push(rect(X0 + 1.0, top, X1 - 1.0, top + 1.0), None, Draw::Rule);
        }
        let mut x = X1 - 14.0;
        for (w, id, draw) in controls.into_iter().rev() {
            let ch = match draw {
                Draw::Toggle(_) | Draw::Chip(..) => 20.0,
                Draw::Swatch(_) => 16.0,
                _ => 28.0,
            };
            self.push(rect(x - w, cy - ch / 2.0, x, cy + ch / 2.0), id, draw);
            x -= w + 10.0;
        }
        let right = x - 2.0;
        match hint {
            Some((hint, st)) => {
                self.text(rect(X0 + 14.0, top + 9.0, right, top + 29.0), label, St::Body, Align::Left);
                self.text(rect(X0 + 14.0, top + 29.0, right, top + 48.0), hint, st, Align::Left);
            }
            None => self.text(rect(X0 + 14.0, top, right, top + h), label, St::Body, Align::Left),
        }
        self.y += h;
    }

    fn button(&self, s: &str, b: B, primary: bool, enabled: bool) -> (f32, Option<Id>, Draw) {
        (self.ui.measure(s, St::Bold) + 26.0, Some(Id::Btn(b)), Draw::Button(s.into(), primary, enabled))
    }

    fn toggle(&self, tg: Tg, on: bool) -> Vec<(f32, Option<Id>, Draw)> {
        vec![(40.0, Some(Id::Toggle(tg)), Draw::Toggle(on))]
    }

    fn choice(&self, ch: Ch, s: &str, w: f32) -> Vec<(f32, Option<Id>, Draw)> {
        vec![(w, Some(Id::Choice(ch)), Draw::Field(format!("{s}  \u{25BE}"), false))]
    }

    /// A row of buttons, left-aligned from `x`, or right-aligned ending at `X1` when `right`.
    fn buttons(&mut self, buttons: Vec<(f32, Option<Id>, Draw)>, right: bool) {
        let total: f32 = buttons.iter().map(|b| b.0 + 6.0).sum::<f32>() - 6.0;
        let mut x = if right { X1 - total } else { X0 };
        for (w, id, draw) in buttons {
            self.push(rect(x, self.y, x + w, self.y + 28.0), id, draw);
            x += w + 6.0;
        }
    }

    fn track_header(&mut self, extra: Vec<(String, bool)>) -> Option<Track> {
        let Some(track) = self.ui.view.track.clone() else {
            self.text(rect(X0, self.y, X1, self.y + 24.0), self.t(S::NoTrack), St::Dim, Align::Left);
            self.y += 36.0;
            return None;
        };
        let mut x = X0;
        let tw = self.ui.measure(&track.title, St::Bold).min(300.0) + 2.0;
        self.text(rect(x, self.y, x + tw, self.y + 24.0), track.title.clone(), St::Bold, Align::Left);
        x += tw + 10.0;
        let sub = format!("{} · {}", track.artist, mm_ss(track.duration_ms));
        let sw = self.ui.measure(&sub, St::Body).min(260.0) + 2.0;
        self.text(rect(x, self.y, x + sw, self.y + 24.0), sub, St::Dim, Align::Left);
        x += sw + 10.0;
        for (s, hi) in extra {
            let w = self.ui.measure(&s, St::Small) + 16.0;
            self.push(rect(x, self.y + 2.0, x + w, self.y + 22.0), None, Draw::Chip(s, hi));
            x += w + 8.0;
        }
        self.y += 36.0;
        Some(track)
    }

    /// A multi-line wrapped paragraph inside a group panel.
    fn para(&mut self, heading: Option<&str>, body: &str, body_style: St) {
        if !std::mem::take(&mut self.first) {
            self.push(rect(X0 + 1.0, self.y, X1 - 1.0, self.y + 1.0), None, Draw::Rule);
        }
        let left = X0 + 14.0;
        let right = X1 - 14.0;
        let max_w = right - left;
        self.y += 12.0;
        if let Some(h) = heading {
            self.text(rect(left, self.y, right, self.y + 20.0), h, St::Bold, Align::Left);
            self.y += 24.0;
        }
        let h = self.ui.measure_wrapped(body, body_style, max_w).max(18.0);
        self.text(rect(left, self.y, right, self.y + h + 2.0), body, body_style, Align::Left);
        self.y += h + 14.0;
    }
}
