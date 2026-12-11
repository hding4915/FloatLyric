//! The Help tab: quick start, tools, FAQ, and the About/update row.

use super::L;
use crate::i18n::S;
use crate::settings::controls::St;

impl L<'_> {
    pub(super) fn help(&mut self) {
        self.group_title(self.t(S::HelpQuickStartTitle));
        self.group(|l| {
            l.para(Some(l.t(S::HelpAutoShowTitle)), l.t(S::HelpAutoShowBody), St::WrapDim);
            l.para(Some(l.t(S::HelpMoveResizeTitle)), l.t(S::HelpMoveResizeBody), St::WrapDim);
            l.para(Some(l.t(S::HelpSettingsHotkeysTitle)), l.t(S::HelpSettingsHotkeysBody), St::WrapDim);
        });
        self.group_title(self.t(S::HelpToolsTitle));
        self.group(|l| {
            l.para(Some(l.t(S::HelpSourcesTitle)), l.t(S::HelpSourcesBody), St::WrapDim);
            l.para(Some(l.t(S::HelpEditingTitle)), l.t(S::HelpEditingBody), St::WrapDim);
            l.para(Some(l.t(S::HelpTapSyncTitle)), l.t(S::HelpTapSyncBody), St::WrapDim);
            l.para(Some(l.t(S::HelpExtractorTitle)), l.t(S::HelpExtractorBody), St::WrapDim);
        });
        self.group_title(self.t(S::HelpFaqTitle));
        self.group(|l| {
            l.para(Some(l.t(S::HelpFaqMpoQ)), l.t(S::HelpFaqMpoA), St::WrapDim);
            l.para(Some(l.t(S::HelpFaqSpotifyQ)), l.t(S::HelpFaqSpotifyA), St::WrapDim);
        });
        self.group_title(self.t(S::HelpAboutTitle));
        self.group(|l| l.update_status_row(true));
    }
}
