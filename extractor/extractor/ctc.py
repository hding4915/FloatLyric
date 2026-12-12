"""CTC forced alignment via torchaudio.functional.forced_align and Apache-2.0 Wav2Vec2/HuBERT models."""
from __future__ import annotations

import math
import re
from collections.abc import Callable
from pathlib import Path
from typing import Any

from .lyrics import TimedLine

SAMPLE_RATE = 16000
CHUNK_SECONDS = 30
OVERLAP_SECONDS = 2
CONSENSUS_MAX_GAP = 1.2
# Per-language thresholds on mean CTC token probability (zh/ja have ~3k-4k homophone classes);
# tuned on the 15-song Word Dev set (en: 0.5->0.4, ja: 0.01->0.003; zh kept at 0.005).
CTC_WORD_CONFIDENCE: dict[str, float] = {"en": 0.4, "zh": 0.005, "ja": 0.003}
# Vocal-sustain RMS end-time extension after the last CTC token spike (en/zh/ja).
SUSTAIN_REL_FLOOR = 0.15
SUSTAIN_ABS_FLOOR = 0.012
SUSTAIN_MAX_EXT_SECONDS = 2.0
SUSTAIN_HOP_SECONDS = 0.02
SUSTAIN_WIN_SECONDS = 0.05
SUSTAIN_HANG_SECONDS = 0.08

CTC_MODELS: dict[str, str] = {
    "en": "facebook/hubert-large-ls960-ft",
    "zh": "jonatasgrosman/wav2vec2-large-xlsr-53-chinese-zh-cn",
    "ja": "jonatasgrosman/wav2vec2-large-xlsr-53-japanese",
}

CTC_MODEL_LABELS: dict[str, str] = {
    "en": "English alignment model (HuBERT-large)",
    "zh": "Chinese alignment model (Wav2Vec2)",
    "ja": "Japanese alignment model (Wav2Vec2)",
}

CTC_MODEL_SIZES_MB: dict[str, int] = {
    "en": 1260,
    "zh": 1270,
    "ja": 1270,
}


def is_ctc_cached(language: str) -> bool:
    """True when the Hugging Face CTC weights for `language` are already in the local cache."""
    model_id = CTC_MODELS.get(language)
    if model_id is None:
        return True
    from huggingface_hub import try_to_load_from_cache

    return any(isinstance(try_to_load_from_cache(model_id, fname), str) for fname in ("model.safetensors", "pytorch_model.bin"))

Timed = list[TimedLine]
_Unit = tuple[str, int, int, float]  # (text, token_start, token_end, frac_within_span)

_t2s_converter: Any = None
_ja_tagger: Any = None


def _to_simplified(text: str) -> str:
    global _t2s_converter
    if _t2s_converter is None:
        from opencc import OpenCC

        _t2s_converter = OpenCC("t2s")
    return _t2s_converter.convert(text)


def _get_ja_tagger() -> Any:
    global _ja_tagger
    if _ja_tagger is None:
        import fugashi

        _ja_tagger = fugashi.Tagger()
    return _ja_tagger


def build_zh_pinyin_map(vocab: dict[str, int]) -> dict[str, int]:
    """Map Mandarin pinyin (with and without tone) to an in-vocab Chinese token ID for zero-OOV fallback."""
    from pypinyin import Style, lazy_pinyin

    py_map: dict[str, int] = {}
    for ch, idx in vocab.items():
        if len(ch) == 1 and "\u4e00" <= ch <= "\u9fff":
            py_map.setdefault(lazy_pinyin(ch, style=Style.TONE3)[0], idx)
            py_map.setdefault(lazy_pinyin(ch, style=Style.NORMAL)[0], idx)
    return py_map


def _add_unit(
    units: list[list[Any]],
    pending: list[str],
    text: str,
    tok_start: int | None,
    tok_end: int | None = None,
    frac: float = 0.0,
) -> None:
    if tok_start is None:
        if units:
            units[-1][0] += text
        else:
            pending.append(text)
        return
    prefix = "".join(pending)
    pending.clear()
    units.append([prefix + text, tok_start, tok_start if tok_end is None else tok_end, frac])


