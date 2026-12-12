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
    MenuLocked => "鎖定歌詞列（點擊穿透）", "Locked";
    MenuNextCandidate => "下一個候選（歌詞不對）", "Next candidate (wrong lyrics)";
    MenuTapSync => "Tap Sync（進入／離開）", "Tap Sync (enter / leave)";
    MenuEditLyrics => "編輯歌詞檔", "Edit lyrics file";
    MenuSearchLyrics => "上網搜尋歌詞", "Search lyrics on the web";
    MenuOpenConfig => "開啟設定檔", "Open config file";
    MenuLyricsFolder => "變更歌詞資料夾…", "Change lyrics folder…";
    MenuStartWithWindows => "開機時啟動", "Start with Windows";
    MenuGenerate => "為這首歌產生時間軸", "Generate lyrics for this track";
    MenuSettings => "設定…", "Settings…";
    MenuUpdateAvailable => "有新版本 v{}（立即更新）", "Update available: v{} (Update now)";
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
    AskDownloadModels => "這首歌需要下載以下尚未快取的 AI 模型（合計約 {}）：\n\n{}\n\n要立即下載並產生時間軸嗎？", "This track requires downloading the following uncached AI models (~{} total):\n\n{}\n\nDownload now and generate lyrics?";
    AskSaveEdits => "「{}」的歌詞有未儲存的修改，要儲存嗎？", "Save your edits to the lyrics of {}?";
    // Settings Window
    Title => "FloatLyric 設定", "FloatLyric Settings";
    TabGeneral => "一般", "General";
    TabEditLyrics => "編輯歌詞", "Edit Lyrics";
    TabTiming => "時間調整", "Timing";
    TabTapSync => "Tap Sync", "Tap Sync";
    TabHotkeys => "快捷鍵", "Hotkeys";
    TabHelp => "說明", "Help";
    ShowBar => "顯示歌詞列", "Show Lyric Bar";
    Locked => "鎖定歌詞列", "Locked";
    LockedHint => "點擊會穿透，不能拖曳", "Clicks pass through; the bar can't be dragged";
    HideWhenPaused => "暫停時隱藏", "Hide when paused";
    AnyPlayer => "任何播放器", "Any player";
    AnyPlayerHint => "關閉時只跟隨 Spotify；開啟時也跟隨其他播放器與瀏覽器（Spotify 優先）", "Off: Spotify only. On: other players and browsers too (Spotify first)";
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
    WordHighlight => "逐字高亮", "Word-by-word highlight";
    WordHighlightHint => "關閉時以整行顯示，不逐字填色（檔案保留逐字時間軸）", "Off: show the whole line without word-by-word fill (files keep Word Timing)";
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
    NetEaseLyricsHint => "排在 LRCLIB 之後；非官方來源，可能隨時失效或受條款限制（預設關閉）", "Searched after LRCLIB; unofficial source, may break or be restricted (off by default)";
    NetEaseWordTiming => "從網易雲音樂取得逐字時間軸", "Word Timing from NetEase";
    NetEaseWordTimingHint => "優先於 LRCLIB（各語言適用）；非官方來源，可能失效或受限制（預設關閉）", "Tried before LRCLIB for all languages; unofficial source, may break or be restricted";
    Change => "變更…", "Change…";
    Extractor => "Lyric Extractor", "Lyric Extractor";
    Choose => "選擇…", "Choose…";
    Clear => "清除", "Clear";
    NotSet => "未設定", "Not set";
    ExtractorModel => "Whisper 模型", "Whisper model";
    ExtractorModelHint => "用於非英文對齊；英文與人聲分離／語言對齊模型會自動選用", "Used for non-English alignment; vocal & language models are chosen automatically";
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
    NoTrack => "目前沒有播放中的曲目。", "Nothing is playing.";
    SourceLocal => "Local", "Local";
    SourceNone => "沒有歌詞", "No lyrics";
    NextCandidate => "下一個候選", "Next candidate";
    SearchWeb => "上網搜尋", "Search the web";
    Generate => "產生時間軸", "Generate lyrics";
    GenerateWords => "補逐字時間軸", "Add word timing";
    Revert => "還原", "Revert";
    Save => "儲存", "Save";
    EditHint => "直接改文字和時間，存檔後會變成「本機歌詞」。♪ 是正在唱的那句。", "Edit text and times; saving makes them Local Lyrics. ♪ marks the line being sung.";
    BadLine => "第 {} 行看不懂，沒有儲存：{}", "Line {} can't be read, nothing saved: {}";
    WholeOffset => "整首 Offset", "Whole-track Offset";
    Original => "原時間", "Original";
    Adjusted => "調整後", "Adjusted";
    Lyric => "歌詞", "Lyrics";
    Selected => "選取的 {} 行：", "{} lines selected:";
    Apply => "套用", "Apply";
    Cancel => "取消", "Cancel";
    TimingHint => "點一行、Shift+點另一行選取一段。雙擊某一行，播放器會跳到那句。", "Click a line, Shift+click another to select a range. Double-click a line to play it from there.";
    NoSynced => "這首歌沒有時間軸歌詞。", "This track has no Synced Lyrics.";
    Undo => "⟲ 上一步", "⟲ Undo";
    TapLine => "● 這句開始", "● Tap this line";
    Leave => "離開（不存）", "Leave (saves nothing)";
    StartTap => "開始 Tap Sync", "Start Tap Sync";
    TapUndoRewinds => "上一步時，歌曲倒回上一句", "Undo rewinds to the previous line";
    TapUndoRewindsHint => "倒回取消那句的前一句開頭，再提早 1 秒，方便重按", "To a second before the line before the undone one, so you can tap again";
    TapFromStart => "進入時從頭開始", "Start from the beginning";
    TapFromStartHint => "進入 Tap Sync 時把歌曲倒回開頭", "Entering Tap Sync rewinds the track to 0:00";
    TapHint => "最後一句按完會自動存成「本機歌詞」。快捷鍵在這個視窗關掉後也能用。", "Tapping the last line saves Local Lyrics. The hotkeys work with this window closed.";
    TapNeedsLyrics => "這首歌還沒有歌詞可以 Tap。", "This track has no lyrics to tap yet.";
    HkShowHide => "顯示／隱藏", "Show / hide";
    HkLock => "鎖定／解鎖歌詞列", "Locked / Unlocked";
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
    // Updates
    Updates => "更新", "Updates";
    CheckUpdates => "啟動時自動檢查更新", "Check for updates on startup";
    CheckUpdatesHint => "檢查 GitHub Releases 是否有新版本", "Checks GitHub Releases for a newer version";
    CurrentVersion => "目前版本 v{}", "Current version v{}";
    CheckNow => "立即檢查", "Check now";
    UpdateNow => "立即更新", "Update now";
    RestartNow => "立即重啟", "Restart now";
    OpenGitHub => "前往 GitHub", "Open GitHub";
    UpdateChecking => "正在檢查更新…", "Checking for updates…";
    UpdateUpToDate => "已是最新版本（v{}）", "Up to date (v{})";
    UpdateAvailable => "發現新版本 v{}（目前 v{}）", "Update available: v{} (current v{})";
    UpdateDownloading => "正在下載 v{}…", "Downloading v{}…";
    UpdateReady => "已更新至 v{}，請重新啟動 FloatLyric", "Updated to v{} — restart FloatLyric to apply";
    UpdateFailed => "更新檢查失敗：{}", "Update check failed: {}";
    AskRestart => "已更新至 v{}，要立即重新啟動 FloatLyric 嗎？", "Updated to v{}. Restart FloatLyric now?";
    AskWingetUpgrade => "偵測到此版本透過 Winget 安裝。\n即將關閉 FloatLyric 並執行 winget upgrade {}。\n\n（若剛發佈新版本，Winget 索引可能需要數小時至 1 天才會同步）\n\n要繼續嗎？", "This installation is managed by Winget.\nFloatLyric will close and run winget upgrade {}.\n\n(Right after a new release, Winget's index can take a few hours to a day to sync.)\n\nContinue?";
    UpdateInstallFailed => "自動更新失敗：{}\n\n要改為開啟 GitHub Releases 頁面手動下載嗎？", "Automatic update failed: {}\n\nOpen GitHub Releases to download manually instead?";
    // Help tab
    HelpQuickStartTitle => "快速上手", "Quick Start";
    HelpAutoShowTitle => "自動顯示歌詞", "Automatic display";
    HelpAutoShowBody => "用 Spotify 桌面版（或開啟「任何播放器」後的其他播放器）播歌，歌詞列會自動出現；未播歌時會自動隱藏並常駐於系統匣。", "Play a song in Spotify Desktop (or, with Any player on, another player) and the Lyric Bar appears automatically; when nothing plays, it stays hidden in the system tray.";
    HelpMoveResizeTitle => "移動、縮放與鎖定", "Move, resize & lock";
    HelpMoveResizeBody => "解鎖歌詞列時可拖曳位置、拉左右邊緣調寬度、滾動滾輪調字級；鎖定後點擊會直接穿透到底層視窗。", "When unlocked, drag to move, drag the left/right edges to resize width, and scroll the wheel to change font size. When locked, clicks pass straight through.";
    HelpSettingsHotkeysTitle => "設定與全域快捷鍵", "Settings & global hotkeys";
    HelpSettingsHotkeysBody => "滑鼠移到歌詞列上點擊齒輪，或右鍵點擊系統匣圖示開啟選單。所有快捷鍵（如 Ctrl+Alt+L 鎖定、Ctrl+Alt+H 顯示）皆可在「快捷鍵」分頁自訂。", "Hover over the Lyric Bar and click the gear, or right-click the tray icon for the Menu. Customize all shortcuts (e.g. Ctrl+Alt+L to lock, Ctrl+Alt+H to show) in the Hotkeys tab.";
    HelpToolsTitle => "歌詞與工具", "Lyrics & Tools";
    HelpSourcesTitle => "歌詞來源與快取", "Sources & cache";
    HelpSourcesBody => "依序搜尋「本機歌詞 → 網易雲逐字（選用）→ LRCLIB → 網易雲音樂（選用）」，線上歌詞會自動快取到歌詞資料夾；配錯歌時可按「下一個候選」。", "Searches Local Lyrics → NetEase Word Timing (optional) → LRCLIB → NetEase Cloud Music (optional) and caches results locally. Use \"Next candidate\" if the wrong lyrics match.";
    HelpEditingTitle => "編輯歌詞與時間調整", "Edit lyrics & timing";
    HelpEditingBody => "可直接修改 .lrc 文字與時間軸，或在「時間調整」頁批次平移區段時間；雙擊任一句會讓播放器跳到該句，存檔後即成為本機歌詞。", "Edit .lrc text and timestamps directly, or shift whole-track / selected ranges in Timing. Double-click any line to seek the player; saving stores Local Lyrics.";
    HelpTapSyncTitle => "Tap Sync 手動打拍", "Tap Sync";
    HelpTapSyncBody => "歌曲只有純文字歌詞時，邊聽歌邊按快捷鍵標記每句開頭，即可快速建立時間軸歌詞（支援上一步自動倒帶）。", "Turn Plain Lyrics into Synced Lyrics by tapping a hotkey at each line while listening (with optional rewind on undo).";
    HelpExtractorTitle => "Lyric Extractor（選配 AI 對齊）", "Lyric Extractor (Optional AI)";
    HelpExtractorBody => "可從 YouTube 音訊自動對齊純文字歌詞。需於「一般」頁設定 extractor.cmd，首次使用會按語言下載模型（約 1.9–4.5 GB），建議搭配 NVIDIA GPU。", "Auto-aligns Plain Lyrics against YouTube audio. Configure extractor.cmd under General; models download per language on first run (~1.9–4.5 GB), NVIDIA GPU recommended.";
    HelpFaqTitle => "常見問題", "FAQ";
    HelpFaqMpoQ => "歌詞列在白色視窗上變淺、變糊？", "Lyric Bar looks washed out over white windows?";
    HelpFaqMpoA => "這是 Windows MPO 合成特性所致。請到「一般 → 外觀」將「背景不透明度」調高至 80%–96% 即可明顯改善。", "Caused by Windows MPO compositing. Go to General → Appearance and raise Background opacity to 80%–96%.";
    HelpFaqSpotifyQ => "沒有顯示歌詞或讀不到播放進度？", "Lyrics aren't showing or playback isn't detected?";
    HelpFaqSpotifyA => "預設只跟隨 Spotify 桌面版；在「一般」開啟「任何播放器」可跟隨其他會出現在 Windows 媒體控制的播放器與瀏覽器。播放器沒有回報時間軸（例如部分網頁）時只顯示曲目資訊。", "Spotify Desktop is followed by default; turn on Any player in General to follow other players and browsers that show in Windows media controls. When a player reports no timeline (some web pages), only Track Info shows.";
    HelpAboutTitle => "關於 FloatLyric", "About FloatLyric";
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
