# Lyric Extractor (`extractor/`)

## Commands

- **Unit tests** (~2 s, CPU-only): `cd extractor && .venv\Scripts\python.exe -m unittest discover -s tests`
- **Lint**: `uvx ruff check extractor` (ruleset in `extractor/pyproject.toml`)
- **Fast alignment eval** (reuses cached `vocals.wav` + single Whisper load, offline, skips LRCLIB):
  `cd extractor && .venv\Scripts\python.exe eval.py --cached <ground-truth.lrc> [...]`
- **Full CLI eval** (tests end-to-end CLI + LRCLIB duration lookup):
  `cd extractor && .venv\Scripts\python.exe eval.py <ground-truth.lrc> [...]`

## Local Cache & Ground Truth

- Audio/vocal cache lives at `%LOCALAPPDATA%\FloatLyric\extractor\`:
  - `searches.json` maps `"<Artist> - <Title> (<duration> s)"` → YouTube `video_id`.
  - `media\youtube\<video_id>\vocals_bs.wav` holds the cached BS-RoFormer vocal stem (CUDA); `vocals.wav` holds the `htdemucs` fallback stem (CPU). `eval.py --cached` prefers `vocals_bs.wav` and falls back to `vocals.wav`.
  - `models\roformer\` caches the BS-RoFormer checkpoint; Hugging Face caches HuBERT / Wav2Vec2 CTC and faster-whisper weights.
- Fixed Dev & Holdout manifests live in `docs/agents/extractor-eval-set.md`.
- Ground-truth LRCs live in the user's Lyrics Folder (`G:\FloatLyric\lyrics`), **except** files the extractor itself saved there (e.g., `塵外客` — use the NetEase reference at `G:\FloatLyric\Wuthering Waves - 塵外客.lrc`, not `G:\FloatLyric\lyrics\Wuthering Waves - 塵外客.lrc`). Verify before evaluating that a file is not extractor output (`median ≈ 0.00s`).
- In custom probe scripts, wrap `align_lines` in `contextlib.redirect_stderr(io.StringIO())` so `stable-ts` progress bars do not truncate tool output.