def _is_latin_word_char(ch: str) -> bool:
    return ch.isascii() and (ch.isalnum() or ch == "'")


def _append_char_units(
    units: list[list[Any]],
    pending: list[str],
    raw: str,
    char_toks: list[int | None],
) -> None:
    """Group consecutive ASCII word chars as one word; keep every CJK/non-ASCII char as a single unit."""
    k = 0
    n = len(raw)
    while k < n:
        if _is_latin_word_char(raw[k]):
            end = k + 1
            while end < n and _is_latin_word_char(raw[end]):
                end += 1
            valid = [t for t in char_toks[k:end] if t is not None]
            _add_unit(units, pending, raw[k:end], valid[0] if valid else None, valid[-1] if valid else None)
            k = end
        else:
            _add_unit(units, pending, raw[k], char_toks[k])
            k += 1


def _encode_lines_with_units(
    lines: list[str],
    language: str,
    vocab: dict[str, int],
    *,
    zh_pinyin_map: dict[str, int] | None = None,
) -> tuple[list[int], list[tuple[int, int] | None], list[tuple[_Unit, ...]]]:
    """Convert lyric lines to CTC target token IDs, per-line spans, and per-word/char unit spans."""
    sep_id = vocab.get("|")
    tokens: list[int] = []
    line_ranges: list[tuple[int, int] | None] = []
    line_units: list[tuple[_Unit, ...]] = []

    for raw in lines:
        toks: list[int] = []
        units: list[list[Any]] = []
        pending: list[str] = []
        if language == "en":
            from anyascii import anyascii

            chunks = re.findall(r"\S+\s*", raw)
            lead = len(raw) - len(raw.lstrip())
            if lead and chunks:
                chunks[0] = raw[:lead] + chunks[0]
            had_word = False
            for chunk in chunks:
                sub_words = re.sub(r"[^A-Z' ]+", " ", anyascii(chunk).upper()).split()
                c_start: int | None = None
                c_end: int | None = None
                for w in sub_words:
                    if had_word and sep_id is not None:
                        toks.append(sep_id)
                    had_word = True
                    w_start = len(toks)
                    toks.extend(vocab[c] for c in w if c in vocab)
                    if len(toks) > w_start:
                        if c_start is None:
                            c_start = w_start
                        c_end = len(toks) - 1
                _add_unit(units, pending, chunk, c_start, c_end)
        elif language == "zh":
            from pypinyin import Style, lazy_pinyin

            simplified = _to_simplified(raw).upper()
            char_toks: list[int | None] = []
            for ch in simplified:
                if ch in vocab and ch != "|":
                    char_toks.append(len(toks))
                    toks.append(vocab[ch])
                elif "\u4e00" <= ch <= "\u9fff" and zh_pinyin_map:
                    tone = lazy_pinyin(ch, style=Style.TONE3)[0]
                    plain = lazy_pinyin(ch, style=Style.NORMAL)[0]
                    if tone in zh_pinyin_map:
                        char_toks.append(len(toks))
                        toks.append(zh_pinyin_map[tone])
                    elif plain in zh_pinyin_map:
                        char_toks.append(len(toks))
                        toks.append(zh_pinyin_map[plain])
                    else:
                        char_toks.append(None)
                else:
                    char_toks.append(None)
            if len(simplified) == len(raw):
                _append_char_units(units, pending, raw, char_toks)
        elif language == "ja":
            import jaconv

            cursor = 0
            for word in _get_ja_tagger()(raw):
                surface = word.surface
                pos = raw.find(surface, cursor)
                if pos > cursor:
                    _add_unit(units, pending, raw[cursor:pos], None)
                if pos >= 0:
                    cursor = pos + len(surface)
                surf = surface.upper()
                if any("\u4e00" <= ch <= "\u9fff" and ch not in vocab for ch in surf):
                    reading = jaconv.kata2hira(word.feature.kana or surf)
                    u_start = len(toks)
                    toks.extend(vocab[c] for c in reading if c in vocab and c != "|")
                    if len(toks) > u_start:
                        u_end = len(toks) - 1
                        for k, ch in enumerate(surface):
                            _add_unit(units, pending, ch, u_start, u_end, k / len(surface))
                    else:
                        _add_unit(units, pending, surface, None)
                else:
                    char_toks = []
                    for ch in surf:
                        if ch in vocab and ch != "|":
                            char_toks.append(len(toks))
                            toks.append(vocab[ch])
                        else:
                            char_toks.append(None)
                    if len(surf) == len(surface):
                        _append_char_units(units, pending, surface, char_toks)
                    else:
                        valid = [t for t in char_toks if t is not None]
                        _add_unit(units, pending, surface, valid[0] if valid else None, valid[-1] if valid else None)
            if cursor < len(raw):
                _add_unit(units, pending, raw[cursor:], None)

        if not toks:
            line_ranges.append(None)
            line_units.append(())
            continue
        if tokens and sep_id is not None and language == "en":
            tokens.append(sep_id)
        start_i = len(tokens)
        tokens.extend(toks)
        line_ranges.append((start_i, len(tokens) - 1))
        if units and "".join(u[0] for u in units) == raw:
            line_units.append(tuple((u[0], start_i + u[1], start_i + u[2], u[3]) for u in units))
        else:
            line_units.append(())

    return tokens, line_ranges, line_units


