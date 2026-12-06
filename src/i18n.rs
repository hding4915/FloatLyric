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
    NetEaseLyricsHint => "排在 LRCLIB 之後；非官方來源，可能隨時失效或受條款限制（預設關閉）", "Searched after LRCLIB; unofficial source, may break or be restricted (off by default)";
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
    AskWingetUpgrade => "偵測到此版本透過 Winget 安裝。\n即將關閉 FloatLyric 並執行 winget upgrade {}，要繼續嗎？", "This installation is managed by Winget.\nFloatLyric will close and run winget upgrade {}. Continue?";
    UpdateInstallFailed => "自動更新失敗：{}\n\n要改為開啟 GitHub Releases 頁面手動下載嗎？", "Automatic update failed: {}\n\nOpen GitHub Releases to download manually instead?";
    // Help tab
    HelpBarTitle => "Lyric Bar 操作", "Using the Lyric Bar";
    HelpBarBody => "• Unlocked（解鎖）狀態：可直接拖曳移動位置、拖曳左右邊緣調整寬度，並在歌詞列上滾動滑鼠滾輪調整字級。\n• Locked（鎖定）狀態：滑鼠點擊會完全穿透到底層視窗，不干擾其他操作。\n• 將滑鼠移到 Lyric Bar 上會出現齒輪按鈕，點擊即可開啟設定視窗；也可右鍵點擊系統匣圖示操作 Menu。", "• Unlocked: drag to move, drag the left/right edges to resize width, and scroll the mouse wheel to resize the font.\n• Locked: clicks pass straight through to windows underneath.\n• Hover over the Lyric Bar to reveal the gear button and open the Settings Window, or right-click the tray icon for the Menu.";
    HelpSourcesTitle => "歌詞來源與快取", "Lyrics Sources & Cache";
    HelpSourcesBody => "搜尋順序：Local Lyrics（本機 .lrc 資料夾）→ LRCLIB → 網易雲音樂（選用，預設關閉）。\n找到的線上歌詞會自動快取到 Lyrics Folder。若抓錯版本，可在「編輯歌詞」或透過快捷鍵切換「下一個候選」。", "Lookup order: Local Lyrics (local .lrc folder) → LRCLIB → NetEase Cloud Music (optional, off by default).\nFetched lyrics are cached in your Lyrics Folder. If a track matches the wrong lyrics, use \"Next candidate\" in Edit Lyrics or via hotkey.";
    HelpEditingTitle => "編輯歌詞、時間調整與 Tap Sync", "Edit Lyrics, Timing & Tap Sync";
    HelpEditingBody => "• 編輯歌詞：直接修改 .lrc 文字與時間軸，左側 ♪ 即時標示正在唱的句子；存檔後即成為 Local Lyrics。\n• 時間調整：調整整首 Offset，或用 Shift+點擊選取一段句子批次平移時間；雙擊任一句會讓 Spotify 直接跳到該句。\n• Tap Sync：只有純文字歌詞時，邊播歌邊按快捷鍵打拍，自動產生 Synced Lyrics（支援上一步自動倒帶）。", "• Edit Lyrics: edit .lrc text and timestamps directly (♪ marks the current line); saving writes Local Lyrics.\n• Timing: adjust whole-track Offset or Shift+click a range of lines to shift them together; double-click any line to seek Spotify there.\n• Tap Sync: tap a hotkey on each line while playing to turn Plain Lyrics into Synced Lyrics (with optional rewind on undo).";
    HelpExtractorTitle => "Lyric Extractor（選配 AI 時間軸產生器）", "Lyric Extractor (Optional AI Alignment)";
    HelpExtractorBody => "• 用途：當歌曲只有純文字歌詞時，從 YouTube 官方音訊自動分離人聲並對齊出 .lrc 時間軸。\n• 目前表現：採用 BS-RoFormer 人聲分離搭配 HuBERT / Wav2Vec2 強制對齊；在 23 首英／中／日測試曲目中（15 首 Dev 集 94%、8 首 Holdout 集 93.5%），句子誤差 ≤ 0.5 秒。\n• 限制與需求：完全選配，需另外在「一般 → Lyric Extractor」設定 extractor.cmd。模型按語言懶下載，三語全用時新增快取約 4.45 GB（單用英文＋BS-RoFormer 約 1.9 GB）；建議使用 NVIDIA CUDA GPU，且需 YouTube 上找得到對應官方音訊。", "• What it does: aligns Plain Lyrics against official YouTube audio to generate Synced Lyrics (.lrc) automatically.\n• Current accuracy: uses BS-RoFormer vocal separation with HuBERT / Wav2Vec2 forced alignment; across 23 EN/ZH/JA benchmark tracks (15 Dev at 94%, 8 Holdout at 93.5%), lines land within ≤ 0.5 s.\n• Limits & requirements: fully optional — configure extractor.cmd under General → Lyric Extractor. Models lazy-download per language (~4.45 GB total for all 3 languages; ~1.9 GB for English + BS-RoFormer alone). An NVIDIA CUDA GPU and a matching official YouTube audio upload are recommended.";
    HelpHotkeysTitle => "全域快捷鍵", "Global Hotkeys";
    HelpHotkeysBody => "所有全域快捷鍵皆可在「快捷鍵」分頁檢視、錄製、清除或還原預設（例如 Ctrl+Alt+L 切換鎖定、Ctrl+Alt+H 顯示／隱藏）。錄製時會自動偵測重複或與其他程式衝突。", "View, record, clear, or reset all global shortcuts in the Hotkeys tab (e.g. Ctrl+Alt+L to lock/unlock, Ctrl+Alt+H to show/hide). Duplicate and system conflicts are detected automatically.";
    HelpFaqTitle => "常見問題", "FAQ";
    HelpFaqMpoQ => "Q：Lyric Bar 在白色背景上變淺、變糊？", "Q: Why does the Lyric Bar look washed out over white windows?";
    HelpFaqMpoA => "這是 Windows 的 MPO（多平面疊加）合成特性所致。請到「一般 → 外觀」將「背景不透明度」調高（建議 0.8–0.9 以上，例如 0.96）即可明顯改善。", "This is caused by Windows MPO (Multiplane Overlay) compositing. Go to General → Appearance and raise Background opacity (0.8–0.9+, e.g. 0.96) to prevent washout.";
    HelpFaqSpotifyQ => "Q：沒有顯示歌詞或讀不到播放進度？", "Q: Lyrics aren't showing or playback isn't detected?";
    HelpFaqSpotifyA => "FloatLyric 透過 Windows SMTC 讀取目前曲目，僅支援 Spotify 桌面版（不支援網頁版或其他播放器）。請確認 Spotify 桌面版正在播放且未關閉系統媒體控制。", "FloatLyric reads Now Playing via Windows SMTC and supports Spotify Desktop only (not web players or other apps). Make sure Spotify Desktop is playing with Windows media controls enabled.";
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
