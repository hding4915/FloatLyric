# FloatLyric

[English](README.md) | 繁體中文

一款極輕量的 Windows 原生浮動歌詞工具（支援 Spotify 與其他播放器） — 使用 Rust、Win32 與 Direct2D/DirectWrite 打造。

- **輕巧省資源**：單一執行檔約 3.5 MB、常駐記憶體約 30 MB、正常播放歌詞時背景 CPU 接近 0%。
- **免設定播放器**：直接透過 Windows SMTC 讀取目前曲目、播放進度與跳轉時間，不需要申請 API 金鑰或安裝瀏覽器擴充。優先跟隨 Spotify；開啟「**任何播放器**」後，也支援 Apple Music、Windows 媒體播放器、瀏覽器（YouTube）等會出現在 Windows 媒體控制的播放器。
- **多來源歌詞搜尋**：本機 `.lrc` 資料夾 → **從網易雲音樂取得逐字時間軸**（選用，預設關閉）→ [LRCLIB](https://lrclib.net/) → 網易雲音樂（選用，預設關閉），自動快取到本機。
- **內建設定視窗**：支援深色／淺色主題（或跟隨系統）、繁體中文／英文介面即時切換、內建「說明」分頁與 GitHub Releases 更新檢查。

## 畫面預覽

| 鎖定（深色背景） | 鎖定（淺色背景） | 解鎖（拖曳移動與調整寬度） |
| :---: | :---: | :---: |
| ![深色背景下的鎖定歌詞列](docs/screenshots/locked_dark_background.png) | ![淺色背景下的鎖定歌詞列](docs/screenshots/locked_bright_background.png) | ![解鎖狀態的歌詞列與拖曳控制點](docs/screenshots/unlock.png) |

![FloatLyric 設定視窗](docs/screenshots/setting_ui.png)

## 功能特色

- **桌面浮動歌詞列**：永遠置頂的半透明歌詞列；解鎖時可拖曳位置、拖曳左右邊緣調寬度、滾輪調整字級，鎖定後完全點擊穿透不干擾操作。
- **簡體自動顯示為繁體**：可選擇將簡體中文歌詞與曲目資訊即時以繁體中文顯示，不更動原始 `.lrc` 檔案（含日文假名的曲目會自動跳過，避免誤轉）。
- **編輯歌詞**：在設定視窗內直接編輯 `.lrc` 文字與時間軸，左側以 `♪` 即時標示正在唱的那一句，並支援切換候選歌詞與上網搜尋。
- **時間調整**：可調整整首 Offset 或只平移勾選的區段（自動限制不越過前後句），雙擊任一句歌詞即可讓播放器直接跳到該句時間。
- **Tap Sync 手動打拍同步**：為純文字歌詞手動敲出時間軸，支援「上一步自動倒帶」與「進入時從頭播放」。
- **全域快捷鍵**：可直接在鍵盤上錄製自訂快捷鍵，內建重複與系統衝突偵測。
- **選配 AI 時間軸產生器（Lyric Extractor）**：透過 **BS-RoFormer** 人聲分離（CUDA；CPU 維持 `htdemucs`）搭配 **HuBERT / Wav2Vec2** CTC 強制對齊（中／日文並與 `faster-whisper` 融合校對）對齊 YouTube 官方音訊；在 23 首英／中／日基準測試曲目中達到 **94%**（15 首 Dev 集）／**93.5%**（8 首 Holdout 集）句子誤差 ≤ 0.5 秒。

## 安裝與使用

### 直接下載（Windows 10 / 11）

1. 前往 [GitHub Releases](../../releases) 下載 `floatlyric.exe`。
2. 直接執行 `floatlyric.exe`，無需安裝或額外執行環境。
3. 使用 Spotify 桌面版（或在設定 → 一般開啟「**任何播放器**」後使用其他播放器）播歌，浮動歌詞列會自動出現。播放器沒有回報時間軸時只顯示曲目資訊。

> **提示**：由於執行檔尚未經過數位簽章，首次下載執行時 Windows SmartScreen 可能會跳出警告；點選「**其他資訊 → 仍要執行**」即可，或依下方步驟自行從原始碼編譯。

### 從原始碼編譯

需在 Windows 10/11 安裝 [Rust 工具鏈](https://rustup.rs/)（`x86_64-pc-windows-msvc`）與 Visual Studio C++ Build Tools：

```powershell
cargo build --release
.\target\release\floatlyric.exe
```

## 預設全域快捷鍵

所有快捷鍵皆可在 **設定 → 快捷鍵**（或 `config.toml`）自訂、錄製或清除：

| 功能 | 預設快捷鍵 |
| --- | --- |
| 顯示／隱藏歌詞列 | `Ctrl+Alt+H` |
| 鎖定／解鎖歌詞列 | `Ctrl+Alt+L` |
| 歌詞提早（Offset `+0.5 s`） | `Ctrl+Alt+Z` |
| 歌詞延後（Offset `-0.5 s`） | `Ctrl+Alt+X` |
| 切換下一個候選歌詞 | `Ctrl+Alt+N` |
| 進入／離開 Tap Sync | `Ctrl+Alt+T` |
| Tap Sync：標記下一句 | `Ctrl+Alt+J` |
| Tap Sync：上一步 | `Ctrl+Alt+U` |

## 設定檔與本機歌詞位置

- **設定檔**：`%APPDATA%\FloatLyric\config.toml`（儲存後會自動熱重載，也可從 **設定 → 一般** 直接開啟）
- **本機歌詞資料夾**：預設為 `%APPDATA%\FloatLyric\lyrics`（可在 **設定 → 一般** 更改並搬移）

將滑鼠移到歌詞列上點擊齒輪，或右鍵點擊系統匣圖示 →「**設定…**」即可開啟設定視窗。

## 選配：Lyric Extractor（AI 產生時間軸）

Lyric Extractor **完全為選配功能**。`floatlyric.exe` 本身不包含 Python 或任何 AI 模型；未設定時，FloatLyric 仍可完整使用本機 `.lrc`、LRCLIB、網易雲音樂與 Tap Sync。

如需啟用 AI 自動對齊純文字歌詞：

1. 安裝 [uv](https://docs.astral.sh/uv/)（會自動管理 Python 3.12 與相依套件）。
2. 初始化環境（僅需執行一次）：
   ```powershell
   cd extractor
   uv sync
   ```
3. 在 FloatLyric 開啟 **設定 → 一般 → Lyric Extractor**，選擇 `extractor\extractor.cmd`。
4. 選擇想使用的 Whisper 模型（自動從 `faster-whisper` 偵測可下載清單）與運算裝置（`Auto` / `CUDA` / `CPU`）。

> 模型會在**第一次按下「產生時間軸」**時按語言自動懶下載到本機快取：**BS-RoFormer**（~0.64 GB）＋**HuBERT-large**（英文，~1.26 GB）＋**Wav2Vec2**（中／日文各 ~1.27 GB），三語全用時新增快取總計約 **4.45 GB**（單用英文＋BS-RoFormer 僅約 **1.9 GB**），另含中／日／其他語言所選的 Whisper 模型。

## 疑難排解

### Lyric Bar 在白色背景上變淺、變糊

這是 Windows 的 **MPO（Multiplane Overlay，多平面疊加）** 造成的，不是 FloatLyric 的問題。MPO 啟動時，顯示卡驅動會改用另一種方式混合半透明的 bar，框就會變淡。

**解法**：在 **設定 → 一般 → 外觀** 把 **背景不透明度** 調高（建議 `0.8`–`0.9` 以上，例如 `0.96`，或在 `config.toml` 設 `background_opacity = 0.96`）。框幾乎不透明，就不會被洗淡。

不建議關閉 MPO：它會改變 Windows 合成所有程式畫面的方式。而且為了套用而強制重啟 `dwm.exe`，可能讓螢幕驅動壞掉直到重開機，色彩設定檔和 ASUS DisplayWidget Center 這類 DDC/CI 工具都會失效。

## 架構與設計紀錄

主要技術決策皆記錄在 [`docs/adr/`](docs/adr/)：

- [ADR 0001](docs/adr/0001-rust-win32-not-tauri.md) — 選用 Rust + Win32 而非 Tauri
- [ADR 0002](docs/adr/0002-smtc-not-spotify-api.md) — 使用 Windows SMTC 而非 Spotify Web API
- [ADR 0003](docs/adr/0003-extractor-forced-alignment.md) — Lyric Extractor 採用強制對齊（Forced Alignment）
- [ADR 0004](docs/adr/0004-netease-second-lyric-source.md) — 加入網易雲音樂作為第二線上歌詞來源
- [ADR 0005](docs/adr/0005-settings-window-drawn-with-direct2d.md) — 設定視窗以 Direct2D 繪製
- [ADR 0006](docs/adr/0006-extractor-bs-roformer-and-ctc-alignment.md) — Lyric Extractor 升級為 BS-RoFormer 人聲分離與 HuBERT/Wav2Vec2 CTC 對齊

## 授權條款

[MIT](LICENSE)