def encode_lines(
    lines: list[str],
    language: str,
    vocab: dict[str, int],
    *,
    zh_pinyin_map: dict[str, int] | None = None,
) -> tuple[list[int], list[tuple[int, int] | None]]:
    """Convert lyric lines to CTC target token IDs and per-line (start_idx, end_idx) spans."""
    tokens, line_ranges, _ = _encode_lines_with_units(lines, language, vocab, zh_pinyin_map=zh_pinyin_map)
    return tokens, line_ranges


def load_ctc(
    language: str,
    device: str = "cuda",
    *,
    on_stage: Callable[[str], None] | None = None,
) -> tuple[Any, Any, dict[str, int] | None] | None:
    """Load (model, processor, zh_pinyin_map) for a Tier-1 language, or None if unsupported."""
    model_id = CTC_MODELS.get(language)
    if model_id is None:
        return None
    downloading = on_stage is not None and not is_ctc_cached(language)
    if downloading and on_stage is not None:
        size_gb = CTC_MODEL_SIZES_MB[language] / 1000
        on_stage(f"3/3 Downloading {CTC_MODEL_LABELS[language]} (~{size_gb:.1f} GB)...")
    from transformers import AutoModelForCTC, AutoProcessor

    processor = AutoProcessor.from_pretrained(model_id)
    model = AutoModelForCTC.from_pretrained(model_id).to(device).eval()
    if downloading and on_stage is not None:
        on_stage("3/3 Aligning lyrics")
    zh_py = build_zh_pinyin_map(processor.tokenizer.get_vocab()) if language == "zh" else None
    return model, processor, zh_py


