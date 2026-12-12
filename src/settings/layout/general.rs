//! The General tab: the Lyric Bar, appearance, files, Lyric Extractor and update settings.

use super::L;
use crate::config::{self, ExtractorDevice, Theme};
use crate::i18n::S;
use crate::settings::ExtractorModels;
use crate::settings::controls::{Align, B, Ch, Draw, Ed, Id, Sl, St, Tg};
use crate::update::Status as UpdateStatus;

impl L<'_> {
    pub(super) fn general(&mut self) {
        let v = &self.ui.view;
        let c = &v.config;
        let (shown, locked, start, hide, trad, word_hl) = (v.shown, v.locked, v.start_with_windows, c.hide_when_paused, c.traditional_chinese, c.word_highlight);
        self.group(|l| {
            l.row(l.t(S::ShowBar), None, l.toggle(Tg::ShowBar, shown));
            l.row(l.t(S::Locked), Some((l.t(S::LockedHint).into(), St::Dim)), l.toggle(Tg::Locked, locked));
            l.row(l.t(S::HideWhenPaused), None, l.toggle(Tg::HideWhenPaused, hide));
            l.row(l.t(S::AnyPlayer), Some((l.t(S::AnyPlayerHint).into(), St::Dim)), l.toggle(Tg::AnyPlayer, c.any_player));
            l.row(l.t(S::StartWithWindows), None, l.toggle(Tg::StartWithWindows, start));
        });
        self.group_title(self.t(S::Appearance));
        let theme = self.t(match c.theme {
            Theme::System => S::ThemeSystem,
            Theme::Dark => S::ThemeDark,
            Theme::Light => S::ThemeLight,
        });
        let language = match c.language {
            config::Language::System => self.t(S::LanguageSystem),
            config::Language::ZhTw => "繁體中文",
            config::Language::En => "English",
        };
        let (font, size, opacity, max_lines, rgb) = (c.font.clone(), c.font_size, c.background_opacity, c.max_lines, c.rgb().unwrap_or([1.0; 3]));
        let colour_bad = self.ui.colour_bad;
        self.group(|l| {
            l.row(l.t(S::Theme), None, l.choice(Ch::Theme, theme, 180.0));
            l.row(l.t(S::Language), None, l.choice(Ch::Language, language, 180.0));
            l.row(l.t(S::Traditional), Some((l.t(S::TraditionalHint).into(), St::Dim)), l.toggle(Tg::Traditional, trad));
            l.row(l.t(S::WordHighlight), Some((l.t(S::WordHighlightHint).into(), St::Dim)), l.toggle(Tg::WordHighlight, word_hl));
            l.row(l.t(S::Font), None, l.choice(Ch::Font, &font, 240.0));
            let size_slider = l.ui.slider_frac(Sl::FontSize);
            l.row(l.t(S::FontSize), None, vec![(140.0, Some(Id::Slider(Sl::FontSize)), Draw::Slider(size_slider)), (44.0, None, Draw::Chip(format!("{size}"), false))]);
            let hint = colour_bad.then(|| (l.t(S::BadColour).to_string(), St::Warn));
            l.row(l.t(S::TextColour), hint, vec![(16.0, None, Draw::Swatch(rgb)), (96.0, Some(Id::Edit(Ed::Colour)), Draw::Edit)]);
            l.row(l.t(S::Opacity), None, vec![(140.0, Some(Id::Slider(Sl::Opacity)), Draw::Slider(opacity)), (44.0, None, Draw::Chip(format!("{}%", (opacity * 100.0).round()), false))]);
            l.row(l.t(S::MaxLines), Some((l.t(S::MaxLinesHint).into(), St::Dim)), l.choice(Ch::MaxLines, &max_lines.to_string(), 80.0));
        });
        self.group_title(self.t(S::Files));
        let folder = v.lyrics_folder.display().to_string();
        let netease = c.netease_lyrics;
        let netease_word_timing = c.netease_word_timing;
        let extractor_set = c.lyric_extractor.is_some();
        let extractor = c.lyric_extractor.as_ref().map_or(self.t(S::NotSet).to_string(), |p| p.display().to_string());
        let model_label = match &v.extractor_models {
            ExtractorModels::Ready(models) if models.iter().any(|m| m.name == c.lyric_extractor_model && m.cached) => {
                self.ui.lang.f(S::ModelCached, &[&c.lyric_extractor_model])
            }
            _ => c.lyric_extractor_model.clone(),
        };
        let model_hint = match &v.extractor_models {
            ExtractorModels::Loading => Some((self.t(S::ModelsLoading).into(), St::Dim)),
            ExtractorModels::Unavailable => Some((self.t(S::ModelsUnavailable).into(), St::Dim)),
            ExtractorModels::Ready(_) => Some((self.t(S::ExtractorModelHint).into(), St::Dim)),
        };
        let device_label = match c.lyric_extractor_device {
            ExtractorDevice::Auto => self.t(S::DeviceAuto),
            ExtractorDevice::Cuda => self.t(S::DeviceCuda),
            ExtractorDevice::Cpu => self.t(S::DeviceCpu),
        };
        self.group(|l| {
            let change = l.button(l.t(S::Change), B::LyricsFolder, false, true);
            l.row(l.t(S::LyricsFolder), None, vec![(300.0, None, Draw::Text(folder, St::Mono, Align::Right)), change]);
            l.row(l.t(S::NetEaseLyrics), Some((l.t(S::NetEaseLyricsHint).into(), St::Dim)), l.toggle(Tg::NetEase, netease));
            l.row(l.t(S::NetEaseWordTiming), Some((l.t(S::NetEaseWordTimingHint).into(), St::Dim)), l.toggle(Tg::NetEaseWordTiming, netease_word_timing));
            let open = l.button(l.t(S::Open), B::OpenConfig, false, true);
            l.row(l.t(S::ConfigFile), Some((l.t(S::ConfigHint).into(), St::Dim)), vec![open]);
        });
        self.group_title(self.t(S::Extractor));
        self.group(|l| {
            let choose = l.button(l.t(S::Choose), B::Extractor, false, true);
            if extractor_set {
                let clear = l.button(l.t(S::Clear), B::ClearExtractor, false, true);
                l.row(l.t(S::Extractor), None, vec![(230.0, None, Draw::Text(extractor, St::Mono, Align::Right)), clear, choose]);
                l.row(l.t(S::ExtractorModel), model_hint, l.choice(Ch::ExtractorModel, &model_label, 220.0));
                l.row(l.t(S::ExtractorDevice), None, l.choice(Ch::ExtractorDevice, device_label, 220.0));
            } else {
                l.row(l.t(S::Extractor), None, vec![(300.0, None, Draw::Text(extractor, St::Mono, Align::Right)), choose]);
            }
        });
        let check_updates = c.check_updates;
        self.group_title(self.t(S::Updates));
        self.group(|l| {
            l.row(l.t(S::CheckUpdates), Some((l.t(S::CheckUpdatesHint).into(), St::Dim)), l.toggle(Tg::CheckUpdates, check_updates));
            l.update_status_row(false);
        });
    }

    pub(super) fn update_status_row(&mut self, with_github: bool) {
        let ver = env!("CARGO_PKG_VERSION");
        let (label, hint, action) = match &self.ui.view.update_status {
            UpdateStatus::Idle => (
                self.ui.lang.f(S::CurrentVersion, &[&ver]),
                None,
                self.button(self.t(S::CheckNow), B::CheckUpdates, false, true),
            ),
            UpdateStatus::Checking => (
                self.ui.lang.f(S::CurrentVersion, &[&ver]),
                Some((self.t(S::UpdateChecking).into(), St::Dim)),
                self.button(self.t(S::CheckNow), B::CheckUpdates, false, false),
            ),
            UpdateStatus::UpToDate => (
                self.ui.lang.f(S::UpdateUpToDate, &[&ver]),
                None,
                self.button(self.t(S::CheckNow), B::CheckUpdates, false, true),
            ),
            UpdateStatus::Available(rel) => (
                self.ui.lang.f(S::UpdateAvailable, &[&rel.version, &ver]),
                None,
                self.button(self.t(S::UpdateNow), B::InstallUpdate, true, true),
            ),
            UpdateStatus::Updating(target) => (
                self.ui.lang.f(S::UpdateDownloading, &[target]),
                None,
                self.button(self.t(S::UpdateNow), B::InstallUpdate, true, false),
            ),
            UpdateStatus::Updated(target) => (
                self.ui.lang.f(S::UpdateReady, &[target]),
                None,
                self.button(self.t(S::RestartNow), B::RestartApp, true, true),
            ),
            UpdateStatus::Failed(err) => (
                self.ui.lang.f(S::CurrentVersion, &[&ver]),
                Some((self.ui.lang.f(S::UpdateFailed, &[err]), St::Warn)),
                self.button(self.t(S::CheckNow), B::CheckUpdates, false, true),
            ),
        };
        let mut controls = Vec::new();
        if with_github {
            controls.push(self.button(self.t(S::OpenGitHub), B::OpenGitHub, false, true));
        }
        controls.push(action);
        self.row(&label, hint, controls);
    }
}
