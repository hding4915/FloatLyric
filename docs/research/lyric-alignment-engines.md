# Lyric Alignment & Vocal Separation Engines Research

**Date:** 2026-12-05  
**Target Environment:** Windows 11 (`win_amd64`), Python 3.12.7, `torch 2.11.0+cu128`, `torchaudio 2.11.0+cu128` (CUDA 12.8 for RTX 50xx/Blackwell), `uv` package manager (`extractor/pyproject.toml`).  
**Goal:** Achieve `Shifted ≤ 0.5s ≥ 90%` on every verified song across English (`en`), Chinese (`zh`), and Japanese (`ja`), while preserving 100% of input lyric lines.

**Hard Constraints:**
- Fully local, offline after lazy per-language download, zero manual setup on Windows (pure-Python or prebuilt `cp312-win_amd64` wheels via `uv`; no MSVC/C++ compiler or `espeak-ng`).
- Budget: CUDA ≤ 1 min/song (separation + alignment), VRAM ≤ 8 GB, extra model cache ≤ 4 GB total; CPU fallback must work.
- Open-source license compatible with an open-source app (flag non-commercial `CC-BY-NC` or copyleft caveats clearly).
- Must eliminate current `htdemucs` + `stable-ts (faster-whisper large-v3)` failure modes:
  1. **Whisper 30s-window collapse & instrumental-break pull** (e.g., 26s guitar solo collapsing the entire second half).
  2. **±0.6–1.6s jitter** after 6–30s instrumental gaps.
  3. **Non-lexical vocables** (`Whoa-oh-oh`) and **parenthetical backing vocals**.

---

## 1. Comparison Table

### A. Forced Alignment Engines

