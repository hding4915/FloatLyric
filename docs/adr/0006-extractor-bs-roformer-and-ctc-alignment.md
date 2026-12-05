# Lyric Extractor: BS-RoFormer vocal separation and HuBERT/Wav2Vec2 CTC alignment

Supersedes the separation and alignment model choices in [ADR 0003](0003-extractor-forced-alignment.md) while keeping the same YouTube official-audio source and per-track Offset model.

On a 16-song English/Chinese/Japanese Dev benchmark, `htdemucs` + `stable-ts` (`faster-whisper large-v3`) averaged **74%** (`Shifted ≤0.5s`) and collapsed after long instrumental breaks (`Wanted Dead Or Alive` 26%, `TruE` 50%, `VOIDS` 78%, `絶やさぬスタートーチ` 73%). We upgrade both stages with permissive open-source models that run fully offline within 1 minute/song and 8 GB VRAM on CUDA:

1. **Vocal separation**: **BS-RoFormer** (`model_bs_roformer_ep_317_sdr_12.9755.ckpt`, ~639 MB, MIT via `audio-separator`, `overlap=2`, ~17–25 s/song on RTX 5070 Ti) on CUDA, cached as `vocals_bs.wav` alongside the source audio. CPU mode keeps `htdemucs` (`vocals.wav`) so CPU fallback remains practical.
2. **Forced alignment**:
   - **English (`en`)**: **`facebook/hubert-large-ls960-ft`** (1.26 GB, Apache-2.0) via native `torchaudio.functional.forced_align` in 30 s ± 2 s overlapped chunks (~1 s/song, ~2 GB VRAM). Global monotonic Viterbi DP eliminates Whisper's 30 s-window collapse.
   - **Chinese (`zh`) & Japanese (`ja`)**: **Whisper (`stable-ts`) + CTC consensus fusion**. `stable-ts` runs with VAD collapse fallback and silence-aware `_realign_unsure` (re-aligning lines placed on near-silent vocals `rms < 0.015` and any dragged low-confidence neighbour), then averages starts with `torchaudio.functional.forced_align` (`jonatasgrosman/wav2vec2-large-xlsr-53-chinese-zh-cn` with OpenCC `t2s` + `pypinyin` homophone OOV fallback for `zh`; `jonatasgrosman/wav2vec2-large-xlsr-53-japanese` with `fugashi`/`unidic-lite` hiragana OOV fallback for `ja`) whenever the two agree within 1.2 s. If `stable-ts` aborts, `zh`/`ja` fall back directly to CTC.
   - **Other languages**: existing `stable-ts` path with silence-aware `_realign_unsure`.
3. **YouTube search filtering**: `search.py` rejects instrumental/karaoke/off-vocal uploads unless requested in the title, and ranks clean title/artist matches ahead of alternate/remix/live variants.

## Considered options

- **`Qwen/Qwen3-ForcedAligner-0.6B` (`qwen-asr`)**: Apache-2.0, 1.84 GB single model for 11 languages, but scored **8%** (`Shifted ≤0.5s`) on the 16-song Dev set due to severe drift on multi-minute singing tracks with instrumental breaks. Rejected.
- **`whisperx` / `ctc-forced-aligner` / `torchaudio.pipelines.MMS_FA`**: `whisperx` pins `torch~=2.8.0` (incompatible with Blackwell CUDA 12.8 `torch 2.11`); `ctc-forced-aligner` ships sdist-only on PyPI (no Windows wheels); `MMS_FA` weights are `CC-BY-NC-4.0`. Rejected.
- **Mel-Band RoFormer Karaoke (lead vs. backing vocal removal)**: stripped actual lead vocals on pop tracks (`Good Time` 2%, `VOIDS` 70%). Rejected.
- **Inline parenthetical stripping before alignment**: helped some overlapping English backing vocals on Wav2Vec2, but hurt `HuBERT-large` (`Good Time` 92% → 86%, `Stars Align` 90% → 82%) and broke echoed choruses (`Song of Xuanling`). Rejected; full lyric text is kept intact.

## Consequences

- **Accuracy**: Dev set (15 verified songs: 7 `en`, 4 `zh`, 4 `ja`) rose from **74% → 94%** overall `Shifted ≤0.5s` (`0.10 s` median), with **15/15 songs ≥ 90%** (`en` 92%, `zh` 94%, `ja` 97%). Untouched 8-song Holdout set scored **93.5%** overall (`0.11 s` median; `zh` 97%/97%/97%, `ja` 96%/89%, `en` 95%/88%/85%).
- **Cache & downloads**: models are lazy-downloaded per language (BS-RoFormer ~0.64 GB + HuBERT-large ~1.26 GB + zh/ja Wav2Vec2 ~1.27 GB each). Existing `vocals.wav` caches are preserved; CUDA runs write `vocals_bs.wav`.
- **UI**: Settings Window keeps its existing Whisper model selector (still used for `zh`, `ja`, and fallback languages); CTC and BS-RoFormer are managed automatically with no extra UI controls.