def _chunked_emissions(model: Any, processor: Any, wav: Any, device: str) -> Any:
    """Compute log-softmax CTC emissions in 30s±2s overlapped chunks to cap VRAM well under 8 GB."""
    import torch

    n = wav.shape[0]
    chunk_len = CHUNK_SECONDS * SAMPLE_RATE
    overlap_len = OVERLAP_SECONDS * SAMPLE_RATE
    if n <= chunk_len:
        with torch.inference_mode():
            inp = processor(wav.numpy(), sampling_rate=SAMPLE_RATE, return_tensors="pt").input_values.to(device)
            return torch.log_softmax(model(inp).logits, dim=-1).cpu()

    pieces = []
    pos = 0
    while pos < n:
        win_start = max(0, pos - overlap_len)
        win_end = min(n, pos + chunk_len + overlap_len)
        seg = wav[win_start:win_end]
        if seg.shape[0] < 400:
            break
        with torch.inference_mode():
            inp = processor(seg.numpy(), sampling_rate=SAMPLE_RATE, return_tensors="pt").input_values.to(device)
            em = torch.log_softmax(model(inp).logits, dim=-1).cpu()
        frames = em.shape[1]
        seg_samples = seg.shape[0]
        f0 = int(round((pos - win_start) / seg_samples * frames))
        f1 = int(round((min(n, pos + chunk_len) - win_start) / seg_samples * frames))
        pieces.append(em[:, f0:f1, :])
        pos += chunk_len
    return torch.cat(pieces, dim=1)


def align_ctc(
    vocals: Path,
    lines: list[str],
    language: str,
    device: str = "cuda",
    *,
    bundle: tuple[Any, Any, dict[str, int] | None] | None = None,
    on_stage: Callable[[str], None] | None = None,
) -> Timed:
    """Force-align lyric lines to separated vocals using global monotonic CTC Viterbi DP."""
    import soundfile as sf
    import torch
    import torchaudio.functional as F

    loaded = bundle if bundle is not None else load_ctc(language, device=device, on_stage=on_stage)
    if loaded is None:
        raise ValueError(f"No CTC model configured for language {language!r}")
    model, processor, zh_py = loaded

    audio, sr = sf.read(str(vocals), dtype="float32")
    if audio.ndim > 1:
        audio = audio.mean(axis=1)
    wav = torch.from_numpy(audio)
    if sr != SAMPLE_RATE:
        wav = F.resample(wav, sr, SAMPLE_RATE)

    emissions = _chunked_emissions(model, processor, wav, device)
    vocab = processor.tokenizer.get_vocab()
    blank_id = processor.tokenizer.pad_token_id
    tokens, line_ranges, line_units = _encode_lines_with_units(lines, language, vocab, zh_pinyin_map=zh_py)
    if not tokens:
        return [TimedLine(0.0, 0.0, line) for line in lines]

    alignments, scores = F.forced_align(emissions, torch.tensor([tokens], dtype=torch.int32), blank=blank_id)
    spans = F.merge_tokens(alignments[0], scores[0])
    ratio = wav.shape[0] / emissions.shape[1] / SAMPLE_RATE

    timed: Timed = []
    for line, span_range, units in zip(lines, line_ranges, line_units):
        if span_range is None or span_range[0] >= len(spans):
            prev = timed[-1].end if timed else 0.0
            timed.append(TimedLine(prev, prev, line))
            continue
        end_idx = min(span_range[1], len(spans) - 1)
        start_t = spans[span_range[0]].start * ratio
        end_t = max(start_t, spans[end_idx].end * ratio)
        line_spans = spans[span_range[0] : end_idx + 1]
        conf = sum(math.exp(sp.score) for sp in line_spans) / len(line_spans) if line_spans else 0.0
        words: tuple[tuple[float, str], ...] = ()
        if units and end_t > start_t and conf >= CTC_WORD_CONFIDENCE.get(language, 0.3):
            built: list[tuple[float, str]] = []
            prev_t = start_t
            for text, u_start, u_end, frac in units:
                if u_start >= len(spans):
                    t = prev_t
                else:
                    s0 = spans[u_start].start * ratio
                    e0 = spans[min(u_end, len(spans) - 1)].end * ratio
                    t = s0 + frac * max(0.0, e0 - s0)
                t = max(prev_t, min(end_t, t))
                built.append((t, text))
                prev_t = t
            words = tuple(built)
        timed.append(TimedLine(start_t, end_t, line, words))
    wav_np = wav.numpy()
    total_s = len(wav_np) / SAMPLE_RATE
    for i, item in enumerate(timed):
        if item.end <= item.start:
            continue
        next_start = timed[i + 1].start if i + 1 < len(timed) else total_s
        ext_end = _extend_end_rms(wav_np, item.start, item.end, next_start)
        if ext_end > item.end:
            timed[i] = TimedLine(item.start, ext_end, item.text, item.words)
    return timed