| Engine / Model | Languages (`en`/`zh`/`ja`) | Model Cache Size | License (Code / Weights) | Windows + Py3.12 + Torch 2.11 Install Risk | Singing-Voice Strengths & Weaknesses |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`Qwen/Qwen3-ForcedAligner-0.6B`** (`qwen-asr 0.0.6`) | **All 3** (11 languages total: `en`, `zh`, `ja`, etc.) | **1.84 GB** (`model.safetensors`, single model for all 3 langs) | **Apache-2.0** / **Apache-2.0** | **Low–Medium.** Pure-Python wheel (`qwen_asr-0.0.6-py3-none-any.whl`); `nagisa==0.2.11` and `DyNet38==2.2` both have official `cp312-win_amd64` PyPI wheels. *Caveats:* pins `transformers==4.57.6`, pulls `gradio`/`flask`/`sox` (pass numpy audio to bypass `sox` CLI), and `nagisa` fails if venv path has non-ASCII/spaces. | **Strengths:** Non-autoregressive LLM aligner; processes up to **5-minute** audio in one pass (eliminates 30s Whisper window collapse); Qwen3-Omni backbone explicitly trained on singing/BGM (arXiv:2601.21337); 2–4 GB VRAM (`bf16`). **Weaknesses:** 5-min clip cap (songs >5 min need splitting); CPU inference slower than CTC. |
| **Native `torchaudio.functional.forced_align` + Per-Language HF Wav2Vec2 CTC** (`facebook/wav2vec2-base-960h`, `jonatasgrosman/wav2vec2-large-xlsr-53-{chinese-zh-cn,japanese}`) | **All 3** (lazy per-language download) | **2.93 GB total** (`en`: 378 MB, `zh`: 1.28 GB, `ja`: 1.27 GB) | **BSD-2-Clause** (torchaudio) / **Apache-2.0** (all 3 HF models) | **Very Low (Zero compiled deps).** Verified locally: `torchaudio 2.11.0+cu128` already exposes `torchaudio.functional.forced_align` and `WAV2VEC2_ASR_BASE_960H`. Only needs `transformers` (pure Python). | **Strengths:** Global CTC Viterbi DP over the entire track (impossible to have 30s-window collapse); fast on GPU (<5s/song) and viable on CPU; handles long instrumental gaps via blank emission; low VRAM (~1.5–2 GB). **Weaknesses:** Speech-trained models can drift on heavily vibrato/stretched vowels or non-lexical vocables; needs simple text normalization (lowercase/strip punctuation, CJK char-level for `zh`/`ja`). |
| **Native `torchaudio.pipelines.MMS_FA` + `uroman 1.3.1.1`** | **All 3** (1,130 languages via `uroman` romanization) | **~1.26 GB** (single model) | **BSD-2-Clause** (torchaudio), **Apache-2.0/MIT-like** (`uroman`) / **CC-BY-NC-4.0** ⚠️ | **Very Low.** Verified locally: `torchaudio.pipelines.MMS_FA` is present in `torchaudio 2.11.0+cu128`; `uroman 1.3.1.1` is a zero-dependency `py3-none-any` wheel. | **Strengths:** Built-in `<star>` wildcard token absorbs unscripted vocables, backing vocals, and instrumental bleed; single multilingual model; very fast on GPU & CPU. **Weaknesses:** **Non-commercial weights (`CC-BY-NC-4.0`)** block commercial/permissive redistribution; `uroman` romanization of `ja` kanji can misread pitch/readings without furigana. |
| **`ctc-forced-aligner 1.0.2`** (`MahmoudAshraf97`) + `MahmoudAshraf/mms-300m-1130-forced-aligner` | **All 3** (1,130 languages) | **1.26 GB** (`model.safetensors`) | **BSD** / **CC-BY-NC-4.0** ⚠️ | **High (Blocked by constraints).** PyPI `1.0.2` publishes **sdist only** (`ctc_forced_aligner-1.0.2.tar.gz`, zero Windows wheels) and builds C++/Cython/pybind11 extensions requiring Visual Studio C++ Build Tools on Windows. | Same acoustic strengths/weaknesses as `MMS_FA` (same Meta MMS-300M weights), with no advantage over native `torchaudio.pipelines.MMS_FA` on Windows given the build-tool requirement and `CC-BY-NC-4.0` license. |
| **`whisperx 3.8.6`** (`m-bain/whisperX`) | **All 3** (`en` torchaudio; `zh`/`ja` `jonatasgrosman` XLSR-53) | **~2.93 GB** (same Wav2Vec2 models + Whisper) | **BSD-2-Clause** / **Apache-2.0** (align models) | **High (Incompatible).** PyPI `whisperx 3.8.6` hard-pins `torch~=2.8.0`, `torchaudio~=2.8.0`, and `pyannote-audio>=4.0.0`, conflicting with our required `torch 2.11.0+cu128` (Blackwell CUDA 12.8). | Only aligns *within* Whisper-segmented chunks (VAD + Whisper ASR first), so it does not natively force-align user-provided full-song lyrics without bypassing its Whisper frontend—at which point calling `torchaudio.functional.forced_align` + HF Wav2Vec2 directly is strictly simpler and `torch 2.11`-compatible. |
| **Dedicated Singing Aligners (`qiuqiao/SOFA`, `wolfgitpr/LyricFA`)** | Fragmented (`zh` best; `en`/`ja` community models) | ~100–400 MB per language | **MIT** (code) / **CC-BY-NC-SA** (community weights, e.g. OpenCPOP) ⚠️ | **High (Manual setup).** No PyPI wheels; requires cloning repos, manually downloading community checkpoints & phoneme dictionaries from GitHub Discussions, and language-specific G2P/phonemizer pipelines (`CMUdict`, `pinyin`, `romaji`). | **Strengths:** Trained specifically on singing voices (stretched vowels, vibrato, pitch). **Weaknesses:** Violates zero-manual-setup constraint; uneven `en`/`ja` model quality; non-commercial community model licenses; OOV words/vocables fail if absent from phoneme dictionary. |

### B. Vocal Separation Engines

