//! The Hotkeys tab: recording and clearing each global hotkey.

use super::L;
use crate::i18n::S;
use crate::settings::controls::{B, Draw, Id, St};
use crate::settings::{HOTKEY_LABELS, HotkeyProblem};

impl L<'_> {
    pub(super) fn hotkeys(&mut self) {
        let all: Vec<String> = self.ui.view.config.hotkeys.all().map(String::from).to_vec();
        let rows = |l: &mut Self, range: std::ops::Range<usize>| {
            for i in range {
                let recording = l.ui.recording == Some(i);
                let shown = if recording {
                    l.t(S::HkRecording).to_string()
                } else if all[i].is_empty() {
                    l.t(S::HkOff).to_string()
                } else {
                    all[i].clone()
                };
                let warning = match &l.ui.view.hotkey_problem {
                    Some((at, HotkeyProblem::Taken(c))) if *at == i => Some(l.ui.lang.f(S::HkTaken, &[c])),
                    Some((at, HotkeyProblem::Duplicate(c, other))) if *at == i => Some(l.ui.lang.f(S::HkDuplicate, &[c, &l.t(HOTKEY_LABELS[*other])])),
                    _ => None,
                };
                let controls = vec![(170.0, Some(Id::Hotkey(i)), Draw::Field(shown, recording)), (32.0, Some(Id::ClearHotkey(i)), Draw::Button("\u{2715}".into(), false, true))];
                l.row(l.t(HOTKEY_LABELS[i]), warning.map(|w| (w, St::Warn)), controls);
            }
        };
        self.group(|l| rows(l, 0..5));
        self.group_title(self.t(S::TabTapSync));
        self.group(|l| rows(l, 5..8));
        let reset = vec![self.button(self.t(S::HkReset), B::ResetHotkeys, false, true)];
        self.buttons(reset, true);
        self.y += 36.0;
    }
}