def _extend_end_rms(
    audio: Any,
    line_start: float,
    end_t: float,
    next_start: float,
) -> float:
    """Extend a line's CTC end time forward through sustained vocal energy until silence or `next_start`."""
    import numpy as np

    total_s = len(audio) / SAMPLE_RATE
    limit = min(total_s, next_start, end_t + SUSTAIN_MAX_EXT_SECONDS)
    if limit <= end_t + SUSTAIN_HOP_SECONDS:
        return end_t
    s0 = max(0, int(line_start * SAMPLE_RATE))
    e0 = min(len(audio), max(s0 + int(0.1 * SAMPLE_RATE), int(end_t * SAMPLE_RATE)))
    seg = audio[s0:e0]
    if len(seg) == 0:
        return end_t
    win = int(SUSTAIN_WIN_SECONDS * SAMPLE_RATE)
    hop = int(SUSTAIN_HOP_SECONDS * SAMPLE_RATE)
    if len(seg) >= win:
        frames = [float(np.sqrt(np.mean(seg[j : j + win] ** 2))) for j in range(0, len(seg) - win + 1, hop)]
        ref_rms = sorted(frames)[int(len(frames) * 0.75)]
    else:
        ref_rms = float(np.sqrt(np.mean(seg**2)))
    thresh = max(SUSTAIN_ABS_FLOOR, ref_rms * SUSTAIN_REL_FLOOR)

    last_voiced = end_t
    silent_run = 0.0
    t = end_t
    while t + SUSTAIN_HOP_SECONDS <= limit:
        i0 = int(t * SAMPLE_RATE)
        i1 = min(len(audio), i0 + win)
        if i1 <= i0:
            break
        rms = float(np.sqrt(np.mean(audio[i0:i1] ** 2)))
        if rms >= thresh:
            last_voiced = t + SUSTAIN_HOP_SECONDS
            silent_run = 0.0
        else:
            silent_run += SUSTAIN_HOP_SECONDS
            if silent_run >= SUSTAIN_HANG_SECONDS:
                break
        t += SUSTAIN_HOP_SECONDS
    return min(limit, last_voiced)


def _clamp_words(words: tuple[tuple[float, str], ...], start: float, end: float) -> tuple[tuple[float, str], ...]:
    if not words:
        return ()
    clamped: list[tuple[float, str]] = []
    prev = start
    for t, text in words:
        t = max(prev, min(end, t))
        clamped.append((t, text))
        prev = t
    return tuple(clamped)


def fuse_whisper_ctc(whisper_timed: Timed, ctc_timed: Timed, *, max_gap: float = CONSENSUS_MAX_GAP) -> Timed:
    """Average Whisper and CTC line starts when they agree within `max_gap` to cancel opposite biases.
    Keeps CTC's frame-locked word starts (clamped, not stretched) and vocal-sustain line end when
    both models agree; drops Word Timing when they disagree or CTC's words are untrusted."""
    out: Timed = []
    for w_line, c_line in zip(whisper_timed, ctc_timed):
        ws, we, line = w_line.start, w_line.end, w_line.text
        cs, ce = c_line.start, c_line.end
        if abs(cs - ws) <= max_gap:
            start = 0.5 * (cs + ws)
            end = max(start, ce)
            words = _clamp_words(c_line.words, start, end)
            out.append(TimedLine(start, end, line, words))
        else:
            out.append(TimedLine(ws, we, line))
    # Enforce monotonic starts after fusion.
    for i in range(1, len(out)):
        if out[i].start < out[i - 1].start:
            s = out[i - 1].start
            e = max(s, out[i].end)
            out[i] = TimedLine(s, e, out[i].text, _clamp_words(out[i].words, s, e))
    return out