| Engine / Model | Stems | Model Size | License (Code / Weights) | Windows + Py3.12 + Torch 2.11 Install Risk | Speed & Quality vs Current `htdemucs` |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`htdemucs` (Current Baseline)** (`demucs 4.0.1`) | 4 stems (`vocals`, `drums`, `bass`, `other`) | ~84 MB | **MIT** / **MIT** | **Already installed.** | **Fastest** (~5–10s/song on CUDA). Vocal SDR **~8.8–9.0 dB** (MUSDB18-HQ). Leaves occasional cymbal/guitar bleed and mixes lead + backing vocals together. |
| **`htdemucs_ft`** (`demucs 4.0.1`) | 4 stems (4-model fine-tuned bag) | ~336 MB | **MIT** / **MIT** | **Already installed** (zero new deps). | **~4× slower** than `htdemucs` (runs 4 specialized sub-models). Only **+0.2 dB** vocal SDR (~9.0–9.2 dB). Poor speed/quality trade-off for lyric alignment. |
| **`audio-separator 0.49.1` + BS-RoFormer / Mel-Band RoFormer** (`model_bs_roformer_ep_317_sdr_12.9755.ckpt`, `mel_band_roformer_karaoke`) | 2 stems (`Vocals`/`Instrumental` or `Lead`/`Backing`) | **~639 MB** (BS-RoFormer) | **MIT** (code) / **Third-party UVR/community weights** (verify per checkpoint; generally MIT for ZFTurbo/viperx) | **Low.** PyPI `0.49.1` ships `py3-none-any.whl` and requires `torch<3,>=2.3` on Windows—fully compatible with `torch 2.11.0+cu128` and Python 3.12. | **Dramatically cleaner vocals:** BS-RoFormer reaches **~12.98 dB vocal SDR** (+4 dB over `htdemucs`), and **Mel-Band RoFormer Karaoke** specifically separates **lead vocals from backing vocals** (directly addressing Failure Mode #3). Slower than `htdemucs` (~15–35s/song on CUDA with `--use_autocast` / FP16), VRAM ~4–6 GB. |

---

## 2. Key Technical Findings & License/Platform Verification

1. **Why CTC / Non-Autoregressive Forced Alignment Fixes Failure Modes #1 and #2:**
   - Current `stable-ts` + `faster-whisper` relies on Whisper's 30-second sliding attention window and autoregressive cross-attention alignment. A 26s guitar solo exhausts the window context and causes timestamp collapse or ±0.6–1.6s drift after 6–30s instrumental breaks.
   - **Qwen3-ForcedAligner-0.6B** is non-autoregressive (single forward pass over up to **5 minutes** of audio) and was explicitly evaluated on Accumulated Averaging Shift (AAS) to prevent cumulative temporal drift (arXiv:2601.21337).
   - **CTC Viterbi (`torchaudio.functional.forced_align`)** computes the globally optimal monotonic path across the entire song in one DP pass. Instrumental gaps of arbitrary length (6s, 26s, 60s) simply emit the CTC blank token without shifting downstream lines.

2. **PyPI & Local Environment Verification (Primary Sources):**
   - **Local venv check (`extractor/.venv`):** Verified `torch 2.11.0+cu128` and `torchaudio 2.11.0+cu128` expose `torchaudio.functional.forced_align`, `torchaudio.pipelines.MMS_FA`, and `torchaudio.pipelines.WAV2VEC2_ASR_BASE_960H`.
   - **`qwen-asr 0.0.6` on Windows Py3.12:** Earlier GitHub issues warned that `nagisa==0.2.11` lacked Windows Py3.12 wheels, **but PyPI JSON metadata confirms** both `nagisa-0.2.11-cp312-cp312-win_amd64.whl` and `dynet38-2.2-cp312-cp312-win_amd64.whl` are now officially published on PyPI. *Watchouts:* `qwen-asr 0.0.6` pins `transformers==4.57.6` and `accelerate==1.12.0`, pulls `gradio`/`flask`/`sox`, and `nagisa` requires an ASCII-only venv path without spaces (satisfied by `E:\t3code\FloatLyric\extractor\.venv`, but worth noting for end-user installs under `C:\Users\<non-ASCII>`).
   - **License Audit:**
     - `Qwen/Qwen3-ForcedAligner-0.6B`: **Apache-2.0** (verified via HF API `license:apache-2.0`).
     - `facebook/wav2vec2-base-960h` (377.6 MB), `jonatasgrosman/wav2vec2-large-xlsr-53-chinese-zh-cn` (1,276.3 MB), `jonatasgrosman/wav2vec2-large-xlsr-53-japanese` (1,271.5 MB): all **Apache-2.0** (verified via HF API).
     - `MMS_FA` / `MahmoudAshraf/mms-300m-1130-forced-aligner`: **CC-BY-NC-4.0** (non-commercial restriction; fine for internal dev benchmarking as an upper-bound CTC reference, but **do not ship** as default if FloatLyric requires permissive OSS/commercial compatibility).

---

## 3. Top Recommended Candidates to Benchmark on Dev Set

### Candidate #1 (Primary): `Qwen/Qwen3-ForcedAligner-0.6B` (`qwen-asr`)
**Why:** Best single-model fit for all constraints—**Apache-2.0**, **1.84 GB** total for all three languages (`en`, `zh`, `ja`), non-autoregressive 5-minute context (eliminates 30s-window collapse), singing-aware Qwen3-Omni audio encoder, 2–4 GB VRAM (`bf16`), and clean PyPI wheels on Windows Python 3.12.  
**What to verify in benchmark:** (a) Accuracy on singing vocals with long instrumental breaks and vocables (`Whoa-oh-oh`); (b) Songs >5 minutes (chunking strategy if needed); (c) CPU fallback latency; (d) Passing `(waveform_np, sr)` tuple directly so `sox` binary is never needed on Windows.

**Install (`uv`):**
```powershell
uv add qwen-asr
```

**Minimal Python Invocation:**
```python
import soundfile as sf
import torch
from qwen_asr import Qwen3ForcedAligner

device = "cuda:0" if torch.cuda.is_available() else "cpu"
dtype = torch.bfloat16 if device.startswith("cuda") else torch.float32

model = Qwen3ForcedAligner.from_pretrained(
    "Qwen/Qwen3-ForcedAligner-0.6B",
    dtype=dtype,
    device_map=device,
)

audio, sr = sf.read("vocals.wav", dtype="float32")
if audio.ndim > 1:
    audio = audio.mean(axis=1)

# language: "English", "Chinese", or "Japanese"
results = model.align(
    audio=(audio, sr),
    text=" ".join(lyric_lines),
    language="English",
)
for item in results[0]:
    print(f"{item.start_time:.2f}s - {item.end_time:.2f}s: {item.text}")
```

---

### Candidate #2 (Fallback / Lightweight CTC): Native `torchaudio.functional.forced_align` + Per-Language Apache-2.0 Wav2Vec2 CTC
**Why:** Zero compiled packages, uses `torchaudio 2.11.0+cu128` already in `extractor/`, **Apache-2.0** weights (`en`: `facebook/wav2vec2-base-960h` 378 MB; `zh`: `jonatasgrosman/wav2vec2-large-xlsr-53-chinese-zh-cn` 1.28 GB; `ja`: `jonatasgrosman/wav2vec2-large-xlsr-53-japanese` 1.27 GB — lazy per-language download, 2.93 GB max), global full-song Viterbi DP (zero 30s-window collapse, zero 5-min cap), and fast CPU fallback.  
*(Optional Dev-set control: also test `torchaudio.pipelines.MMS_FA` + `uroman` to see whether its `<star>` wildcard token materially outperforms standard CTC on vocables/backing vocals—knowing `MMS_FA` is `CC-BY-NC-4.0`.)*

**Install (`uv`):**
```powershell
uv add transformers soundfile
```

**Minimal Python Invocation:**
```python
import soundfile as sf
import torch
import torchaudio.functional as F
from transformers import AutoModelForCTC, AutoProcessor

MODELS = {
    "en": "facebook/wav2vec2-base-960h",
    "zh": "jonatasgrosman/wav2vec2-large-xlsr-53-chinese-zh-cn",
    "ja": "jonatasgrosman/wav2vec2-large-xlsr-53-japanese",
}

device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
processor = AutoProcessor.from_pretrained(MODELS["en"])
model = AutoModelForCTC.from_pretrained(MODELS["en"]).to(device).eval()

audio, sr = sf.read("vocals.wav", dtype="float32")
wav = torch.from_numpy(audio.mean(axis=1) if audio.ndim > 1 else audio)
if sr != 16000:
    wav = F.resample(wav, sr, 16000)

with torch.inference_mode():
    logits = model(wav.unsqueeze(0).to(device)).logits
    emissions = torch.log_softmax(logits, dim=-1)

# Encode normalized transcript to CTC token IDs (filtering OOV/pad tokens)
vocab = processor.tokenizer.get_vocab()
blank_id = processor.tokenizer.pad_token_id
text = "HELLO WORLD"  # uppercase for wav2vec2-base-960h; raw CJK chars for zh/ja
tokens = [vocab[c] for c in text.replace(" ", "|") if c in vocab]
targets = torch.tensor([tokens], dtype=torch.int32, device=device)

alignments, scores = F.forced_align(emissions, targets, blank=blank_id)
token_spans = F.merge_tokens(alignments[0], scores[0])
ratio = wav.shape[0] / emissions.shape[1] / 16000.0
for span in token_spans:
    print(span.token, f"{span.start * ratio:.2f}s - {span.end * ratio:.2f}s")
```

---

### Candidate #3 (Conditional Vocal Separation Upgrade): `audio-separator` + BS-RoFormer / Mel-Band RoFormer
**Why:** Only benchmark if Candidate #1 or #2 still loses accuracy on tracks with heavy instrument bleed or loud parenthetical backing vocals (Failure Mode #3). Skip `htdemucs_ft` (4× slower for only +0.2 dB SDR). `audio-separator 0.49.1` is MIT-licensed, `py3-none-any`, compatible with `torch 2.11.0+cu128`, and provides both **BS-RoFormer** (`model_bs_roformer_ep_317_sdr_12.9755.ckpt`, ~639 MB, ~12.98 dB vocal SDR) and **Mel-Band RoFormer Karaoke** (lead vs. backing vocal split).

**Install (`uv`):**
```powershell
uv add audio-separator
```
*(Do not pass `[gpu]` if it conflicts with `torch 2.11.0+cu128`—PyTorch RoFormer models automatically use your existing CUDA 12.8 `torch` build.)*

**Minimal Python Invocation:**
```python
from audio_separator.separator import Separator

sep = Separator(output_dir="./stems", use_autocast=True)
sep.load_model(model_filename="model_bs_roformer_ep_317_sdr_12.9755.ckpt")
output_files = sep.separate("song.wav")  # returns [vocals_path, instrumental_path]
```

---

## 4. Primary Sources & Verification Log

- **Qwen3-ASR / Qwen3-ForcedAligner-0.6B:** [Hugging Face Model Card](https://huggingface.co/Qwen/Qwen3-ForcedAligner-0.6B) (`license:apache-2.0`, `model.safetensors`: 1,835.5 MB via HF API), [arXiv:2601.21337](https://arxiv.org/abs/2601.21337) (Jan 2026 technical report), [PyPI `qwen-asr 0.0.6`](https://pypi.org/project/qwen-asr/), [PyPI `nagisa 0.2.11`](https://pypi.org/project/nagisa/0.2.11/) (`nagisa-0.2.11-cp312-cp312-win_amd64.whl`), [PyPI `DyNet38 2.2`](https://pypi.org/project/DyNet38/) (`dynet38-2.2-cp312-cp312-win_amd64.whl`).
- **TorchAudio & HF Wav2Vec2 CTC:** Local verification in `extractor/.venv` (`torch 2.11.0+cu128`, `torchaudio 2.11.0+cu128`); [PyTorch `torchaudio.pipelines.MMS_FA` docs](https://pytorch.org/audio/stable/generated/torchaudio.pipelines.MMS_FA.html) (`CC-BY-NC-4.0`); [PyPI `uroman 1.3.1.1`](https://pypi.org/project/uroman/); HF API for [`facebook/wav2vec2-base-960h`](https://huggingface.co/facebook/wav2vec2-base-960h) (`apache-2.0`, 377.6 MB), [`jonatasgrosman/wav2vec2-large-xlsr-53-chinese-zh-cn`](https://huggingface.co/jonatasgrosman/wav2vec2-large-xlsr-53-chinese-zh-cn) (`apache-2.0`, 1,276.3 MB), [`jonatasgrosman/wav2vec2-large-xlsr-53-japanese`](https://huggingface.co/jonatasgrosman/wav2vec2-large-xlsr-53-japanese) (`apache-2.0`, 1,271.5 MB).
- **`ctc-forced-aligner`:** [GitHub `MahmoudAshraf97/ctc-forced-aligner`](https://github.com/MahmoudAshraf97/ctc-forced-aligner), [PyPI `ctc-forced-aligner 1.0.2`](https://pypi.org/project/ctc-forced-aligner/) (sdist only), [HF `MahmoudAshraf/mms-300m-1130-forced-aligner`](https://huggingface.co/MahmoudAshraf/mms-300m-1130-forced-aligner) (`cc-by-nc-4.0`, 1,261.9 MB).
- **`whisperx`:** [GitHub `m-bain/whisperX`](https://github.com/m-bain/whisperX), [PyPI `whisperx 3.8.6`](https://pypi.org/project/whisperx/) (`torch~=2.8.0`, `torchaudio~=2.8.0`, `BSD-2-Clause`).
- **Singing Aligners:** [GitHub `qiuqiao/SOFA`](https://github.com/qiuqiao/SOFA) (MIT code; community weights e.g. CC-BY-NC-SA), [GitHub `wolfgitpr/LyricFA`](https://github.com/wolfgitpr/LyricFA).
- **Vocal Separation:** [GitHub `nomadkaraoke/python-audio-separator`](https://github.com/nomadkaraoke/python-audio-separator), [PyPI `audio-separator 0.49.1`](https://pypi.org/project/audio-separator/) (MIT, `py3-none-any`, `torch<3,>=2.3` on Windows).
