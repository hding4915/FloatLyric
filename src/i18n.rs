//! FloatLyric's own words in Traditional Chinese and English: the Settings Window, the Menu and
//! the Lyric Bar's messages. Track data ("title · artist") is never translated.

use crate::config::Language;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Lang {
    ZhTw,
    En,
}

impl Lang {
    /// `Language::System` follows the Windows display language: any Chinese → zh-TW, else English.
    pub fn resolve(language: Language) -> Lang {
        match language {
            Language::ZhTw => Lang::ZhTw,
            Language::En => Lang::En,
            Language::System => {
                const LANG_CHINESE: u16 = 0x04;
                let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
                if id & 0x3FF == LANG_CHINESE { Lang::ZhTw } else { Lang::En }
            }
        }
    }

    pub fn t(self, s: S) -> &'static str {
        let (zh, en) = s.text();
        if self == Lang::ZhTw { zh } else { en }
    }

    /// `s` with each `{}` replaced by the next of `args`.
    pub fn f(self, s: S, args: &[&dyn std::fmt::Display]) -> String {
        let mut args = args.iter();
        let mut parts = self.t(s).split("{}");
        let mut out = parts.next().unwrap_or_default().to_string();
        for part in parts {
            out += &args.next().map_or(String::new(), |a| a.to_string());
            out += part;
        }
        out
    }
}

macro_rules! strings {
    ($($name:ident => $zh:literal, $en:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub enum S { $($name),* }
        impl S {
            #[cfg(test)]
            const ALL: &[S] = &[$(S::$name),*];
            fn text(self) -> (&'static str, &'static str) {
                match self { $(S::$name => ($zh, $en)),* }
            }
        }
    };
}

strings! {
    // Menu
    MenuShowHide => "顯示／隱藏", "Show / hide";
    MenuLocked => "Locked（點擊穿透）", "Locked";
    MenuNextCandidate => "下一個候選（歌詞不對）", "Next candidate (wrong lyrics)";
    MenuTapSync => "Tap Sync（進入／離開）", "Tap Sync (enter / leave)";
    MenuEditLyrics => "編輯歌詞檔", "Edit lyrics file";
    MenuSearchLyrics => "上網搜尋歌詞", "Search lyrics on the web";
    MenuOpenConfig => "開啟設定檔", "Open config file";
    MenuLyricsFolder => "變更歌詞資料夾…", "Change lyrics folder…";
    MenuStartWithWindows => "開機時啟動", "Start with Windows";
    MenuGenerate => "為這首歌產生時間軸", "Generate lyrics for this track";
    MenuSettings => "設定…", "Settings…";
    MenuQuit => "結束", "Quit";
    // Lyric Bar and messages
    Chip => "已解鎖・拖曳移動／拉兩側調整寬度", "Unlocked · drag to move, drag the sides to resize";
    Generating => "正在產生時間軸…", "Generating lyrics…";
    GeneratingProgress => "正在產生時間軸 · {}", "Generating lyrics · {}";
    AskMoveLyrics => "要把歌詞從\n{}\n移到\n{}？", "Move your lyrics from\n{}\nto\n{}?";
    Moved => "已移動 {} 個，略過 {} 個{}。", "Moved {}, skipped {}{}.";
    MovedSkipped => "（同名檔案留在舊資料夾）", " (same-named files stay in the old folder)";
    CreateFailed => "無法建立 {} 的歌詞檔：{}", "Creating the lyrics file for {} failed: {}";
    GenerateFailed => "{} 的時間軸產生失敗：{}", "Generating lyrics for {} failed: {}";
    AskSaveEdits => "「{}」的歌詞有未儲存的修改，要儲存嗎？", "Save your edits to the lyrics of {}?";
    // Settings Window
    Title => "FloatLyric 設定", "FloatLyric Settings";
    TabGeneral => "一般", "General";
    TabEditLyrics => "編輯歌詞", "Edit Lyrics";
    TabTiming => "時間調整", "Timing";
    TabTapSync => "Tap Sync", "Tap Sync";
    TabHotkeys => "快捷鍵", "Hotkeys";
    ShowBar => "顯示 Lyric Bar", "Show Lyric Bar";
    Locked => "Locked", "Locked";
    LockedHint => "點擊會穿透，不能拖曳", "Clicks pass through; the bar can't be dragged";
    HideWhenPaused => "暫停時隱藏", "Hide when paused";
    StartWithWindows => "開機時啟動", "Start with Windows";
    Appearance => "外觀", "Appearance";
    Theme => "設定視窗主題", "Settings theme";
    ThemeSystem => "跟隨系統", "Follow Windows";
    ThemeDark => "深色", "Dark";
    ThemeLight => "淺色", "Light";
    Language => "介面語言", "Language";
    LanguageSystem => "跟隨系統", "Follow Windows";
    Traditional => "簡體歌詞顯示為繁體", "Show Simplified Chinese as Traditional";
    TraditionalHint => "只改顯示，檔案保留原文；日文不轉換", "Display only; files keep the original; Japanese is left alone";
    Font => "字型", "Font";
    FontSize => "字級", "Font size";
    TextColour => "文字顏色", "Text colour";
    BadColour => "格式是 #RRGGBB", "Use #RRGGBB";
    Opacity => "背景不透明度", "Background opacity";
    MaxLines => "最多行數", "Max lines";
    MaxLinesHint => "歌詞太長時換行，最多幾行", "A long lyric wraps to at most this many lines";
    Files => "檔案", "Files";
    LyricsFolder => "歌詞資料夾", "Lyrics folder";
    NetEaseLyrics => "從網易雲音樂找歌詞", "Search NetEase Cloud Music";
    NetEaseLyricsHint => "排在 LRCLIB 之後；非官方 API", "Searched after LRCLIB; unofficial API";
    Change => "變更…", "Change…";
    Extractor => "Lyric Extractor", "Lyric Extractor";
    Choose => "選擇…", "Choose…";
    Clear => "清除", "Clear";
    NotSet => "未設定", "Not set";
    ExtractorModel => "模型", "Model";
    ExtractorDevice => "裝置", "Device";
    DeviceAuto => "自動（CUDA 優先）", "Auto (CUDA if available)";
    DeviceCuda => "CUDA（GPU）", "CUDA (GPU)";
    DeviceCpu => "CPU", "CPU";
    ModelCached => "{} (已下載)", "{} (cached)";
    ModelsLoading => "正在讀取可用模型…", "Loading available models…";
    ModelsUnavailable => "無法讀取模型清單（仍可使用目前設定值）", "Couldn't list models (current value still applies)";
    ConfigFile => "config.toml", "config.toml";
    ConfigHint => "這裡沒有的設定，仍可直接改檔案", "Settings not shown here can still be edited in the file";
    Open => "開啟", "Open";
    NoTrack => "Spotify 沒有在播放。", "Spotify isn't playing anything.";
    SourceLocal => "Local", "Local";
    SourceNone => "沒有歌詞", "No lyrics";
    NextCandidate => "下一個候選", "Next candidate";
    SearchWeb => "上網搜尋", "Search the web";
    Generate => "產生時間軸", "Generate lyrics";
    Revert => "還原", "Revert";
    Save => "儲存", "Save";
    EditHint => "直接改文字和時間，存檔後會變成 Local Lyrics。♪ 是正在唱的那句。", "Edit text and times; saving makes them Local Lyrics. ♪ marks the line being sung.";
    BadLine => "第 {} 行看不懂，沒有儲存：{}", "Line {} can't be read, nothing saved: {}";
    WholeOffset => "整首 Offset", "Whole-track Offset";
    Original => "原時間", "Original";
    Adjusted => "調整後", "Adjusted";
    Lyric => "歌詞", "Lyrics";
    Selected => "選取的 {} 行：", "{} lines selected:";
    Apply => "套用", "Apply";
    Cancel => "取消", "Cancel";
    TimingHint => "點一行、Shift+點另一行選取一段。雙擊某一行，Spotify 會跳到那句。", "Click a line, Shift+click another to select a range. Double-click a line to play it in Spotify.";
    NoSynced => "這首歌沒有 Synced Lyrics。", "This track has no Synced Lyrics.";
    Undo => "⟲ 上一步", "⟲ Undo";
    TapLine => "● 這句開始", "● Tap this line";
    Leave => "離開（不存）", "Leave (saves nothing)";
    StartTap => "開始 Tap Sync", "Start Tap Sync";
    TapUndoRewinds => "上一步時，歌曲倒回上一句", "Undo rewinds to the previous line";
    TapUndoRewindsHint => "倒回取消那句的前一句開頭，再提早 1 秒，方便重按", "To a second before the line before the undone one, so you can tap again";
    TapFromStart => "進入時從頭開始", "Start from the beginning";
    TapFromStartHint => "進入 Tap Sync 時把歌曲倒回開頭", "Entering Tap Sync rewinds the track to 0:00";
    TapHint => "最後一句按完會自動存成 Local Lyrics。快捷鍵在這個視窗關掉後也能用。", "Tapping the last line saves Local Lyrics. The hotkeys work with this window closed.";
    TapNeedsLyrics => "這首歌還沒有歌詞可以 Tap。", "This track has no lyrics to tap yet.";
    HkShowHide => "顯示／隱藏", "Show / hide";
    HkLock => "Locked／Unlocked", "Locked / Unlocked";
    HkEarlier => "歌詞提早 0.5 秒", "Lyrics 0.5 s earlier";
    HkLater => "歌詞延後 0.5 秒", "Lyrics 0.5 s later";
    HkNextCandidate => "下一個候選", "Next candidate";
    HkTapSync => "進入／離開", "Enter / leave";
    HkTapNext => "這句開始", "Tap this line";
    HkTapUndo => "上一步", "Undo";
    HkRecording => "按下新的組合鍵…", "Press a new combination…";
    HkOff => "關閉", "Off";
    HkTaken => "{} 已被別的程式占用", "{} is used by another app";
    HkDuplicate => "{} 已用在「{}」", "{} is already used for \"{}\"";
    HkReset => "全部還原預設", "Reset all to defaults";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_string_has_both_languages() {
        for &s in S::ALL {
            let (zh, en) = s.text();
            assert!(!zh.is_empty() && !en.is_empty(), "{s:?}");
            assert_eq!(zh.matches("{}").count(), en.matches("{}").count(), "{s:?}: placeholders differ");
        }
    }

    #[test]
    fn placeholders_take_their_arguments_in_order() {
        assert_eq!(Lang::En.f(S::Moved, &[&3, &1, &""]), "Moved 3, skipped 1.");
        assert_eq!(Lang::ZhTw.f(S::BadLine, &[&2, &"[0x:12]"]), "第 2 行看不懂，沒有儲存：[0x:12]");
    }
}
